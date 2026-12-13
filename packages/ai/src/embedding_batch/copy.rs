use super::vertex::Embedding;
use crate::{EmbeddingBatchOptions, EmbeddingCopyFile};
use anyhow::{ensure, Context, Result};
use half::f16;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use uuid::Uuid;

// PostgreSQL binary COPY signature, zero flags, zero extension length.
const HEADER: &[u8] = b"PGCOPY\n\xff\r\n\0\0\0\0\0\0\0\0\0";
const NULL: [u8; 4] = (-1_i32).to_be_bytes();

pub(super) struct Chunks<'a> {
    options: &'a EmbeddingBatchOptions,
    files: Vec<EmbeddingCopyFile>,
    current: Option<BufWriter<File>>,
}

impl<'a> Chunks<'a> {
    pub fn new(options: &'a EmbeddingBatchOptions) -> Self {
        Self {
            options,
            files: Vec::new(),
            current: None,
        }
    }

    fn open(&mut self) -> Result<()> {
        let path =
            Path::new(&self.options.output_directory).join(format!("{:06}.copy", self.files.len()));
        let mut writer = BufWriter::with_capacity(128 * 1024, File::create_new(&path)?);
        writer.write_all(HEADER)?;
        self.files.push(EmbeddingCopyFile {
            path: path.to_string_lossy().into_owned(),
            rows: 0,
        });
        self.current = Some(writer);
        Ok(())
    }

    pub fn append(&mut self, id: &str, digest: &[u8; 32], embedding: Embedding<'_>) -> Result<()> {
        if self.current.is_none() {
            self.open()?;
        }
        let writer = self.current.as_mut().context("Missing COPY writer")?;
        let image = self.options.job_type == "images";
        if self.options.job_type == "crawl_chunks" {
            let (uuid, index) = id.rsplit_once('-').context("Missing crawl index")?;
            // Manifest keys are unique as strings. Accept only the producer's canonical
            // representation so distinct keys cannot collapse into one binary pair.
            ensure!(
                uuid.len() == 36
                    && !uuid.bytes().any(|c| c.is_ascii_uppercase())
                    && (index == "0" || !index.starts_with('0'))
                    && index.bytes().all(|c| c.is_ascii_digit()),
                "Invalid crawl key"
            );
            let uuid = Uuid::parse_str(uuid).context("Invalid crawl UUID")?;
            let index: i32 = index.parse().context("Invalid crawl index")?;
            writer.write_all(&5_i16.to_be_bytes())?;
            field(writer, uuid.as_bytes())?;
            field(writer, &index.to_be_bytes())?;
        } else {
            let count: i16 = if image { 3 } else { 4 };
            writer.write_all(&count.to_be_bytes())?;
            field(writer, id.as_bytes())?;
        }
        field(writer, digest)?;
        // pgvector halfvec_recv reads int16 dimension, reserved zero and IEEE binary16 values.
        let mut vector = [0; 4 + 1536 * 2];
        vector[..2].copy_from_slice(&1536_i16.to_be_bytes());
        for (entry, dest) in embedding
            .values
            .iter()
            .zip(vector[4..].as_chunks_mut::<2>().0)
        {
            let value = entry.as_f64().context("Expected a numeric embedding")? as f32;
            let half = f16::from_f32(value);
            ensure!(half.is_finite(), "Embedding exceeds halfvec range");
            dest.copy_from_slice(&half.to_be_bytes());
        }
        field(writer, &vector)?;
        if !image {
            if let Some(count) = embedding.tokens {
                field(writer, &count.to_be_bytes())?;
            } else {
                writer.write_all(&NULL)?;
            }
        }
        let file = self.files.last_mut().context("Missing COPY metadata")?;
        file.rows += 1;
        if file.rows == self.options.chunk_size {
            self.close()?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        if let Some(mut writer) = self.current.take() {
            writer.write_all(&(-1_i16).to_be_bytes())?;
            writer.flush()?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Vec<EmbeddingCopyFile>> {
        self.close()?;
        Ok(self.files)
    }
}

fn field(writer: &mut impl Write, data: &[u8]) -> std::io::Result<()> {
    writer.write_all(&(data.len() as i32).to_be_bytes())?;
    writer.write_all(data)
}

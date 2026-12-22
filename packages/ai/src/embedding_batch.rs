mod copy;
mod vertex;

use crate::{EmbeddingBatchOptions, EmbeddingBatchOutput};
use anyhow::{ensure, Context, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};

const MAX_RESULT_LINE: usize = 256 * 1024;
const MAX_MANIFEST_LINE: usize = 256;
type Manifest = HashMap<String, [u8; 32]>;

// Read at most one line and a delimiter, even if the input has no newlines.
fn lines(
    path: &str,
    max_line: usize,
    remaining: &mut usize,
    visit: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<()> {
    let mut reader = BufReader::with_capacity(128 * 1024, File::open(path)?);
    let mut buffer = String::new();
    for number in 1_u64.. {
        buffer.clear();
        let bytes = reader
            .by_ref()
            .take((max_line + 1) as u64)
            .read_line(&mut buffer)?;
        if bytes == 0 {
            break;
        }
        *remaining = remaining
            .checked_sub(bytes)
            .context("Embedding stream exceeded its byte limit")?;
        let line = buffer.strip_suffix('\n').unwrap_or(&buffer);
        ensure!(
            line.len() <= max_line,
            "Embedding stream line exceeded its byte limit"
        );
        visit(line.strip_suffix('\r').unwrap_or(line)).with_context(|| format!("Line {number}"))?;
    }
    Ok(())
}

fn load_manifest(path: &str, records: usize) -> Result<Manifest> {
    let mut manifest = Manifest::new();
    let mut remaining = records * MAX_MANIFEST_LINE;
    lines(path, MAX_MANIFEST_LINE, &mut remaining, &mut |line| {
        if line.is_empty() {
            return Ok(());
        }
        let (id, hash) = line
            .split_once(',')
            .context("Malformed Vertex batch manifest row")?;
        ensure!(
            !id.is_empty()
                && !id.contains(['"', '\r', '\0'])
                && hash.len() == 64
                && !hash.bytes().any(|b| b.is_ascii_uppercase()),
            "Malformed Vertex batch manifest row"
        );
        let mut digest = [0; 32];
        hex::decode_to_slice(hash, &mut digest).context("Malformed manifest hash")?;
        ensure!(
            manifest.len() < records && manifest.insert(id.to_owned(), digest).is_none(),
            "Duplicate or excess submitted Vertex key"
        );
        Ok(())
    })?;
    ensure!(
        manifest.len() == records,
        "Vertex manifest does not contain every submitted row"
    );
    Ok(manifest)
}

pub(super) fn process(options: &EmbeddingBatchOptions) -> Result<EmbeddingBatchOutput> {
    let records = options.records as usize;
    ensure!(
        (1..=1_000_000).contains(&records) && options.chunk_size > 0,
        "Invalid batch size"
    );
    ensure!(
        (1..=records + 16).contains(&options.input_paths.len()),
        "Invalid shard count"
    );
    let prefix = match options.job_type.as_str() {
        "posts" => "post:",
        "topics" => "topic:",
        "rss_feed_items" => "rss_feed_item:",
        "images" => "image:",
        "crawl_chunks" => "crawl_chunk:",
        _ => anyhow::bail!("Unsupported embedding batch entity type"),
    };
    let mut manifest = load_manifest(&options.manifest_path, records).context("Vertex manifest")?;
    let mut remaining = records * (MAX_RESULT_LINE + 1) + 16 * 1024;
    let mut chunks = copy::Chunks::new(options);
    let mut failed_rows = 0;
    for (index, path) in options.input_paths.iter().enumerate() {
        lines(path, MAX_RESULT_LINE, &mut remaining, &mut |line| {
            if line.trim().is_empty() {
                return Ok(());
            }
            let result: vertex::Row =
                serde_json::from_str(line).context("Invalid Vertex result JSON")?;
            let failed = result.failed();
            let id = result
                .key(failed)
                .and_then(|k| k.strip_prefix(prefix))
                .context("Unexpected Vertex result key")?;
            // Removal proves membership and uniqueness without a second set of keys.
            let digest = manifest
                .remove(id)
                .context("Unexpected or duplicate Vertex result key")?;
            if failed {
                failed_rows += 1;
            } else {
                chunks.append(id, &digest, result.embedding()?)?;
            }
            Ok(())
        })
        .with_context(|| format!("Vertex shard {index}"))?;
    }
    ensure!(
        manifest.is_empty(),
        napi::Error::new(
            napi::Status::InvalidArg,
            "Vertex batch output is missing submitted rows"
        )
    );
    Ok(EmbeddingBatchOutput {
        files: chunks.finish()?,
        failed_rows,
    })
}

#[cfg(test)]
mod tests;

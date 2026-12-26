#![deny(clippy::all)]
#![warn(clippy::pedantic)]
#![allow(clippy::module_name_repetitions)]
#![allow(clippy::must_use_candidate)]
#![allow(clippy::missing_errors_doc)]
#![allow(clippy::needless_pass_by_value)]
#![allow(clippy::cast_possible_truncation)]
#![allow(clippy::cast_precision_loss)]
#![allow(clippy::cast_sign_loss)]
#![allow(clippy::cast_possible_wrap)]
#![allow(unused_doc_comments)]

// === N-API BRIDGE LAYER ===
//
// Thin translation layer between JavaScript and Rust. Mirrors each internal
// Rust type with a `#[napi]` type that can cross the JS/Rust boundary,
// converts between them via `From` impls, and runs CPU-intensive work on a
// bounded blocking pool (see `runtime`) so the Node.js event loop stays
// responsive.

use napi::bindgen_prelude::*;
use napi_derive::napi;

use vurst_runtime_rs as runtime;

mod embedding_batch;

#[napi(object)]
pub struct EmbeddingBatchOptions {
    pub input_paths: Vec<String>,
    pub manifest_path: String,
    pub output_directory: String,
    pub job_type: String,
    pub records: u32,
    pub chunk_size: u32,
}

#[napi(object)]
pub struct EmbeddingCopyFile {
    pub path: String,
    pub rows: u32,
}

#[napi(object)]
pub struct EmbeddingBatchOutput {
    pub files: Vec<EmbeddingCopyFile>,
    pub failed_rows: u32,
}

/// Stage validated Vertex JSONL as binary PostgreSQL COPY files in a caller-owned directory.
#[napi(js_name = "processEmbeddingBatch")]
pub async fn process_embedding_batch(
    options: EmbeddingBatchOptions,
) -> Result<EmbeddingBatchOutput> {
    runtime::await_blocking_result(runtime::spawn_blocking(move || {
        embedding_batch::process(&options).map_err(|e| {
            e.downcast::<Error>()
                .unwrap_or_else(|e| Error::from_reason(format!("{e:#}")))
        })
    }))
    .await
}

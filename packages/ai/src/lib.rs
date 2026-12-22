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
pub mod slop_detection;

pub use slop_detection::{detect_ai_generated_text, SlopClassification, SlopDetectionResult};

/// Maximum input size for text detection (10 MiB).
const SANITIZE_MAX_INPUT_BYTES: usize = 10 * 1024 * 1024;

// ============================================================================
// detect_ai_generated_text
// ============================================================================

#[napi(object)]
#[derive(Clone, Debug)]
pub struct NapiSlopDetectionResult {
    pub flagged: bool,
    pub confidence_score: f64,
    pub confidence_threshold: f64,
    pub classification: String,
    pub detector: String,
    pub detector_model_version: String,
}

impl From<slop_detection::SlopDetectionResult> for NapiSlopDetectionResult {
    fn from(result: slop_detection::SlopDetectionResult) -> Self {
        Self {
            flagged: result.flagged,
            confidence_score: f64::from(result.confidence_score),
            confidence_threshold: f64::from(result.confidence_threshold),
            classification: match result.classification {
                slop_detection::SlopClassification::Ai => "ai".to_string(),
                slop_detection::SlopClassification::Human => "human".to_string(),
            },
            detector: result.detector.to_string(),
            detector_model_version: result.detector_model_version.to_string(),
        }
    }
}

#[napi(js_name = "detectAiGeneratedText")]
pub async fn detect_ai_generated_text_napi(
    text: Buffer,
    confidence_threshold: Option<f64>,
) -> Result<NapiSlopDetectionResult> {
    if text.len() > SANITIZE_MAX_INPUT_BYTES {
        return Err(Error::from_reason(format!(
            "Input too large: {} bytes (max {SANITIZE_MAX_INPUT_BYTES} bytes)",
            text.len()
        )));
    }

    let decoded = String::from_utf8(text.into())
        .map_err(|e| Error::from_reason(format!("Invalid UTF-8 in text: {e}")))?;
    let threshold_f64 = confidence_threshold.unwrap_or(0.95);
    if !threshold_f64.is_finite() || !(0.0..=1.0).contains(&threshold_f64) {
        return Err(Error::from_reason(
            "confidenceThreshold must be between 0.0 and 1.0".to_string(),
        ));
    }
    #[allow(clippy::cast_possible_truncation)] // validated finite and bounded
    let threshold = threshold_f64 as f32;

    runtime::await_blocking_result(runtime::spawn_blocking(move || {
        slop_detection::detect_ai_generated_text(&decoded, threshold)
            .map(std::convert::Into::into)
            .map_err(Error::from_reason)
    }))
    .await
}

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

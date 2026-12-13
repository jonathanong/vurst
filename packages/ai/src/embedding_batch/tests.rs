use super::{lines, process, vertex::Row, EmbeddingBatchOptions};
use serde_json::json;
use std::fs;
use tempfile::TempDir;

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/embedding-batch/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn options(dir: &TempDir) -> EmbeddingBatchOptions {
    EmbeddingBatchOptions {
        input_paths: ["first.jsonl", "failed.jsonl", "second.jsonl"]
            .map(fixture)
            .into(),
        manifest_path: fixture("batch.csv"),
        output_directory: dir.path().to_string_lossy().into_owned(),
        job_type: "posts".into(),
        records: 3,
        chunk_size: 1,
    }
}

#[test]
fn validates_shards_and_emits_independent_binary_copy_files() {
    let dir = TempDir::new().unwrap();
    let result = process(&options(&dir)).unwrap();
    assert_eq!(result.failed_rows, 1);
    assert_eq!(result.files.len(), 2);
    assert_eq!(result.files[0].rows, 1);
    let first = fs::read(&result.files[0].path).unwrap();
    assert_eq!(&first[..11], b"PGCOPY\n\xff\r\n\0");
    assert_eq!(&first[19..26], &[0, 4, 0, 0, 0, 1, b'c']);
    assert_eq!(&first[30..62], &[0x33; 32]);
    assert_eq!(&first[62..70], &[0, 0, 12, 4, 6, 0, 0, 0]);
    assert_eq!(
        &first[70..86],
        &[0x3c, 0, 0xb8, 0, 0x3c, 0, 0x3c, 2, 0x7b, 0xff, 0, 1, 0, 0, 0x04, 0]
    );
    assert_eq!(&first[3142..], &[0, 0, 0, 4, 0, 0, 0, 7, 255, 255]);
    let second = fs::read(&result.files[1].path).unwrap();
    assert_eq!(second[25], b'a');
    assert_eq!(&second[30..62], &[0x11; 32]);
    assert_eq!(&second[3142..], &[255; 6]);
    assert!(
        process(&options(&dir)).is_err(),
        "must not overwrite existing files"
    );
}

#[test]
fn image_omits_tokens_and_chunk_uses_binary_uuid_index_and_token_count() {
    for (job, fixture_id) in [("images", "image"), ("crawl_chunks", "crawl")] {
        let dir = TempDir::new().unwrap();
        let input = EmbeddingBatchOptions {
            job_type: job.into(),
            manifest_path: fixture(&format!("{fixture_id}.csv")),
            input_paths: vec![fixture(&format!("{fixture_id}.jsonl"))],
            records: 1,
            chunk_size: 1000,
            ..options(&dir)
        };
        let result = process(&input).unwrap();
        assert_eq!(result.failed_rows, 0);
        let bytes = fs::read(&result.files[0].path).unwrap();
        if job == "images" {
            assert_eq!(&bytes[19..26], &[0, 3, 0, 0, 0, 1, b'a']);
            assert_eq!(&bytes[3142..], &[255, 255]);
        } else {
            assert_eq!(&bytes[19..25], &[0, 5, 0, 0, 0, 16]);
            assert_eq!(
                hex::encode(&bytes[25..41]),
                "0193760d6f6674edaa6514500b785594"
            );
            assert_eq!(&bytes[41..49], &[0, 0, 0, 4, 0, 0, 0, 42]);
            assert_eq!(&bytes[3165..], &[0, 0, 0, 4, 0, 0, 0, 234, 255, 255]);
        }
    }
}

#[test]
fn rejects_duplicate_missing_or_unexpected_keys_and_invalid_jobs() {
    let dir = TempDir::new().unwrap();
    for job in ["topics", "rss_feed_items", "unknown"] {
        let input = EmbeddingBatchOptions {
            job_type: job.into(),
            ..options(&dir)
        };
        assert!(process(&input).is_err());
    }
    let mut input = options(&dir);
    input.manifest_path = fixture("duplicate.csv");
    assert!(process(&input).is_err());
    let mut input = options(&dir);
    input.input_paths = vec![fixture("failed.jsonl")];
    assert!(process(&input).is_err());
    input.input_paths.push(fixture("failed.jsonl"));
    assert!(process(&input).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn enforces_line_and_byte_limits() {
    let file = fixture("failed.jsonl");
    let mut limit = 128;
    assert!(lines(&file, 8, &mut limit, &mut |_| Ok(())).is_err());
    assert!(lines(&file, 128, &mut 1, &mut |_| Ok(())).is_err());
}

#[test]
fn rejects_invalid_vectors_and_non_integer_token_counts() {
    let dir = TempDir::new().unwrap();
    let mut input = options(&dir);
    input.job_type = "images".into();
    input.records = 1;
    input.manifest_path = fixture("image.csv");
    input.input_paths = vec![fixture("invalid.jsonl")];
    assert!(process(&input).is_err());
    for token in [
        json!(-1),
        json!(1.1),
        json!("1x"),
        json!(null),
        json!(2_147_483_648_u64),
    ] {
        let row: Row = serde_json::from_value(
            json!({"response":{"embedding":{"values":vec![0;1536]},"tokenCount":token}}),
        )
        .unwrap();
        assert!(row.embedding().is_err());
    }
}

#[test]
fn provider_errors_take_precedence_over_success() {
    for value in [
        json!({"error":"failed"}),
        json!({"status":{"message":"retry"}}),
        json!({"status":{"code":1}}),
    ] {
        let row: Row = serde_json::from_value(value).unwrap();
        assert!(row.failed());
    }
}

#[test]
fn rejects_invalid_counts_shards_and_manifests() {
    let dir = TempDir::new().unwrap();
    let mut input = options(&dir);
    input.chunk_size = 0;
    assert!(process(&input).is_err());
    input.chunk_size = 1000;
    input.input_paths.clear();
    assert!(process(&input).is_err());
    let mut input = options(&dir);
    for file in ["bad-manifest.csv", "image.csv"] {
        input.manifest_path = fixture(file);
        assert!(process(&input).is_err());
    }
}

#[test]
fn writes_multiple_rows_before_a_single_trailer() {
    let dir = TempDir::new().unwrap();
    let mut input = options(&dir);
    input.chunk_size = 1000;
    let result = process(&input).unwrap();
    assert_eq!(result.files.len(), 1);
    assert_eq!(result.files[0].rows, 2);
    let bytes = fs::read(&result.files[0].path).unwrap();
    assert_eq!(&bytes[3150..3157], &[0, 4, 0, 0, 0, 1, b'a']);
}

#[test]
fn rejects_malformed_crawl_index_and_half_overflow() {
    let dir = TempDir::new().unwrap();
    let mut input = options(&dir);
    input.job_type = "crawl_chunks".into();
    let mut chunks = super::copy::Chunks::new(&input);
    let row: Row =
        serde_json::from_value(json!({"response":{"embedding":{"values":vec![65520;1536]}}}))
            .unwrap();
    assert!(chunks
        .append("bad-key", &[0; 32], row.embedding().unwrap())
        .is_err());
    assert!(chunks
        .append(
            "0193760d-6f66-74ed-aa65-14500b785594-0",
            &[0; 32],
            row.embedding().unwrap()
        )
        .is_err());
}

#[test]
fn rejects_textual_aliases_for_a_binary_crawl_key() {
    let dir = TempDir::new().unwrap();
    let mut input = options(&dir);
    input.job_type = "crawl_chunks".into();
    let mut chunks = super::copy::Chunks::new(&input);
    let row: Row =
        serde_json::from_str(&fs::read_to_string(fixture("crawl.jsonl")).unwrap()).unwrap();
    for id in [
        "0193760D-6F66-74ED-AA65-14500B785594-42",
        "0193760d-6f66-74ed-aa65-14500b785594-042",
    ] {
        assert!(
            chunks
                .append(id, &[0; 32], row.embedding().unwrap())
                .is_err(),
            "{id}"
        );
    }
}

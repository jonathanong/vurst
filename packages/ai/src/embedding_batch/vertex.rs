use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
pub(super) struct Row {
    key: Option<String>,
    instance: Option<Value>,
    error: Option<Value>,
    status: Option<Value>,
    response: Option<Value>,
}

pub(super) struct Embedding<'a> {
    pub values: &'a [Value],
    pub tokens: Option<i32>,
}

impl Row {
    pub fn key(&self, failed: bool) -> Option<&str> {
        if self.key.is_none() && failed {
            return self.instance.as_ref()?.get("key")?.as_str();
        }
        self.key.as_deref()
    }

    pub fn failed(&self) -> bool {
        let Some(status) = self.error.as_ref().or(self.status.as_ref()) else {
            return false;
        };
        status.as_str().is_some_and(|s| !s.trim().is_empty())
            || status
                .get("code")
                .and_then(Value::as_f64)
                .is_some_and(|v| v > 0.0 && v.fract() == 0.0)
            || status
                .get("message")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
    }

    pub fn embedding(&self) -> Result<Embedding<'_>> {
        let response = self.response.as_ref().context("Missing Vertex response")?;
        let values = response["embedding"]["values"]
            .as_array()
            .context("Missing embedding values")?;
        ensure!(values.len() == 1536, "Expected 1536 embedding values");
        let tokens = response.get("tokenCount").map(token_count).transpose()?;
        Ok(Embedding { values, tokens })
    }
}

fn token_count(raw: &Value) -> Result<i32> {
    match raw {
        Value::String(s) if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) => {
            s.parse().context("Invalid token count")
        }
        Value::Number(n) => {
            let count = n.as_f64().context("Invalid token count")?;
            ensure!(
                (0.0..=f64::from(i32::MAX)).contains(&count) && count.fract() == 0.0,
                "Invalid token count"
            );
            Ok(count as i32)
        }
        _ => anyhow::bail!("Invalid token count"),
    }
}

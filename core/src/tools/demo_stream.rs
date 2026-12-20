//! `demo-stream`, in debug builds only: writes a paragraph word by word, to
//! check the streaming path in the running app before any skill filled a section
//! exists. Its config can make it slow or fail:
//! `"plugins": {"demo-stream": {"delay_ms": 80, "fail": false}}`.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;

use super::{Context, Kind, Fill, FillError, FillInput, Setting, Sink};

const TEXT: &str = "A good day starts with a plan. This paragraph arrives one word at a time, \
the way an agent's answer will, so the section shows its text as it is written.";

pub struct DemoStream;

#[async_trait]
impl Fill for DemoStream {
    fn name(&self) -> &'static str {
        "demo-stream"
    }

    fn title(&self) -> &'static str {
        "Streaming demo (debug builds)"
    }

    fn settings(&self) -> Vec<Setting> {
        vec![
            Setting {
                key: "delay_ms",
                label: "Pause between words",
                help: "In milliseconds, 0 to 5000.",
                kind: Kind::Number,
                secret: false,
                default: Value::from(80),
            },
            Setting {
                key: "fail",
                label: "Fail at the end",
                help: "To see how a failed run looks.",
                kind: Kind::Bool,
                secret: false,
                default: Value::from(false),
            },
        ]
    }

    fn check(&self, key: &str, value: Value) -> Result<Value, String> {
        match key {
            "delay_ms" if !value.as_u64().is_some_and(|ms| ms <= 5000) => Err("The pause should be whole milliseconds, 0 to 5000".to_owned()),
            _ => Ok(value),
        }
    }

    async fn fill(&self, input: FillInput, _ctx: &Context, out: &mut Sink) -> Result<(), FillError> {
        let delay = Duration::from_millis(input.config["delay_ms"].as_u64().unwrap_or(80));
        out.push(&format!("Written at {} for {}.\n\n", input.now, input.date));
        for (i, word) in TEXT.split(' ').enumerate() {
            tokio::time::sleep(delay).await;
            out.push(&if i == 0 { word.to_owned() } else { format!(" {word}") });
        }
        if input.config["fail"].as_bool() == Some(true) {
            return Err(FillError::Failed("The demo was told to fail".to_owned()));
        }
        Ok(())
    }
}

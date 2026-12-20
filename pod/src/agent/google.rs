//! Google's Gemini API behind the adapter (model.rs): `generateContent`,
//! whole and streamed, translated both ways so the loop (`Agent::ask`)
//! sees what it sees from Anthropic. A request's messages, written as
//! Anthropic's (text, `tool_use`, `tool_result`, `image` blocks), become
//! Gemini's `contents`; an answer's parts become the same kinds of blocks,
//! which the loop sends back as they came (`model::echo`).
//!
//! Four things differ and are handled here:
//!
//! - A tool call carries a thought signature (`thoughtSignature` on its
//!   part), which the next request must send back on the same part or be
//!   refused. It is kept as `signature` on the `tool_use` block.
//! - A tool's result names its tool (`functionResponse.name`), which
//!   Anthropic's `tool_result` doesn't: found from the call of its id.
//! - Thoughts count in `maxOutputTokens`, so the limit sent is the
//!   answer's plus room for them (`thinking_room`).
//! - Nothing marks what to cache: Google caches a prompt's start by itself
//!   (from 4,096 tokens) and counts what it read in `cachedContentTokenCount`.
//!
//! Shapes as of Google's docs on 2026-11-13 (docs/areas/agent.md, Models).
//!
//! Also here, Google's Decisions API (`decide`): a closed question
//! answered with a probability by a decision model, which writes no text.

use std::time::Duration;

use serde_json::{Value, json};

use super::model::{Answer, Ask, Failure, STREAM_IDLE, Streamed, Timing, Usage, root_cause};

pub const GOOGLE: &str = "google";
pub const GOOGLE_URL: &str = "https://generativelanguage.googleapis.com";

/// How hard to think, in Google's words: its levels are `minimal` (Gemini
/// Helium's, 2026-12-18: as little as it can), `low`, `medium`, `high` and
/// `xhigh`; any other is left to the model's own.
fn thinking_level(effort: &str) -> Option<&'static str> {
    match effort {
        "minimal" => Some("minimal"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" | "max" => Some("xhigh"),
        _ => None,
    }
}

/// A block's text: its own, or its text blocks' joined.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// An image block as Gemini's part.
fn image_part(block: &Value) -> Option<Value> {
    let source = &block["source"];
    Some(json!({ "inlineData": { "mimeType": source["media_type"].as_str()?, "data": source["data"].as_str()? } }))
}

/// The conversation as Gemini's `contents`.
fn contents(messages: &[Value]) -> Vec<Value> {
    // Each call's tool, by its id: a result must name it.
    let names: std::collections::HashMap<&str, &str> = messages
        .iter()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| Some((b["id"].as_str()?, b["name"].as_str()?)))
        .collect();
    let mut out = Vec::new();
    for message in messages {
        let role = if message["role"] == "assistant" { "model" } else { "user" };
        let mut parts = Vec::new();
        match &message["content"] {
            Value::String(text) => parts.push(json!({ "text": text })),
            Value::Array(blocks) => {
                for block in blocks {
                    let mut part = match block["type"].as_str() {
                        Some("text") => match block["text"].as_str() {
                            Some(text) if !text.is_empty() => json!({ "text": text }),
                            _ => continue,
                        },
                        Some("image") => match image_part(block) {
                            Some(part) => part,
                            None => continue,
                        },
                        Some("tool_use") => {
                            let mut call = json!({ "name": block["name"], "args": block["input"] });
                            // An id of our own making (`NO_ID`) isn't Google's to match.
                            if block.get(NO_ID).is_none() {
                                call["id"] = block["id"].clone();
                            }
                            json!({ "functionCall": call })
                        }
                        Some("tool_result") => {
                            let id = block["tool_use_id"].as_str().unwrap_or_default();
                            let said = text_of(&block["content"]);
                            let field = if block["is_error"] == true { "error" } else { "output" };
                            let mut response = json!({ "name": names.get(id).copied().unwrap_or_default(), "response": { field: said } });
                            if !id.starts_with(OUR_ID) {
                                response["id"] = json!(id);
                            }
                            // What a tool shows (a photo) goes with its result.
                            let shown: Vec<Value> = block["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "image").filter_map(image_part).collect();
                            if !shown.is_empty() {
                                response["parts"] = json!(shown);
                            }
                            json!({ "functionResponse": response })
                        }
                        // Its thinking isn't sent back: the signatures carry it.
                        _ => continue,
                    };
                    if let Some(signature) = block["signature"].as_str().filter(|s| !s.is_empty()) {
                        part["thoughtSignature"] = json!(signature);
                    }
                    parts.push(part);
                }
            }
            _ => {}
        }
        if !parts.is_empty() {
            out.push(json!({ "role": role, "parts": parts }));
        }
    }
    out
}

/// Marks a call's id as made here, when Google gave none.
const NO_ID: &str = "no_id";
const OUR_ID: &str = "todayd-call-";

/// Room for its thinking, on top of the answer's `max_tokens`: Google
/// counts thoughts in `maxOutputTokens`, and a small answer's limit went to
/// them (2026-11-13: routing a log at effort `low`, limit 1,200, thought for
/// about 1,130 tokens and was cut 70 into its JSON). By effort, as how much
/// it thinks goes by it; a guess from that one call, to raise if an answer
/// is cut again (`usage.jsonl`: its output at exactly the limit plus this).
fn thinking_room(effort: &str) -> u32 {
    match effort {
        "minimal" => 2_000,
        "low" => 4_000,
        "medium" => 8_000,
        "high" => 16_000,
        _ => 32_000,
    }
}

/// The body of a request for one answer.
fn request_body(ask: &Ask<'_>, stream: bool) -> Value {
    let mut thinking = json!({});
    if let Some(level) = thinking_level(ask.effort) {
        thinking["thinkingLevel"] = json!(level);
    }
    if stream {
        // A summary of its thinking as it goes, for "thinking…" in the thread.
        thinking["includeThoughts"] = json!(true);
    }
    // `store: false` keeps the request out of the project's logs in AI
    // Studio, whatever the project's setting (a request's flag wins over
    // it, by Google's docs): whoever holds the key can't read the prompts
    // there. Sent on every request, the person's own key too.
    let mut body = json!({
        "contents": contents(&ask.messages),
        "generationConfig": { "maxOutputTokens": ask.max_tokens + thinking_room(ask.effort), "thinkingConfig": thinking },
        "store": false,
    });
    let system: Vec<Value> = std::iter::once(ask.system).chain(ask.context.iter().map(String::as_str)).filter(|t| !t.trim().is_empty()).map(|t| json!({ "text": t })).collect();
    if !system.is_empty() {
        body["systemInstruction"] = json!({ "parts": system });
    }
    if !ask.tools.is_empty() {
        let declarations: Vec<Value> = ask.tools.iter().map(|t| json!({ "name": t["name"], "description": t["description"], "parametersJsonSchema": t["input_schema"] })).collect();
        body["tools"] = json!([{ "functionDeclarations": declarations }]);
        if ask.answer_now {
            // The tools stay declared: the conversation holds their calls.
            body["toolConfig"] = json!({ "functionCallingConfig": { "mode": "NONE" } });
        }
    }
    body
}

fn request(http: &reqwest::Client, base: &str, key: &str, model: &str, ask: &Ask<'_>, stream: bool) -> reqwest::RequestBuilder {
    let method = if stream { "streamGenerateContent?alt=sse" } else { "generateContent" };
    http.post(format!("{}/v1beta/models/{model}:{method}", base.trim_end_matches('/')))
        .header("x-goog-api-key", key)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(request_body(ask, stream).to_string())
}

fn unreached(e: reqwest::Error) -> Failure {
    Failure(if e.is_timeout() { "Google took too long to answer".into() } else { format!("Could not reach Google: {}", root_cause(&e)) })
}

/// What one response added.
#[derive(Debug, PartialEq, Eq)]
enum Grew {
    Nothing,
    Text,
    Usage,
    /// The thinking block at this index started or grew.
    Thinking(usize),
}

/// An answer as its responses have built it: one whole, or a stream's.
struct Taken {
    text: String,
    usage: Usage,
    model: String,
    /// Google's reason for ending, once given.
    finish: Option<String>,
    blocks: Vec<Value>,
    id: String,
}

impl Taken {
    fn new(model: &str) -> Self {
        Self { text: String::new(), usage: Usage::default(), model: model.to_owned(), finish: None, blocks: Vec::new(), id: String::new() }
    }

    /// Takes in one response (a stream's chunk, or the whole answer): the
    /// most telling thing it added.
    fn take(&mut self, value: &Value) -> Result<Grew, Failure> {
        if let Some(error) = value.get("error") {
            return Err(Failure(format!("Google had a problem: {}", error["message"].as_str().unwrap_or("no reason given"))));
        }
        if value["promptFeedback"]["blockReason"].is_string() {
            return Err(Failure("The model declined to answer".into()));
        }
        if let Some(model) = value["modelVersion"].as_str() {
            model.clone_into(&mut self.model);
        }
        if let Some(id) = value["responseId"].as_str() {
            id.clone_into(&mut self.id);
        }
        let mut grew = Grew::Nothing;
        let usage = &value["usageMetadata"];
        if usage.is_object() {
            let count = |field: &str| usage[field].as_u64().unwrap_or(0);
            // The prompt's count includes what was read from the cache.
            let (prompt, cached) = (count("promptTokenCount") + count("toolUsePromptTokenCount"), count("cachedContentTokenCount"));
            self.usage = Usage { input: prompt.saturating_sub(cached), output: count("candidatesTokenCount") + count("thoughtsTokenCount"), cache_write: 0, cache_read: cached, cache_write_1h: 0 };
            grew = Grew::Usage;
        }
        let candidate = &value["candidates"][0];
        for part in candidate["content"]["parts"].as_array().into_iter().flatten() {
            let signature = part["thoughtSignature"].as_str().filter(|s| !s.is_empty());
            let last = self.blocks.last_mut();
            if let Some(call) = part.get("functionCall") {
                let mut block = json!({ "type": "tool_use", "id": call["id"], "name": call["name"], "input": if call["args"].is_object() { call["args"].clone() } else { json!({}) } });
                if !call["id"].is_string() {
                    block["id"] = json!(format!("{OUR_ID}{}", self.blocks.len()));
                    block[NO_ID] = json!(true);
                }
                if let Some(signature) = signature {
                    block["signature"] = json!(signature);
                }
                self.blocks.push(block);
            } else if let Some(text) = part["text"].as_str() {
                let kind = if part["thought"] == true { "thinking" } else { "text" };
                // A part goes on with the block before it, if of its kind and
                // not yet signed: a signature closes its part.
                let block = match last {
                    Some(block) if block["type"] == kind && block.get("signature").is_none() => {
                        block[kind] = json!(format!("{}{text}", block[kind].as_str().unwrap_or_default()));
                        block
                    }
                    _ if text.is_empty() && signature.is_none() => continue,
                    _ => {
                        self.blocks.push(json!({ "type": kind, kind: text }));
                        self.blocks.last_mut().expect("just pushed")
                    }
                };
                if let Some(signature) = signature {
                    block["signature"] = json!(signature);
                }
                if kind == "text" {
                    self.text.push_str(text);
                    if !text.is_empty() {
                        grew = Grew::Text;
                    }
                } else if !text.is_empty() {
                    grew = Grew::Thinking(self.blocks.len() - 1);
                }
            }
        }
        if let Some(finish) = candidate["finishReason"].as_str() {
            self.finish = Some(finish.to_owned());
        }
        Ok(grew)
    }

    /// The answer, once Google has said why it ended.
    fn answer(self, timing: Timing) -> Result<Answer, Failure> {
        let calls = self.blocks.iter().any(|b| b["type"] == "tool_use");
        let stop = match self.finish.as_deref() {
            None => return Err(Failure("Google's answer was cut off".into())),
            Some("STOP") => if calls { "tool_use" } else { "end_turn" },
            Some("MAX_TOKENS") => "max_tokens",
            Some("SAFETY" | "RECITATION" | "LANGUAGE" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII") => return Err(Failure("The model declined to answer".into())),
            Some(other) => return Err(Failure(format!("Google's model stopped without an answer ({other})"))),
        };
        Ok(Answer { timing, text: self.text.trim().to_owned(), usage: self.usage, model: self.model, blocks: self.blocks, stop: Some(stop.to_owned()) })
    }
}

/// One message to `model` at `base`, answered whole.
pub async fn ask(http: &reqwest::Client, base: &str, key: &str, model: &str, ask: Ask<'_>) -> Result<Answer, Failure> {
    let response = request(http, base, key, model, &ask, false).timeout(Duration::from_secs(120)).send().await.map_err(unreached)?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|e| Failure(format!("Google's answer was cut off: {e}")))?;
    if !status.is_success() {
        return Err(refused(status.as_u16(), &bytes));
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Failure("Google's answer wasn't what Todayd expected".into()))?;
    let mut taken = Taken::new(model);
    taken.take(&value)?;
    let mut answer = taken.answer(Timing::default())?;
    // As Anthropic's whole answers: its text, no blocks to send back.
    answer.blocks = Vec::new();
    Ok(answer)
}

/// One message to `model` at `base`, streamed: `on_grow` as for Anthropic
/// (`model::stream`). The stream is a line of `data:` per response, each a
/// whole one, and ends by closing.
pub async fn stream(http: &reqwest::Client, base: &str, key: &str, model: &str, ask: &Ask<'_>, mut on_grow: impl FnMut(Streamed)) -> Result<Answer, Failure> {
    let started = std::time::Instant::now();
    let ms = |since: std::time::Instant| u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut response = tokio::time::timeout(STREAM_IDLE, request(http, base, key, model, ask, true).send())
        .await
        .map_err(|_| Failure("Google took too long to answer".into()))?
        .map_err(unreached)?;
    let mut timing = Timing { headers_ms: ms(started), ..Timing::default() };
    let status = response.status();
    if !status.is_success() {
        let bytes = response.bytes().await.unwrap_or_default();
        return Err(refused(status.as_u16(), &bytes));
    }
    let mut taken = Taken::new(model);
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let chunk = tokio::time::timeout(STREAM_IDLE, response.chunk())
            .await
            .map_err(|_| Failure("Google stopped answering midway".into()))?
            .map_err(|e| Failure(format!("Google's answer was cut off: {}", root_cause(&e))))?;
        let Some(chunk) = chunk else {
            break;
        };
        pending.extend_from_slice(&chunk);
        while let Some(end) = pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data.is_empty() {
                continue;
            }
            let value: Value = serde_json::from_str(data).map_err(|_| Failure("Google's answer wasn't what Todayd expected".into()))?;
            if timing.first_ms == 0 {
                timing.first_ms = ms(started);
            }
            match taken.take(&value)? {
                Grew::Text => on_grow(Streamed::Text(&taken.text)),
                Grew::Thinking(i) => on_grow(Streamed::Thinking(taken.blocks[i]["thinking"].as_str().unwrap_or_default())),
                Grew::Usage => on_grow(Streamed::Usage(&taken.model, taken.usage)),
                Grew::Nothing => {}
            }
        }
    }
    timing.total_ms = ms(started);
    taken.id.clone_into(&mut timing.request_id);
    taken.answer(timing)
}

/// A yes/no question for a decision model. It is given no system prompt
/// and no examples: the question and what yes and no mean are all it has.
pub struct YesNo<'a> {
    pub question: &'a str,
    pub yes: &'a str,
    pub no: &'a str,
}

/// How long a decision may take: Google says 120 to 170 ms (205 at the
/// median from a laptop, 2026-12-17), and an
/// answer waits on it (answers.rs).
const DECISION_TIME: Duration = Duration::from_secs(2);

/// Asks the decision model `model` at `base` one yes/no question about
/// `input` (`POST /v1beta/decisions`): the probability of yes, 0 to 1
/// (Decision 1 kept to 0.01 to 0.99), and what the call took. The shapes
/// are from Google's docs of 2026-11-11, and the real API took them on
/// 2026-11-13, Decision 2 the same on 2026-12-17.
pub async fn decide(http: &reqwest::Client, base: &str, key: &str, model: &str, input: &str, asked: &YesNo<'_>) -> Result<(f64, Usage, Timing), Failure> {
    let (yes, usage, timing) = decide_all(http, base, key, model, input, std::slice::from_ref(asked)).await?;
    Ok((yes[0], usage, timing))
}

/// Asks the decision model several yes/no questions about `input` in one
/// call: the probability of yes for each, in their order. One question is
/// keyed `q`, as the real API took it on 2026-11-13; several are `q0`,
/// `q1`…, which the real API takes (152 picks of skills asked again on
/// 2026-12-17). An answer missing for any question fails the whole call.
pub async fn decide_all(http: &reqwest::Client, base: &str, key: &str, model: &str, input: &str, asked: &[YesNo<'_>]) -> Result<(Vec<f64>, Usage, Timing), Failure> {
    let started = std::time::Instant::now();
    let id = |n: usize| if asked.len() == 1 { "q".to_owned() } else { format!("q{n}") };
    let questions: serde_json::Map<String, Value> = asked
        .iter()
        .enumerate()
        .map(|(n, a)| (id(n), json!({ "type": "noul", "instructions": a.question, "criteria": { "true_description": a.yes, "false_description": a.no } })))
        .collect();
    let body = json!({ "model": model, "input": input, "questions": questions });
    let response = http
        .post(format!("{}/v1beta/decisions", base.trim_end_matches('/')))
        .header("x-goog-api-key", key)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.to_string())
        .timeout(DECISION_TIME)
        .send()
        .await
        .map_err(unreached)?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|e| Failure(format!("Google's answer was cut off: {e}")))?;
    if !status.is_success() {
        return Err(refused(status.as_u16(), &bytes));
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Failure("Google's answer wasn't what Todayd expected".into()))?;
    let yes: Option<Vec<f64>> = (0..asked.len()).map(|n| value["answers"][id(n)]["noul"].as_f64().filter(|p| (0.0..=1.0).contains(p))).collect();
    let yes = yes.filter(|all| !all.is_empty()).ok_or_else(|| Failure("Google's decision wasn't what Todayd expected".into()))?;
    let usage = Usage { input: value["usage"]["total_input_tokens"].as_u64().unwrap_or(0), ..Usage::default() };
    let total_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok((yes, usage, Timing { total_ms, ..Timing::default() }))
}

/// An error answer from Google, in words: its own message, after what it
/// most likely means here. A key Google doesn't know is a 400.
fn refused(status: u16, body: &[u8]) -> Failure {
    let message = serde_json::from_slice::<Value>(body).ok().and_then(|v| v["error"]["message"].as_str().map(str::to_owned)).unwrap_or_else(|| format!("HTTP {status}"));
    let meaning = match status {
        400 if message.contains("API key") => "Google refused the key",
        401 => "Google refused the key",
        402 => "Google needs a payment",
        403 => "Google didn't allow the key to do this",
        404 => "Google doesn't have this model for the key",
        429 => "Too many requests for the Google key just now, or its quota is used up",
        500..=599 => "Google had a problem",
        _ => "Google refused the request",
    };
    Failure(format!("{meaning}: {message}"))
}

#[cfg(test)]
pub(super) fn refused_for_test(status: u16) -> String {
    refused(status, b"").0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::model::{Turn, echo, messages};

    fn asked<'a>(messages: Vec<Value>, tools: &'a [Value]) -> Ask<'a> {
        Ask { system: "You are Juno.", context: &[], messages, tools, max_tokens: 100, effort: "medium", answer_now: false, long_cache: false, once: false }
    }

    #[test]
    fn a_request_is_written_in_googles_words() {
        let tools = [json!({ "name": "read_day", "description": "Reads a day.", "input_schema": { "type": "object", "properties": { "date": { "type": "string" } } } })];
        let context = ["What I remember.".to_owned(), String::new()];
        let ask = Ask { context: &context, ..asked(messages(&[Turn { agent: false, text: "hi".into() }, Turn { agent: true, text: "Hello.".into() }, Turn { agent: false, text: "And?".into() }]), &tools) };
        let body = request_body(&ask, true);
        // Never in the project's logs, streamed or whole.
        assert_eq!(body["store"], json!(false));
        assert_eq!(request_body(&ask, false)["store"], json!(false));
        assert_eq!(body["systemInstruction"], json!({ "parts": [{ "text": "You are Juno." }, { "text": "What I remember." }] }));
        assert_eq!(body["contents"], json!([{ "role": "user", "parts": [{ "text": "hi" }] }, { "role": "model", "parts": [{ "text": "Hello." }] }, { "role": "user", "parts": [{ "text": "And?" }] }]));
        assert_eq!(body["generationConfig"], json!({ "maxOutputTokens": 8_100, "thinkingConfig": { "thinkingLevel": "medium", "includeThoughts": true } }));
        // A small answer's limit keeps room for the thinking Google counts in it.
        assert_eq!(request_body(&Ask { max_tokens: 1_200, effort: "low", ..asked(messages(&[Turn { agent: false, text: "hi".into() }]), &[]) }, false)["generationConfig"]["maxOutputTokens"], 5_200);
        // The least thinking: Google's own word for it, and little room.
        assert_eq!(request_body(&Ask { max_tokens: 1_200, effort: "minimal", ..asked(messages(&[Turn { agent: false, text: "hi".into() }]), &[]) }, false)["generationConfig"], json!({ "maxOutputTokens": 3_200, "thinkingConfig": { "thinkingLevel": "minimal" } }));
        assert_eq!(body["tools"][0]["functionDeclarations"][0], json!({ "name": "read_day", "description": "Reads a day.", "parametersJsonSchema": { "type": "object", "properties": { "date": { "type": "string" } } } }));
        assert!(body.get("toolConfig").is_none());
        // A last round keeps its tools and may call none; whole, no thoughts asked.
        let body = request_body(&Ask { answer_now: true, ..ask }, false);
        assert_eq!(body["toolConfig"]["functionCallingConfig"]["mode"], "NONE");
        assert!(body["generationConfig"]["thinkingConfig"].get("includeThoughts").is_none());
    }

    #[test]
    fn a_stream_of_calls_goes_back_with_its_signature_and_each_results_tool() {
        let mut taken = Taken::new("gemini-helium");
        let chunks = [
            json!({ "candidates": [{ "content": { "parts": [{ "text": "Let me ", "thought": true }] } }], "modelVersion": "gemini-helium", "responseId": "r1" }),
            json!({ "candidates": [{ "content": { "parts": [{ "text": "look.", "thought": true }] } }] }),
            json!({ "candidates": [{ "content": { "parts": [
                { "functionCall": { "name": "read_day", "args": { "date": "2026-11-04" }, "id": "c1" }, "thoughtSignature": "sig" },
                { "functionCall": { "name": "search", "args": { "words": "tea" } } },
            ] }, "finishReason": "STOP" }], "usageMetadata": { "promptTokenCount": 5000, "cachedContentTokenCount": 4200, "candidatesTokenCount": 30, "thoughtsTokenCount": 70 } }),
        ];
        let grew: Vec<Grew> = chunks.iter().map(|c| taken.take(c).unwrap()).collect();
        assert_eq!(grew, [Grew::Thinking(0), Grew::Thinking(0), Grew::Usage]);
        let answer = taken.answer(Timing::default()).unwrap();
        assert_eq!(answer.stop.as_deref(), Some("tool_use"));
        // What was read from the cache isn't counted as input again; thinking is output.
        assert_eq!(answer.usage, Usage { input: 800, output: 100, cache_write: 0, cache_read: 4200, cache_write_1h: 0 });
        assert_eq!(answer.blocks[0], json!({ "type": "thinking", "thinking": "Let me look." }));
        assert_eq!(answer.blocks[1], json!({ "type": "tool_use", "id": "c1", "name": "read_day", "input": { "date": "2026-11-04" }, "signature": "sig" }));

        // The next request: the calls as they came, then their results.
        let results = json!({ "role": "user", "content": [
            { "type": "tool_result", "tool_use_id": "c1", "content": "A quiet day.", "is_error": false },
            { "type": "tool_result", "tool_use_id": answer.blocks[2]["id"], "content": [{ "type": "text", "text": "No such words" }], "is_error": true },
            { "type": "text", "text": "(last round)" },
        ] });
        let sent = contents(&[json!({ "role": "user", "content": "What did I do?" }), echo(&answer.blocks), results]);
        assert_eq!(
            sent[1],
            json!({ "role": "model", "parts": [
                { "functionCall": { "name": "read_day", "args": { "date": "2026-11-04" }, "id": "c1" }, "thoughtSignature": "sig" },
                { "functionCall": { "name": "search", "args": { "words": "tea" } } },
            ] })
        );
        assert_eq!(
            sent[2],
            json!({ "role": "user", "parts": [
                { "functionResponse": { "name": "read_day", "response": { "output": "A quiet day." }, "id": "c1" } },
                { "functionResponse": { "name": "search", "response": { "error": "No such words" } } },
                { "text": "(last round)" },
            ] })
        );
    }

    #[test]
    fn text_grows_and_an_image_is_sent_inline() {
        let mut taken = Taken::new("gemini-helium");
        taken.take(&json!({ "candidates": [{ "content": { "parts": [{ "text": "Hel" }] } }] })).unwrap();
        // The last part may be empty and carry the signature.
        let grew = taken.take(&json!({ "candidates": [{ "content": { "parts": [{ "text": "lo. " }, { "text": "", "thoughtSignature": "s" }] }, "finishReason": "STOP" }] })).unwrap();
        assert_eq!(grew, Grew::Text);
        let answer = taken.answer(Timing::default()).unwrap();
        assert_eq!((answer.text.as_str(), answer.stop.as_deref()), ("Hello.", Some("end_turn")));
        assert_eq!(answer.blocks, [json!({ "type": "text", "text": "Hello. ", "signature": "s" })]);

        let image = json!({ "role": "user", "content": [{ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "AAAA" } }, { "type": "text", "text": "What is this?" }] });
        assert_eq!(contents(&[image])[0]["parts"], json!([{ "inlineData": { "mimeType": "image/png", "data": "AAAA" } }, { "text": "What is this?" }]));
    }

    #[test]
    fn an_answer_cut_off_blocked_or_refused_says_so() {
        let cut = Taken::new("m").answer(Timing::default()).unwrap_err();
        assert_eq!(cut.0, "Google's answer was cut off");
        let mut blocked = Taken::new("m");
        assert_eq!(blocked.take(&json!({ "promptFeedback": { "blockReason": "SAFETY" } })).unwrap_err().0, "The model declined to answer");
        let mut unsafe_answer = Taken::new("m");
        unsafe_answer.take(&json!({ "candidates": [{ "finishReason": "SAFETY" }] })).unwrap();
        assert_eq!(unsafe_answer.answer(Timing::default()).unwrap_err().0, "The model declined to answer");
        let mut long = Taken::new("m");
        long.take(&json!({ "candidates": [{ "content": { "parts": [{ "text": "So" }] }, "finishReason": "MAX_TOKENS" }] })).unwrap();
        assert_eq!(long.answer(Timing::default()).unwrap().stop.as_deref(), Some("max_tokens"));

        let body = br#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}}"#;
        assert_eq!(refused(400, body).0, "Google refused the key: API key not valid. Please pass a valid API key.");
        assert_eq!(refused(503, b"").0, "Google had a problem: HTTP 503");
    }
}

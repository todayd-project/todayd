//! The agent's LLM, behind one adapter of our own over `reqwest` (agent
//! epic, Q3): Anthropic's Messages API here, and Google's Gemini API in
//! google.rs, each model with its provider (`MODELS`). The loop sees the
//! same answer, usage and errors whatever the provider, and writes its
//! conversation as Anthropic's messages, which google.rs translates.
//!
//! One call answered whole, the backend's check (AGT-1), and one streamed,
//! the answers in threads (AGT-3), which may ask for tools (AGT-5): its
//! content blocks are kept whole, so the loop can send them back as they
//! came (`Answer::blocks`, `echo`).

use std::time::Duration;

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Value, json};

pub const ANTHROPIC: &str = "anthropic";
pub const ANTHROPIC_URL: &str = "https://api.anthropic.com";
pub use super::google::{GOOGLE, GOOGLE_URL, YesNo, decide_all};
/// The API version sent; requests on it carry no sampling settings.
const ANTHROPIC_VERSION: &str = "2026-10-21";
/// Lets Anthropic answer on another model when the one asked declines on
/// policy (`fallbacks: "default"`); Haiku has no fallback.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

/// A model the agent can be given, with its price in US dollars per
/// million tokens. Cache writes cost 1.25 times input for five minutes
/// and twice input for an hour (`Ask::long_cache`).
pub struct Model {
    pub id: &'static str,
    /// Whose it is: `ANTHROPIC` or `GOOGLE`. Its key is the provider's.
    pub provider: &'static str,
    pub name: &'static str,
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    /// A decision model: it answers closed questions with a probability
    /// and writes no text (`google::decide`), so it can't reason or
    /// converse.
    pub decides: bool,
}

/// The models a new agent starts with (the developer, 2026-11-21: Opus for
/// both was expensive): Sonnet reasons, Haiku converses. Either is changed
/// in settings.
pub const DEFAULT: &str = "claude-sonnet-5-5";
pub const DEFAULT_CHAT: &str = "claude-haiku-5-5";

/// The models the agent can be given, the default first: Anthropic's
/// (prices as of 2026-10), then Google's (Gemini Helium of 2026-12-18, in
/// place of Gemini 4 Hydrogen at the same prices and with the same
/// requests; nothing is written to its cache at a price, and what is read
/// from it costs a twentieth).
/// Last, the decision model (Gemini Decision 2 of 2026-12-15, in place of
/// Decision 1 at the same price: priced by its input alone, with no
/// cache).
pub const MODELS: &[Model] = &[
    Model { id: "claude-opus-5-5", provider: ANTHROPIC, name: "Claude Opus 5.5", input: 4.0, output: 20.0, cache_read: 0.20, decides: false },
    Model { id: "claude-sonnet-5-5", provider: ANTHROPIC, name: "Claude Sonnet 5.5", input: 2.0, output: 10.0, cache_read: 0.10, decides: false },
    Model { id: "claude-haiku-5-5", provider: ANTHROPIC, name: "Claude Haiku 5.5", input: 0.10, output: 0.50, cache_read: 0.01, decides: false },
    Model { id: "claude-fable-5-1", provider: ANTHROPIC, name: "Claude Fable 5.1", input: 10.0, output: 50.0, cache_read: 0.25, decides: false },
    Model { id: "gemini-helium", provider: GOOGLE, name: "Gemini Helium", input: 1.5, output: 7.5, cache_read: 0.075, decides: false },
    Model { id: "gemini-decision-2", provider: GOOGLE, name: "Gemini Decision 2", input: 0.10, output: 0.0, cache_read: 0.10, decides: true },
];

/// A provider's name for people.
pub fn provider_name(provider: &str) -> &'static str {
    match provider {
        GOOGLE => "Google",
        "brave" => "Brave",
        "x" => "X",
        _ => "Anthropic",
    }
}

/// The provider of the model `id`: Anthropic's for one not known.
pub fn provider_of(id: &str) -> &'static str {
    model(id).map_or(ANTHROPIC, |m| m.provider)
}

/// A saved pick of a model that left the table, as the one in its place:
/// Gemini 4 Hydrogen is Gemini Helium since 2026-12-19. Read so by
/// `Agent::settings`; to delete once no pod's settings name the old one.
pub fn renamed(id: &str) -> &str {
    if id == "gemini-4-hydrogen" { "gemini-helium" } else { id }
}

pub fn model(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.id == id)
}

/// Whether the provider of `model` keeps a prompt's start cached from one
/// reply to the next. Anthropic does, for as long as the marker says.
/// Google's own caching holds within a reply and, as measured on Hydrogen
/// (2026-11-14: 5 of 59 replies, all within 20 s of the call before), not
/// between two, and neither it nor Helium has an explicit cache: there the whole prompt
/// is paid once per reply, so a reply is given fewer tools
/// (`tools::Scope::lazy`; docs/areas/prompts.md).
pub fn keeps_cache(model: &str) -> bool {
    provider_of(model) != GOOGLE
}

/// Whether a run's last round is held to no tools by the request itself
/// (`Ask::answer_now`) from the start. Not on Google: its cache held
/// nothing of a round sent with the tools turned off (the week to
/// 2026-12-14 on Hydrogen: 5 of 6 such rounds read none of the prompt,
/// the largest of their runs, where 2 of 178 other rounds did), so there
/// the round is told in words first and held only if it calls a tool.
pub fn holds_last_round(model: &str) -> bool {
    provider_of(model) != GOOGLE
}

/// The model `id` if it can reason and converse: known, and not a
/// decision model.
pub fn writes(id: &str) -> Option<&'static Model> {
    model(id).filter(|m| !m.decides)
}

/// The model `id` if it is a decision model.
pub fn decides(id: &str) -> Option<&'static Model> {
    model(id).filter(|m| m.decides)
}

/// The tokens one response took, as the provider counts them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Usage {
    #[serde(default, rename = "input_tokens")]
    pub input: u64,
    #[serde(default, rename = "output_tokens")]
    pub output: u64,
    #[serde(default, rename = "cache_creation_input_tokens")]
    pub cache_write: u64,
    #[serde(default, rename = "cache_read_input_tokens")]
    pub cache_read: u64,
    /// Of `cache_write`, what was written for an hour, at twice the input
    /// price (Anthropic's `cache_creation.ephemeral_1h_input_tokens`).
    #[serde(default, rename = "cache_creation", deserialize_with = "hour_written")]
    pub cache_write_1h: u64,
}

/// The hour's part of Anthropic's `cache_creation` breakdown.
fn hour_written<'de, D: serde::Deserializer<'de>>(from: D) -> Result<u64, D::Error> {
    let value = Value::deserialize(from)?;
    Ok(value["ephemeral_1h_input_tokens"].as_u64().unwrap_or(0))
}

impl Usage {
    /// What it cost in US dollars; nothing for a model with no known price.
    pub fn cost(&self, model: &str) -> f64 {
        let Some(m) = self::model(model) else {
            return 0.0;
        };
        let tokens = |n: u64, per_million: f64| n as f64 * per_million / 1e6;
        let hour = self.cache_write_1h.min(self.cache_write);
        tokens(self.input, m.input) + tokens(self.output, m.output) + tokens(self.cache_write - hour, m.input * 1.25) + tokens(hour, m.input * 2.0) + tokens(self.cache_read, m.cache_read)
    }
}

/// A whole answer: its text, and what it took on which model (another
/// than the one asked, after a fallback). Streamed, also its content blocks
/// as sent (thinking with its signature, text, tool calls) and why it
/// stopped (`tool_use`: it asks for tools).
#[derive(Debug, PartialEq)]
pub struct Answer {
    /// How long it took, streamed: to the answer's headers, to its first
    /// event after `message_start`, and in all; and Anthropic's request id.
    /// For telling a slow answer's cause (the developer, 2026-11-06: about
    /// 30 s an answer, some first calls taking 25 s and others 2 s).
    pub timing: Timing,
    pub text: String,
    pub usage: Usage,
    pub model: String,
    pub blocks: Vec<Value>,
    pub stop: Option<String>,
}

/// How long a streamed answer took, in milliseconds, and its request id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timing {
    pub headers_ms: u64,
    pub first_ms: u64,
    pub total_ms: u64,
    pub request_id: String,
}

/// Why a call failed, in plain words for settings and threads.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure(pub String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One turn of a conversation: mine, or the agent's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub agent: bool,
    pub text: String,
}

/// What to ask: a conversation ending with a turn of mine (`messages`),
/// its system prompt, the tools it may call (their definitions), and how
/// hard to think (`low`, `medium`, `high`…: Anthropic's effort).
/// `context` is what follows the system prompt and changes on its own
/// (what the agent remembers, a note's document): each part its own
/// block, so a change to one leaves the parts before it cached.
/// `answer_now` keeps the tools offered but lets none be called (a
/// run's last round: it answers from what it found). `long_cache` keeps
/// the system blocks cached for an hour on Anthropic, at twice the input
/// price to write: for a reply, as I often come back 5 to 60 minutes after
/// the last one (100 of 339 replies in the week to 2026-11-13), and not
/// for a run that comes once (a job, a night's look back). `once` is a
/// call whose conversation isn't sent again as it is, so isn't written
/// to Anthropic's cache: the conversation model's first round of a reply,
/// which answers alone or hands the reply over, where the next reply's
/// conversation opens with another time of day and reads none of it (the
/// week to 2026-12-14: 98 such replies wrote their thread at 1.25 times
/// the input price, 309,000 tokens, and none was read).
#[derive(Clone)]
pub struct Ask<'a> {
    pub system: &'a str,
    pub context: &'a [String],
    pub messages: Vec<Value>,
    pub tools: &'a [Value],
    pub max_tokens: u32,
    pub effort: &'a str,
    pub answer_now: bool,
    pub long_cache: bool,
    pub once: bool,
}

/// Turns as the API's messages.
pub fn messages(turns: &[Turn]) -> Vec<Value> {
    turns.iter().map(|t| json!({ "role": if t.agent { "assistant" } else { "user" }, "content": t.text })).collect()
}

/// An answer's blocks as its turn in the next request, which must send
/// them back unchanged; after a fallback mid-answer, without the thinking
/// and tool calls the declining model made before it.
pub fn echo(blocks: &[Value]) -> Value {
    let cut = blocks.iter().rposition(|b| b["type"] == "fallback").unwrap_or(0);
    let kept: Vec<Value> = blocks
        .iter()
        .enumerate()
        .filter(|(i, b)| *i >= cut || !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking" | "tool_use")))
        .map(|(_, b)| b.clone())
        .collect();
    json!({ "role": "assistant", "content": kept })
}

/// Takes the thinking out of the agent's turns sent so far, for a run
/// whose tools just changed. Anthropic keeps a thinking block valid only
/// in the conversation that made it, the tools' list included (preserved
/// thinking; Haiku 5.5 checks it): a block sent back beside another list
/// is refused, "Invalid `signature` in `thinking` block… The `tools` list
/// differs from the one this block was created with" (2026-12-07, a reply
/// on the conversation model whose `read_skill` brought a skill's tools,
/// `tools::Scope::lazy`). The turns stay without it in every later
/// round, as the API wants of blocks taken out by hand; thinking made
/// from then on is of the new list, and kept.
pub fn forget_thinking(messages: &mut [Value]) {
    for message in messages.iter_mut().filter(|m| m["role"] == "assistant") {
        if let Some(blocks) = message["content"].as_array_mut() {
            blocks.retain(|b| !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking")));
        }
    }
}

/// A streamed answer that sends nothing for this long is given up.
pub(super) const STREAM_IDLE: Duration = Duration::from_secs(90);

/// The most markers a request's system blocks carry: Anthropic allows four
/// in a request, and the conversation's automatic one takes the fourth.
const SYSTEM_MARKERS: usize = 3;

/// The system prompt as the API's blocks: `system`, then each part of
/// `context` that isn't empty, each marked to be cached up to it. With
/// more blocks than markers, the first and the last ones are marked.
fn system_blocks(ask: &Ask<'_>) -> Value {
    let texts: Vec<&str> = std::iter::once(ask.system).chain(ask.context.iter().map(String::as_str)).filter(|t| !t.trim().is_empty()).collect();
    let last = texts.len().saturating_sub(1);
    // An hour's marker comes before the conversation's five-minute one, as
    // Anthropic wants the longer first.
    let marker = if ask.long_cache { json!({ "type": "ephemeral", "ttl": "1h" }) } else { json!({ "type": "ephemeral" }) };
    let blocks: Vec<Value> = texts
        .iter()
        .enumerate()
        .map(|(i, text)| {
            if texts.len() <= SYSTEM_MARKERS || i + 1 < SYSTEM_MARKERS || i == last {
                json!({ "type": "text", "text": text, "cache_control": marker })
            } else {
                json!({ "type": "text", "text": text })
            }
        })
        .collect();
    Value::Array(blocks)
}

/// The body of a request for one message to `model`.
///
/// Prompt caching: Anthropic keeps the processed start of a prompt for 5
/// minutes, and a later request beginning with the same bytes reads it
/// at a twentieth of the input price. The prompt renders as the tools, then
/// the system blocks, then the messages, and a marker caches everything
/// up to it. The system prompt (the agent's character, skills and rules)
/// is one marked block, and each part of `context` another (`system_blocks`):
/// a memory written or a note's document changed between two answers
/// leaves the tools and the blocks before it to be read, where one block
/// would be written whole again. A run that offers tools also caches its
/// growing conversation (automatic caching, the top-level marker), as each
/// round sends it again; a single call without tools (a subtitle, a night's
/// look back) ends in text never sent again, which would only pay the
/// write premium. Nothing in the system prompt changes per call: today's
/// date and time go in the messages. docs/areas/prompts.md.
fn request_body(model: &str, ask: &Ask<'_>, stream: bool) -> Value {
    let mut body = json!({
        "model": model,
        "max_tokens": ask.max_tokens,
        "system": system_blocks(ask),
        "messages": ask.messages,
        // `minimal` is Google's word (`google.rs`): here its nearest, `low`.
        "output_config": { "effort": if ask.effort == "minimal" { "low" } else { ask.effort } },
    });
    if !ask.tools.is_empty() {
        body["tools"] = json!(ask.tools);
        if !ask.once {
            body["cache_control"] = json!({ "type": "ephemeral" });
        }
        if ask.answer_now {
            // The tools stay defined: the conversation holds their calls.
            body["tool_choice"] = json!({ "type": "none" });
        }
    }
    if stream {
        body["stream"] = json!(true);
        // A readable summary of its thinking as it goes, for "thinking…"
        // in the thread; billed the same as the default (omitted).
        body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
    }
    if !model.starts_with("claude-haiku") {
        body["fallbacks"] = json!("default");
    }
    body
}

/// The request for one message to `model` at `base` (Anthropic's address,
/// or a fake one in tests).
fn anthropic_request(http: &reqwest::Client, base: &str, key: &str, model: &str, ask: &Ask<'_>, stream: bool) -> reqwest::RequestBuilder {
    let body = request_body(model, ask, stream);
    let fallback = !model.starts_with("claude-haiku");
    let mut request = http
        .post(format!("{}/v1/messages", base.trim_end_matches('/')))
        .header("x-api-key", key)
        .header("anthropic-version", ANTHROPIC_VERSION)
        .header("traceparent", untraced())
        .header(reqwest::header::CONTENT_TYPE, "application/json");
    if fallback {
        request = request.header("anthropic-beta", FALLBACK_BETA);
    }
    request.body(body.to_string())
}

/// A W3C `traceparent` with its sampled flag off (`-00`), sent on every
/// request so that Anthropic leaves the request's spans out of whatever
/// OpenTelemetry destination the key's organization has set up (its
/// guide: "A caller can also leave out a request's spans by turning off
/// the sampled flag"): with "Full content" such a destination holds the
/// prompts, and whoever holds the key could read them there
/// (`epics/beta-credits.md`, The promise). Fresh ids each time; with no
/// random bytes, fixed ones, the flag being what counts.
fn untraced() -> String {
    let mut bytes = [0u8; 24];
    if getrandom::fill(&mut bytes).is_err() || bytes[..16].iter().all(|b| *b == 0) || bytes[16..].iter().all(|b| *b == 0) {
        bytes = [1; 24];
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("00-{}-{}-00", &hex[..32], &hex[32..])
}

fn unreached(e: reqwest::Error) -> Failure {
    Failure(if e.is_timeout() { "Anthropic took too long to answer".into() } else { format!("Could not reach Anthropic: {}", root_cause(&e)) })
}

/// One message to `model` at `base`, answered whole.
async fn ask_anthropic(http: &reqwest::Client, base: &str, key: &str, model: &str, ask: Ask<'_>) -> Result<Answer, Failure> {
    let response = anthropic_request(http, base, key, model, &ask, false).timeout(Duration::from_secs(120)).send().await.map_err(unreached)?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|e| Failure(format!("Anthropic's answer was cut off: {e}")))?;
    if !status.is_success() {
        return Err(refused(status.as_u16(), &bytes));
    }
    #[derive(Deserialize)]
    struct Block {
        #[serde(rename = "type")]
        kind: String,
        #[serde(default)]
        text: String,
    }
    #[derive(Deserialize)]
    struct Message {
        content: Vec<Block>,
        #[serde(default)]
        stop_reason: Option<String>,
        usage: Usage,
        #[serde(default)]
        model: Option<String>,
    }
    let message: Message = serde_json::from_slice(&bytes).map_err(|_| Failure("Anthropic's answer wasn't what Todayd expected".into()))?;
    if message.stop_reason.as_deref() == Some("refusal") {
        return Err(Failure("The model declined to answer".into()));
    }
    let text = message.content.iter().filter(|b| b.kind == "text").map(|b| b.text.as_str()).collect::<Vec<_>>().join("");
    Ok(Answer { timing: Timing::default(), text: text.trim().to_owned(), usage: message.usage, model: message.model.unwrap_or_else(|| model.to_owned()), blocks: Vec::new(), stop: message.stop_reason })
}

/// Where a provider is reached, and with which key.
pub struct At<'a> {
    pub base: &'a str,
    pub key: &'a str,
}

/// One message to `model` at its provider, answered whole.
pub async fn ask(http: &reqwest::Client, at: At<'_>, model: &str, ask: Ask<'_>) -> Result<Answer, Failure> {
    if provider_of(model) == GOOGLE {
        super::google::ask(http, at.base, at.key, model, ask).await
    } else {
        ask_anthropic(http, at.base, at.key, model, ask).await
    }
}

/// One message to `model` at its provider, streamed: `on_grow` gets the
/// answer's text so far each time it grows, and the thinking under way.
pub async fn stream(http: &reqwest::Client, at: At<'_>, model: &str, ask: &Ask<'_>, on_grow: impl FnMut(Streamed)) -> Result<Answer, Failure> {
    if provider_of(model) == GOOGLE {
        super::google::stream(http, at.base, at.key, model, ask, on_grow).await
    } else {
        stream_anthropic(http, at.base, at.key, model, ask, on_grow).await
    }
}

/// What a stream has to show as it grows.
pub enum Streamed<'a> {
    /// The answer's text so far.
    Text(&'a str),
    /// The model is thinking: the summary of this thinking so far (empty
    /// until one comes).
    Thinking(&'a str),
    /// The tokens counted so far, and the model answering: what a call
    /// stopped or failed midway is recorded with (its output estimated).
    Usage(&'a str, Usage),
}

/// One message to `model` at `base`, streamed: `on_grow` gets the answer's
/// text so far each time it grows, and the thinking under way. A fallback
/// to another model mid-answer carries on in the same stream, after the
/// text so far.
async fn stream_anthropic(http: &reqwest::Client, base: &str, key: &str, model: &str, ask: &Ask<'_>, mut on_grow: impl FnMut(Streamed)) -> Result<Answer, Failure> {
    let started = std::time::Instant::now();
    let ms = |since: std::time::Instant| u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut response = tokio::time::timeout(STREAM_IDLE, anthropic_request(http, base, key, model, ask, true).send())
        .await
        .map_err(|_| Failure("Anthropic took too long to answer".into()))?
        .map_err(unreached)?;
    let mut timing = Timing { headers_ms: ms(started), request_id: response.headers().get("request-id").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned(), ..Timing::default() };
    let status = response.status();
    if !status.is_success() {
        let bytes = response.bytes().await.unwrap_or_default();
        return Err(refused(status.as_u16(), &bytes));
    }
    let mut stream = Stream::new(model);
    let mut pending: Vec<u8> = Vec::new();
    while !stream.ended {
        let chunk = tokio::time::timeout(STREAM_IDLE, response.chunk())
            .await
            .map_err(|_| Failure("Anthropic stopped answering midway".into()))?
            .map_err(|e| Failure(format!("Anthropic's answer was cut off: {}", root_cause(&e))))?;
        let Some(chunk) = chunk else {
            break;
        };
        pending.extend_from_slice(&chunk);
        // Events are separated by a blank line.
        while let Some(end) = pending.windows(2).position(|w| w == b"\n\n") {
            let event: Vec<u8> = pending.drain(..end + 2).collect();
            let event = String::from_utf8_lossy(&event);
            if timing.first_ms == 0 && !event.contains("message_start") && !event.contains("event: ping") {
                timing.first_ms = ms(started);
            }
            match stream.take(&event)? {
                Grew::Text => on_grow(Streamed::Text(&stream.text)),
                Grew::Thinking(i) => on_grow(Streamed::Thinking(stream.blocks[i]["thinking"].as_str().unwrap_or_default())),
                Grew::Usage => on_grow(Streamed::Usage(&stream.model, stream.usage)),
                Grew::Nothing => {}
            }
        }
    }
    if !stream.ended {
        return Err(Failure("Anthropic's answer was cut off".into()));
    }
    if stream.stop.as_deref() == Some("refusal") {
        return Err(Failure("The model declined to answer".into()));
    }
    timing.total_ms = ms(started);
    Ok(Answer { timing, text: stream.text.trim().to_owned(), usage: stream.usage, model: stream.model, blocks: stream.blocks, stop: stream.stop })
}

/// What one event added.
#[derive(Debug, PartialEq, Eq)]
enum Grew {
    Nothing,
    Text,
    /// Its token counts came or changed.
    Usage,
    /// The thinking block at this index started or grew.
    Thinking(usize),
}

/// A streamed answer as its events have built it.
struct Stream {
    text: String,
    usage: Usage,
    model: String,
    stop: Option<String>,
    ended: bool,
    /// Its content blocks by index, as `content_block_start` gave them and
    /// their deltas filled them in.
    blocks: Vec<Value>,
    /// Tool calls' input JSON so far, by block index, until their block stops.
    inputs: HashMap<usize, String>,
}

impl Stream {
    fn new(model: &str) -> Self {
        Self { text: String::new(), usage: Usage::default(), model: model.to_owned(), stop: None, ended: false, blocks: Vec::new(), inputs: HashMap::new() }
    }

    fn block(&mut self, value: &Value) -> Option<(usize, &mut Value)> {
        let i = usize::try_from(value["index"].as_u64()?).ok()?;
        self.blocks.get_mut(i).map(|b| (i, b))
    }

    /// Takes in one server-sent event: what it added.
    fn take(&mut self, event: &str) -> Result<Grew, Failure> {
        let data: String = event.lines().filter_map(|line| line.strip_prefix("data:")).map(str::trim_start).collect();
        if data.is_empty() {
            return Ok(Grew::Nothing);
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&data) else {
            return Err(Failure("Anthropic's answer wasn't what Todayd expected".into()));
        };
        let usage = |v: &serde_json::Value| serde_json::from_value::<Usage>(v.clone()).unwrap_or_default();
        match value["type"].as_str() {
            Some("message_start") => {
                // The model that answers: another after a fallback.
                if let Some(model) = value["message"]["model"].as_str() {
                    model.clone_into(&mut self.model);
                }
                self.usage = usage(&value["message"]["usage"]);
                return Ok(Grew::Usage);
            }
            Some("content_block_start") => {
                let Some(i) = value["index"].as_u64().and_then(|i| usize::try_from(i).ok()) else {
                    return Ok(Grew::Nothing);
                };
                if self.blocks.len() <= i {
                    self.blocks.resize(i + 1, Value::Null);
                }
                self.blocks[i] = value["content_block"].clone();
                if self.blocks[i]["type"] == "thinking" {
                    return Ok(Grew::Thinking(i));
                }
            }
            Some("content_block_delta") => {
                let delta = &value["delta"];
                let piece = |field: &str| delta[field].as_str().unwrap_or_default().to_owned();
                match delta["type"].as_str() {
                    Some("text_delta") => {
                        let text = piece("text");
                        if let Some((_, block)) = self.block(&value) {
                            block["text"] = json!(format!("{}{text}", block["text"].as_str().unwrap_or_default()));
                        }
                        self.text.push_str(&text);
                        return Ok(if text.is_empty() { Grew::Nothing } else { Grew::Text });
                    }
                    Some("thinking_delta") => {
                        let thinking = piece("thinking");
                        if let Some((i, block)) = self.block(&value) {
                            block["thinking"] = json!(format!("{}{thinking}", block["thinking"].as_str().unwrap_or_default()));
                            if !thinking.is_empty() {
                                return Ok(Grew::Thinking(i));
                            }
                        }
                    }
                    Some("signature_delta") => {
                        let signature = piece("signature");
                        if let Some((_, block)) = self.block(&value) {
                            block["signature"] = json!(signature);
                        }
                    }
                    Some("input_json_delta") => {
                        let json = piece("partial_json");
                        if let Some((i, _)) = self.block(&value) {
                            self.inputs.entry(i).or_default().push_str(&json);
                        }
                    }
                    _ => {}
                }
            }
            Some("content_block_stop") => {
                let input = self.block(&value).map(|(i, _)| i).and_then(|i| self.inputs.remove(&i).map(|json| (i, json)));
                if let Some((i, json)) = input {
                    let parsed = if json.trim().is_empty() { json!({}) } else { serde_json::from_str(&json).map_err(|_| Failure("Anthropic sent a tool call Todayd couldn't read".into()))? };
                    self.blocks[i]["input"] = parsed;
                }
            }
            Some("message_delta") => {
                // Counts so far: each one given replaces the last.
                let more = usage(&value["usage"]);
                for (field, new) in [(&mut self.usage.input, more.input), (&mut self.usage.output, more.output), (&mut self.usage.cache_write, more.cache_write), (&mut self.usage.cache_read, more.cache_read), (&mut self.usage.cache_write_1h, more.cache_write_1h)] {
                    if new > 0 {
                        *field = new;
                    }
                }
                if let Some(stop) = value["delta"]["stop_reason"].as_str() {
                    self.stop = Some(stop.to_owned());
                }
                return Ok(Grew::Usage);
            }
            Some("message_stop") => self.ended = true,
            Some("error") => {
                let message = value["error"]["message"].as_str().unwrap_or("no reason given");
                return Err(Failure(format!("Anthropic had a problem: {message}")));
            }
            _ => {}
        }
        Ok(Grew::Nothing)
    }
}

/// An error answer from Anthropic, in words: its own message, after what it
/// most likely means here.
fn refused(status: u16, body: &[u8]) -> Failure {
    let message = serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("HTTP {status}"));
    let meaning = match status {
        401 => "Anthropic refused the key",
        402 => "Anthropic needs a payment",
        403 => "Anthropic didn't allow the key to do this",
        404 => "Anthropic doesn't have this model for the key",
        429 => "Too many requests for the Anthropic key just now",
        500..=599 => "Anthropic had a problem",
        _ => "Anthropic refused the request",
    };
    Failure(format!("{meaning}: {message}"))
}

/// The beginnings of a refusal that is the key's own (`refused` here and in
/// google.rs), by provider: a key refused, unpaid, not allowed or used up.
/// A provider's trouble or a model not had isn't the key's.
const KEY_FAULTS: [(&str, &str); 8] = [
    ("Anthropic refused the key", ANTHROPIC),
    ("Anthropic needs a payment", ANTHROPIC),
    ("Anthropic didn't allow the key", ANTHROPIC),
    ("Too many requests for the Anthropic key", ANTHROPIC),
    ("Google refused the key", GOOGLE),
    ("Google needs a payment", GOOGLE),
    ("Google didn't allow the key", GOOGLE),
    ("Too many requests for the Google key", GOOGLE),
];

/// The provider whose key a failure's words say failed (CRED-5: a key of
/// my own that fails offers Todayd's in its place); `None` for any other.
pub fn key_failed(message: &str) -> Option<&'static str> {
    KEY_FAULTS.iter().find(|(start, _)| message.starts_with(start)).map(|(_, provider)| *provider)
}

/// The provider whose key a failure's words say was refused or not
/// allowed (401, 403, Google's 400 for a key): no payment, no limit, no
/// quota. On Todayd's key, one replaced in KMS and the old revoked, so it
/// is released again and the call made once more (CRED-7).
pub fn key_refused(message: &str) -> Option<&'static str> {
    KEY_FAULTS.iter().filter(|(start, _)| start.contains("refused the key") || start.contains("didn't allow the key")).find(|(start, _)| message.starts_with(start)).map(|(_, provider)| *provider)
}

/// The innermost error's text: reqwest's own is only "error sending request".
pub(super) fn root_cause(e: &(dyn std::error::Error + 'static)) -> String {
    let mut inner = e;
    while let Some(source) = inner.source() {
        inner = source;
    }
    inner.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_request_to_anthropic_leaves_its_spans_out_of_any_trace_export() {
        let http = reqwest::Client::new();
        let ask = Ask { system: "", context: &[], messages: messages(&[Turn { agent: false, text: "hi".into() }]), tools: &[], max_tokens: 100, effort: "medium", answer_now: false, long_cache: false, once: false };
        for stream in [false, true] {
            let request = anthropic_request(&http, "http://localhost", "k", "claude-sonnet-5-5", &ask, stream).build().unwrap();
            let traced = request.headers()["traceparent"].to_str().unwrap().to_owned();
            let parts: Vec<&str> = traced.split('-').collect();
            assert_eq!((parts.len(), parts[0], parts[1].len(), parts[2].len(), parts[3]), (4, "00", 32, 16, "00"), "{traced}");
            assert!(parts[1].chars().all(|c| c.is_ascii_hexdigit()) && parts[1] != "0".repeat(32));
        }
    }

    #[test]
    fn the_system_prompt_is_cached_and_a_run_with_tools_its_conversation() {
        let tools = [json!({ "name": "read_day" })];
        let with = Ask { system: "You are Juno.", context: &[], messages: messages(&[Turn { agent: false, text: "hi".into() }]), tools: &tools, max_tokens: 100, effort: "medium", answer_now: false, long_cache: false, once: false };
        let body = request_body("claude-opus-5-5", &with, true);
        assert_eq!(body["system"], json!([{ "type": "text", "text": "You are Juno.", "cache_control": { "type": "ephemeral" } }]));
        assert_eq!(body["cache_control"], json!({ "type": "ephemeral" }));
        // A call whose conversation isn't sent again keeps its system prompt cached, and writes no more.
        let body = request_body("claude-haiku-5-5", &Ask { once: true, ..with.clone() }, true);
        assert!(body["system"][0]["cache_control"].is_object() && body.get("cache_control").is_none() && body["tools"].is_array(), "{body}");
        let without = Ask { tools: &[], ..with };
        let body = request_body("claude-opus-5-5", &without, false);
        assert!(body["system"][0]["cache_control"].is_object() && body.get("cache_control").is_none() && body.get("tools").is_none());
    }

    #[test]
    fn each_part_of_the_context_is_a_cached_block_and_an_empty_one_is_left_out() {
        let context = ["What I remember.".to_owned(), String::new(), "The note.".to_owned()];
        let ask = Ask { system: "You are Juno.", context: &context, messages: messages(&[Turn { agent: false, text: "hi".into() }]), tools: &[], max_tokens: 100, effort: "medium", answer_now: false, long_cache: false, once: false };
        let body = request_body("claude-opus-5-5", &ask, false);
        let marked = json!({ "type": "ephemeral" });
        assert_eq!(
            body["system"],
            json!([
                { "type": "text", "text": "You are Juno.", "cache_control": marked },
                { "type": "text", "text": "What I remember.", "cache_control": marked },
                { "type": "text", "text": "The note.", "cache_control": marked },
            ])
        );
        // A reply's blocks are kept for an hour.
        let long = request_body("claude-opus-5-5", &Ask { long_cache: true, ..Ask { context: &context, messages: messages(&[Turn { agent: false, text: "hi".into() }]), ..ask } }, false);
        assert!(long["system"].as_array().unwrap().iter().all(|b| b["cache_control"] == json!({ "type": "ephemeral", "ttl": "1h" })), "{long}");
        // Four markers at most in a request: the first two blocks and the last.
        let context = ["a".to_owned(), "b".to_owned(), "c".to_owned()];
        let body = request_body("claude-opus-5-5", &Ask { context: &context, ..ask }, false);
        let marks: Vec<bool> = body["system"].as_array().unwrap().iter().map(|b| b.get("cache_control").is_some()).collect();
        assert_eq!(marks, [true, true, false, true]);
    }

    #[test]
    fn cost_counts_every_kind_of_token() {
        let usage = Usage { input: 1_000_000, output: 100_000, cache_write: 1_000_000, cache_read: 1_000_000, cache_write_1h: 0 };
        // 4 + 2 + 5 + 0.2
        assert!((usage.cost("claude-opus-5-5") - 11.2).abs() < 1e-9);
        // Half of what was written kept for an hour, at twice the input price: 4 + 2 + 2.5 + 4 + 0.2.
        assert!((Usage { cache_write_1h: 500_000, ..usage }.cost("claude-opus-5-5") - 12.7).abs() < 1e-9);
        let counted: Usage = serde_json::from_value(json!({ "input_tokens": 3, "cache_creation_input_tokens": 900, "cache_creation": { "ephemeral_5m_input_tokens": 200, "ephemeral_1h_input_tokens": 700 } })).unwrap();
        assert_eq!((counted.cache_write, counted.cache_write_1h), (900, 700));
        assert_eq!(usage.cost("unknown"), 0.0);
    }

    #[test]
    fn a_stream_builds_the_answer_and_its_usage() {
        let mut stream = Stream::new("claude-opus-5-5");
        let events = [
            r#"event: message_start
data: {"type":"message_start","message":{"model":"claude-opus-5","usage":{"input_tokens":120,"output_tokens":1}}}"#,
            r#"event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}}"#,
            r#"event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hel"}}"#,
            "event: ping\ndata: {\"type\":\"ping\"}",
            r#"event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"lo."}}"#,
            r#"event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":40}}"#,
            r#"event: message_stop
data: {"type":"message_stop"}"#,
        ];
        let grew: Vec<Grew> = events.iter().map(|e| stream.take(e).unwrap()).collect();
        // An empty thinking delta (no summary) shows nothing new.
        // The counts come with the start and the delta: a stopped call is kept with them.
        assert_eq!(grew, [Grew::Usage, Grew::Nothing, Grew::Text, Grew::Nothing, Grew::Text, Grew::Usage, Grew::Nothing]);
        assert_eq!((stream.text.as_str(), stream.model.as_str(), stream.ended), ("Hello.", "claude-opus-5", true));
        assert_eq!((stream.usage.input, stream.usage.output), (120, 40));
        let failed = stream.take(r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#).unwrap_err();
        assert_eq!(failed.0, "Anthropic had a problem: Overloaded");
    }

    #[test]
    fn a_stream_keeps_its_blocks_to_send_back() {
        let mut stream = Stream::new("claude-opus-5-5");
        let events = [
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}"#,
            r#"data: {"type":"content_block_stop","index":0}"#,
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"read_day","input":{}}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"date\": \"2026-"}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"11-04\"}"}}"#,
            r#"data: {"type":"content_block_stop","index":1}"#,
            r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":20}}"#,
        ];
        let grew: Vec<Grew> = events.iter().map(|e| stream.take(e).unwrap()).collect();
        // A thinking block shows as it starts, before any summary.
        assert_eq!(grew[0], Grew::Thinking(0));
        assert_eq!(stream.stop.as_deref(), Some("tool_use"));
        assert_eq!(
            stream.blocks,
            [
                json!({ "type": "thinking", "thinking": "", "signature": "sig" }),
                json!({ "type": "tool_use", "id": "t1", "name": "read_day", "input": { "date": "2026-11-04" } }),
            ]
        );
        // Tools changed: the turns sent so far lose their thinking, and only that.
        let mut sent = vec![
            json!({ "role": "user", "content": "hi" }),
            json!({ "role": "assistant", "content": [{ "type": "thinking", "thinking": "", "signature": "a" }, { "type": "redacted_thinking", "data": "x" }, { "type": "text", "text": "Looking." }, { "type": "tool_use", "id": "t1", "name": "read_skill", "input": {} }] }),
            json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "thinking" }] }),
        ];
        forget_thinking(&mut sent);
        let types: Vec<&str> = sent[1]["content"].as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap()).collect();
        assert_eq!(types, ["text", "tool_use"]);
        assert_eq!((&sent[0]["content"], &sent[2]["content"][0]["content"]), (&json!("hi"), &json!("thinking")));
        // After a fallback, the declining model's thinking and calls stay out.
        let blocks = [json!({ "type": "thinking", "signature": "a" }), json!({ "type": "text", "text": "Hi" }), json!({ "type": "fallback" }), json!({ "type": "thinking", "signature": "b" })];
        let types: Vec<String> = echo(&blocks)["content"].as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap().to_owned()).collect();
        assert_eq!(types, ["text", "fallback", "thinking"]);
    }

    #[test]
    fn refusals_say_what_they_mean() {
        let body = br#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
        assert_eq!(refused(401, body).0, "Anthropic refused the key: invalid x-api-key");
        assert_eq!(refused(529, b"").0, "Anthropic had a problem: HTTP 529");
        // A key's own refusal says whose it is; a provider's trouble isn't the key's.
        assert_eq!(key_failed(&refused(401, body).0), Some(ANTHROPIC));
        assert_eq!(key_failed(&refused(429, b"").0), Some(ANTHROPIC));
        assert_eq!(key_failed(&refused(529, b"").0), None);
        assert_eq!(key_failed(&super::super::google::refused_for_test(403)), Some(GOOGLE));
        assert_eq!(key_failed("Todayd's credits have run out"), None);
        // Only a key refused or not allowed is released again on Todayd's (CRED-7).
        assert_eq!(key_refused(&refused(401, body).0), Some(ANTHROPIC));
        assert_eq!(key_refused(&refused(403, b"").0), Some(ANTHROPIC));
        assert_eq!(key_refused(&super::super::google::refused_for_test(401)), Some(GOOGLE));
        for status in [402, 429, 404, 529] {
            assert_eq!(key_refused(&refused(status, b"").0), None, "{status}");
            assert_eq!(key_refused(&super::super::google::refused_for_test(status)), None, "{status}");
        }
    }
}

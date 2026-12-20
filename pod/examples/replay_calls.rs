//! Calls kept in a journal's prompts log asked again, of another model or
//! at another effort, to see what a cheaper way of asking would have
//! answered before the pod is changed to it (docs/areas/prompts.md, "The
//! week to 2026-12-05"). Nothing is written to a journal or to its usage:
//! the answers go to a file of JSON lines, one a call.
//!
//!     cargo run --release -p todayd-pod --example replay_calls -- \
//!         model  <prompts folder> <keys.json> <out.jsonl> <what> <since> <model> [effort]
//!     cargo run --release -p todayd-pod --example replay_calls -- \
//!         decide <prompts folder> <keys.json> <out.jsonl> <since>
//!     cargo run --release -p todayd-pod --example replay_calls -- \
//!         first  <prompts folder> <keys.json> <out.jsonl> <since> <model> <from model>
//!     cargo run --release -p todayd-pod --example replay_calls -- \
//!         pick   <prompts folder> <keys.json> <out.jsonl> <since> <swaps.json> [asks.json]
//!     cargo run --release -p todayd-pod --example replay_calls -- \
//!         again  <prompts folder> <keys.json> <out.jsonl> <since> <decision model>
//!
//! `model`: every call of kind `what` (a `route`, a `summary`, a
//! `note-move`…) made from day `since` on, with no tools and in one round,
//! sent as it was (its system prompt, its message) to `model`, at the
//! effort it had or the one named. `decide`: every `route` call's notes put
//! to the decision model one question a note, whether the thread belongs in
//! it: the probability of each, to try thresholds against what the
//! reasoning model chose. `first`: the first call each reply made of
//! `from model` (the reasoning model's: its whole prompt, tools and all),
//! sent to `model`, for the tools it would have called first. `pick`: every
//! pick of skills asked again of the decision model, with the descriptions
//! in `swaps.json` (a skill's title to what yes means for it) in place of
//! those logged, and after them the asks of `asks.json` (texts made up to
//! try a skill that the log never needed), with the last logged questions.
//! `again`: every decision logged (`decide`, `light` and `pick`) asked once
//! more of another decision model, as it was: what the logged model gave
//! each question (`was`) beside what this one gives (`now`), to set the
//! cutoffs again for a new model, whose probabilities aren't the old one's.
//!
//! The prompts folder is a journal's `.todayd/prompts`; the keys file has
//! `anthropic.key` and `google.key`. The calls send the journal's text to
//! the model's provider, as the pod's own did.

use std::{collections::HashMap, fs, io::Write, path::PathBuf};

use serde_json::{Value, json};
use todayd_pod::agent::model::{self, Ask, At, YesNo};

/// The decision model, and how many questions a call of it takes here.
const DECISION: &str = "gemini-decision-2";
const QUESTIONS: usize = 20;
/// Whether a thread belongs in a note, as the decision model is asked it:
/// the note is in `yes`.
const BELONGS: &str = "A person keeps notes in their journal, each collecting the logs about one subject. Below is one thread from their day. Does this thread belong in the note described: does it add something on that note's subject (a fact, news, a plan, a question, a link, a thought), not just a word in passing?";
const ELSEWHERE: &str = "The thread is about something else, or mentions the note's subject only in passing.";

/// Every blob of the log by its hash, and the first-round calls of `what`
/// from `since` on, oldest first.
fn read(folder: &PathBuf, what: &str, since: &str) -> (HashMap<String, Value>, Vec<Value>) {
    let mut days: Vec<PathBuf> = fs::read_dir(folder).expect("the prompts folder").flatten().map(|e| e.path()).collect();
    days.sort();
    let (mut blobs, mut asks) = (HashMap::new(), Vec::new());
    for day in days {
        let mut parts: Vec<PathBuf> = fs::read_dir(&day).into_iter().flatten().flatten().map(|e| e.path()).collect();
        parts.sort();
        for part in parts {
            for line in fs::read_to_string(&part).unwrap_or_default().lines() {
                let Ok(mut value) = serde_json::from_str::<Value>(line) else { continue };
                if let Some(hash) = value["blob"].as_str() {
                    blobs.insert(hash.to_owned(), value["value"].take());
                } else if value["ask"]["what"] == what && value["ask"]["round"] == 1 && value["ask"]["tools_n"].as_u64().unwrap_or(0) == 0 && value["ask"]["time"].as_str().is_some_and(|t| t >= since) {
                    asks.push(value["ask"].take());
                }
            }
        }
    }
    (blobs, asks)
}

/// Every blob, and the picks of skills from `since` on: with `all`, every
/// decision.
fn picks(folder: &PathBuf, since: &str, all: bool) -> (HashMap<String, Value>, Vec<Value>) {
    let mut days: Vec<PathBuf> = fs::read_dir(folder).expect("the prompts folder").flatten().map(|e| e.path()).collect();
    days.sort();
    let (mut blobs, mut picks) = (HashMap::new(), Vec::new());
    for day in days {
        let mut parts: Vec<PathBuf> = fs::read_dir(&day).into_iter().flatten().flatten().map(|e| e.path()).collect();
        parts.sort();
        for part in parts {
            for line in fs::read_to_string(&part).unwrap_or_default().lines() {
                let Ok(mut value) = serde_json::from_str::<Value>(line) else { continue };
                if let Some(hash) = value["blob"].as_str() {
                    blobs.insert(hash.to_owned(), value["value"].take());
                } else if (all || value["decide"]["what"] == "pick") && value["decide"]["time"].as_str().is_some_and(|t| t >= since) {
                    picks.push(value["decide"].take());
                }
            }
        }
    }
    (blobs, picks)
}

/// Every blob, and the first call each reply from `since` on made of
/// model `of`.
fn firsts(folder: &PathBuf, since: &str, of: &str) -> (HashMap<String, Value>, Vec<Value>) {
    let mut days: Vec<PathBuf> = fs::read_dir(folder).expect("the prompts folder").flatten().map(|e| e.path()).collect();
    days.sort();
    let (mut blobs, mut asks, mut seen) = (HashMap::new(), Vec::new(), std::collections::HashSet::new());
    for day in days {
        let mut parts: Vec<PathBuf> = fs::read_dir(&day).into_iter().flatten().flatten().map(|e| e.path()).collect();
        parts.sort();
        for part in parts {
            for line in fs::read_to_string(&part).unwrap_or_default().lines() {
                let Ok(mut value) = serde_json::from_str::<Value>(line) else { continue };
                if let Some(hash) = value["blob"].as_str() {
                    blobs.insert(hash.to_owned(), value["value"].take());
                } else if value["ask"]["what"] == "reply" && value["ask"]["model"] == of && value["ask"]["time"].as_str().is_some_and(|t| t >= since) && seen.insert(value["ask"]["run"].as_str().unwrap_or_default().to_owned()) {
                    asks.push(value["ask"].take());
                }
            }
        }
    }
    (blobs, asks)
}

/// A blob that is text: the system prompt, or a message's content.
fn text(blobs: &HashMap<String, Value>, hash: &Value) -> String {
    let value = hash.as_str().and_then(|h| blobs.get(h)).cloned().unwrap_or_default();
    match value {
        Value::String(s) => s,
        other => other["content"].as_str().map(str::to_owned).unwrap_or_default(),
    }
}

/// A routing request's thread, and its notes as (name, what the model was
/// told of it), without those the thread is in already.
fn notes_of(request: &str) -> (String, Vec<(String, String)>) {
    let at = request.find("\n\n<note name=\"").unwrap_or(request.len());
    let mut notes = Vec::new();
    for note in request[at..].split("<note name=\"").skip(1) {
        let Some((name, rest)) = note.split_once('"') else { continue };
        let Some((attrs, body)) = rest.split_once('>') else { continue };
        if attrs.contains("holds_it") {
            continue;
        }
        let body = body.rsplit_once("</note>").map_or(body, |(b, _)| b);
        let said = body.replace("<summary>", "").replace("</summary>", ". ").replace("<contents>", "It covers so far: ").replace("</contents>", "").replace('\n', "; ");
        notes.push((name.to_owned(), said.trim().to_owned()));
    }
    (request[..at].to_owned(), notes)
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mode, folder, keys, out) = (args[0].as_str(), PathBuf::from(&args[1]), &args[2], &args[3]);
    let keys: Value = serde_json::from_str(&fs::read_to_string(keys).expect("the keys file")).expect("keys as JSON");
    let key = |provider: &str| keys[format!("{provider}.key")].as_str().expect("the provider's key").trim().to_owned();
    let http = reqwest::Client::new();
    let mut out = fs::File::create(out).expect("the file to write");
    if mode == "pick" {
        let swaps: HashMap<String, String> = serde_json::from_str(&fs::read_to_string(&args[5]).expect("the swaps file")).expect("swaps as JSON");
        let made_up: Vec<String> = args.get(6).map(|f| serde_json::from_str(&fs::read_to_string(f).expect("the asks file")).expect("asks as JSON")).unwrap_or_default();
        let (blobs, picks) = picks(&folder, &args[4], false);
        let last = picks.last().map(|p| p["questions"].clone()).unwrap_or_default();
        let made_up = made_up.into_iter().map(|input| json!({ "time": "made up", "item": "", "input": input, "questions": last }));
        for pick in picks.iter().cloned().chain(made_up) {
            let asked: Vec<(String, String, String)> = pick["questions"]
                .as_str()
                .and_then(|h| blobs.get(h))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|q| {
                    let question = q["question"].as_str().unwrap_or_default().to_owned();
                    let title = question.split('"').nth(1).unwrap_or_default().to_owned();
                    let yes = swaps.get(&title).cloned().unwrap_or_else(|| q["yes"].as_str().unwrap_or_default().to_owned());
                    (title, question, yes)
                })
                .collect();
            let no = asked.first().map(|_| pick["questions"].as_str().and_then(|h| blobs.get(h)).map(|q| q[0]["no"].as_str().unwrap_or_default().to_owned()).unwrap_or_default()).unwrap_or_default();
            let questions: Vec<YesNo> = asked.iter().map(|(_, question, yes)| YesNo { question, yes, no: &no }).collect();
            let line = match model::decide_all(&http, model::GOOGLE_URL, &key("google"), DECISION, pick["input"].as_str().unwrap_or_default(), &questions).await {
                Ok((yes, _, _)) => json!({ "time": pick["time"], "item": pick["item"], "input": pick["input"], "rated": asked.iter().zip(yes).map(|((title, _, _), p)| json!([title, p])).collect::<Vec<_>>() }),
                Err(why) => json!({ "time": pick["time"], "item": pick["item"], "error": why.0 }),
            };
            writeln!(out, "{line}").expect("written");
        }
        return;
    }
    if mode == "again" {
        let (blobs, decisions) = picks(&folder, &args[4], true);
        for decision in &decisions {
            let asked: Vec<Value> = decision["questions"].as_str().and_then(|h| blobs.get(h)).and_then(Value::as_array).cloned().unwrap_or_default();
            let questions: Vec<YesNo> = asked.iter().map(|q| YesNo { question: q["question"].as_str().unwrap_or_default(), yes: q["yes"].as_str().unwrap_or_default(), no: q["no"].as_str().unwrap_or_default() }).collect();
            let mut line = json!({ "time": decision["time"], "what": decision["what"], "item": decision["item"], "was": decision["yes"], "titles": asked.iter().map(|q| q["question"].as_str().unwrap_or_default().split('"').nth(1).unwrap_or_default()).collect::<Vec<_>>() });
            match model::decide_all(&http, model::GOOGLE_URL, &key("google"), &args[5], decision["input"].as_str().unwrap_or_default(), &questions).await {
                Ok((yes, _, timing)) => {
                    line["now"] = json!(yes);
                    line["ms"] = json!(timing.total_ms);
                }
                Err(why) => line["error"] = why.0.into(),
            }
            writeln!(out, "{line}").expect("written");
        }
        return;
    }
    if mode == "decide" {
        let (blobs, asks) = read(&folder, "route", &args[4]);
        for asked in &asks {
            let (thread, notes) = notes_of(&text(&blobs, &asked["messages"][0]));
            let (mut rated, mut input, mut ms, mut error) = (Vec::new(), 0, 0, None);
            for some in notes.chunks(QUESTIONS) {
                let yeses: Vec<String> = some.iter().map(|(name, said)| format!("The thread belongs in the note \"{name}\". {said}")).collect();
                let questions: Vec<YesNo> = yeses.iter().map(|yes| YesNo { question: BELONGS, yes, no: ELSEWHERE }).collect();
                match model::decide_all(&http, model::GOOGLE_URL, &key("google"), DECISION, &thread, &questions).await {
                    Ok((yes, usage, timing)) => {
                        rated.extend(some.iter().zip(yes).map(|((name, _), p)| json!([name, p])));
                        input += usage.input;
                        ms += timing.total_ms;
                    }
                    Err(why) => error = Some(why.0),
                }
            }
            eprintln!("{} {}: {} notes, {input} tokens{}", asked["time"].as_str().unwrap_or_default(), asked["item"].as_str().unwrap_or_default(), notes.len(), error.as_deref().map(|e| format!(", failed: {e}")).unwrap_or_default());
            writeln!(out, "{}", json!({ "run": asked["run"], "time": asked["time"], "item": asked["item"], "rated": rated, "input": input, "ms": ms, "error": error })).expect("written");
        }
        return;
    }
    let first = mode == "first";
    let (what, since, to) = if first { ("reply", args[4].as_str(), args[5].as_str()) } else { (args[4].as_str(), args[5].as_str(), args[6].as_str()) };
    let (blobs, asks) = if first { firsts(&folder, since, &args[6]) } else { read(&folder, what, since) };
    let provider = model::provider_of(to);
    let base = if provider == model::GOOGLE { model::GOOGLE_URL } else { model::ANTHROPIC_URL };
    for asked in &asks {
        let system = text(&blobs, &asked["system"]);
        let messages: Vec<Value> = asked["messages"].as_array().into_iter().flatten().filter_map(|h| h.as_str().and_then(|h| blobs.get(h)).cloned()).collect();
        let effort = args.get(7).map(String::as_str).or(asked["effort"].as_str()).unwrap_or("low").to_owned();
        let context: Vec<String> = asked["context"].as_array().into_iter().flatten().map(|h| text(&blobs, h)).collect();
        let tools: Vec<Value> = asked["tools"].as_str().and_then(|h| blobs.get(h)).and_then(Value::as_array).cloned().unwrap_or_default();
        let ask = Ask { system: &system, context: &context, messages, tools: &tools, max_tokens: u32::try_from(asked["max_tokens"].as_u64().unwrap_or(1_200)).unwrap_or(1_200), effort: &effort, answer_now: false, long_cache: false, once: false };
        let line = match model::stream(&http, At { base, key: &key(provider) }, to, &ask, |_| {}).await {
            Ok(answer) => json!({ "run": asked["run"], "time": asked["time"], "item": asked["item"], "model": answer.model, "effort": effort, "text": answer.text, "calls": answer.blocks.iter().filter(|b| b["type"] == "tool_use").map(|b| json!([b["name"], b["input"]])).collect::<Vec<_>>(), "stop": answer.stop, "input": answer.usage.input, "output": answer.usage.output, "cache_read": answer.usage.cache_read, "cache_write": answer.usage.cache_write, "usd": answer.usage.cost(&answer.model), "ms": answer.timing.total_ms }),
            Err(why) => json!({ "run": asked["run"], "time": asked["time"], "item": asked["item"], "model": to, "effort": effort, "error": why.0 }),
        };
        eprintln!("{} {} {}: {}", asked["time"].as_str().unwrap_or_default(), asked["item"].as_str().unwrap_or_default(), to, line["error"].as_str().map_or_else(|| format!("{} out, {} ms", line["output"], line["ms"]), str::to_owned));
        writeln!(out, "{line}").expect("written");
    }
}

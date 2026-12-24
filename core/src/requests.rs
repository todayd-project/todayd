//! Requests to the agent in a day (docs/epics/done/agent.md, AGT-2): an entry
//! or reply of mine with a trigger (`Triggers`): `//`, the agent's name or
//! `Hey` by default, one to three set in the journal's settings (the
//! developer, 2026-11-10: a word is easier on a phone's keyboard). It
//! starts the post, or any later line of it, and a word may also start a
//! sentence inside a line (the developer, 2026-11-28: "I often find myself
//! asking salai in the middle of writing"). The whole post is then what I
//! ask.
//!
//! A post asks with no trigger too, by `ask` in its marker: the sparkle
//! in its header writes it (the developer, 2026-12-13: a name to type is
//! "unnecessary annoyance" for a quick question), and Send sends it as
//! any other request.
//!
//! Once the agent has answered in a thread, it is in the conversation: a
//! later reply of mine there speaks to it without `//`, and it may answer
//! or let it pass (the developer, 2026-11-05).
//!
//! Nothing about a request is kept anywhere but the day: one is unanswered
//! while no reply by the agent follows it in its thread. A thread has at
//! most one request waiting, made of everything unanswered in it, and one
//! answer (in one reply or several) answers it all. Who wrote a reply is
//! `by <id>` in its marker's rest (`<!-- reply 09:40 by a1 -->`); a reply
//! without one is mine.
//!
//! A request is sent by me, with the Send button the app shows under it
//! (the developer, 2026-11-05: "agent is answering before I finish"):
//! `sent` in the rest of the post its last line is in
//! (`<!-- reply 21:28 sent -->`). Until then Enter is only a new line, and
//! the agent waits however long I write. The app finds requests with this
//! same code (`agent_requests` in `src-tauri`), so the button shows exactly
//! when the pod would answer.

use crate::daylog::{self, DayLog};

/// A thread's unanswered request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The entry whose thread it is: its place among the day's entries.
    pub entry: usize,
    /// That entry's creation time, as its marker has it.
    pub created: String,
    /// What was said to the agent, without line breaks, in file order: the
    /// `//` lines, and every line of my replies after its own in the thread.
    pub lines: Vec<String>,
    /// The post each line is in: its entry's own text (0) or its reply
    /// `n - 1` (`n`).
    pub posts: Vec<usize>,
    /// A `//` line is among them: the agent was asked, and answers. Without
    /// one it was only spoken to in its thread, and may let it pass.
    pub asked: bool,
    /// Sent: the post its last line is in has `sent` in its marker. The
    /// agent answers only then; before, the app offers Send under that post.
    pub complete: bool,
}

/// The most of an entry outside the thread asked in that a reply is
/// given, in characters: of mine, and of the agent's own (a job's post).
pub const ENTRY_SHOWN: usize = 240;
pub const AGENT_SHOWN: usize = 120;

/// A day in outline, a part an entry, so that what a day gained since an
/// outline of it can be told (`local::Session::since`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outline {
    /// What stands before the entries (the sections), whole.
    pub before: String,
    /// Each entry's time, then its lines: its marker, the start of its
    /// text and how many replies its thread has.
    pub entries: Vec<(String, String)>,
}

impl Outline {
    pub fn text(&self) -> String {
        self.entries.iter().fold(self.before.clone(), |text, (_, lines)| text + lines)
    }
}

/// The day as a thread's reply is given it, in outline: what stands before
/// the entries (the sections) whole, then each entry's marker, the start
/// of its text and how many replies its thread has. The thread asked in
/// (entry `asked`) is only its marker: its posts are the conversation.
/// `id` is the agent the outline is for, whose own posts are cut shorter.
/// `read_day` gives the day whole. Until 2026-11-29 the pod's agent got
/// the day whole but for its own long posts, and it was a third of every
/// reply's prompt (20,000 characters of 60,000 by the evening), paid in
/// full at each reply where the provider keeps no cache between two.
pub fn outline(day: &str, asked: Option<usize>, id: &str) -> Outline {
    let log = DayLog::parse(day);
    let Some(first) = log.entries.first().and_then(|e| day.find(e.marker.as_str())) else {
        return Outline { before: day.to_owned(), entries: Vec::new() };
    };
    let entries = log.entries.iter().enumerate().map(|(n, entry)| {
        let mut out = entry.marker.clone();
        if Some(n) == asked {
            out.push_str("(the thread we're talking in: its posts follow)\n");
            return (entry.created.clone(), out);
        }
        let body = entry.body.trim();
        let most = if author(&entry.rest) == Some(id) { AGENT_SHOWN } else { ENTRY_SHOWN };
        if body.chars().count() <= most + most / 4 {
            out.push_str(body);
        } else {
            let start: String = body.chars().take(most).collect();
            out.push_str(start.trim_end());
            out.push('…');
        }
        out.push('\n');
        if let Some(last) = entry.replies.last() {
            let count = entry.replies.len();
            out.push_str(&format!("({count} {} in its thread, the last at {})\n", if count == 1 { "reply" } else { "replies" }, last.created));
        }
        (entry.created.clone(), out)
    });
    Outline { before: day[..first].to_owned(), entries: entries.collect() }
}

/// `outline` as one text.
pub fn outlined(day: &str, asked: usize, id: &str) -> String {
    outline(day, Some(asked), id).text()
}

/// Who wrote an entry or reply: the id after `by` in its marker's `rest`;
/// `None` for mine.
pub fn author(rest: &str) -> Option<&str> {
    let mut words = rest.split_whitespace();
    while let Some(word) = words.next() {
        if word == "by" {
            return words.next();
        }
    }
    None
}

/// The word in a post's marker rest that sends its request.
pub const SENT: &str = "sent";

/// The word the pod puts in place of `sent` when the agent answered a
/// request, with its reply or without one (a suggested edit or deletion,
/// which shows by itself): the request is answered there, so a reply deleted
/// later doesn't ask again.
pub const DONE: &str = "done";

/// The word in a post's marker that makes it, and what of mine waited
/// before it in its thread, a note rather than a request: the agent leaves
/// it be (the developer, 2026-11-06: replies in a thread the agent is in
/// are often notes, and Send stayed under them for good).
pub const NOTE: &str = "note";

/// The word in a post's marker that makes it a request with no trigger in
/// its text: the header's sparkle writes it (`askNow` in src/entries.ts),
/// and it waits for `SENT` as a trigger's does.
pub const ASK: &str = "ask";

/// Whether a marker's rest has `sent`.
pub fn sent(rest: &str) -> bool {
    rest.split_whitespace().any(|w| w == SENT)
}

/// The marker rest naming `id` as a reply's writer, with the name it has
/// as it writes: `by a1 "Otis"`. The name stays with the reply when the
/// agent is renamed later; the app shows it (`nameOf` in `src/entries.ts`).
/// A `"` in the name, or a `--` that could end the marker's comment, is left
/// out of it.
/// The word in the marker of the agent's post that I haven't seen yet
/// (agent jobs epic, JOB-6): written with it, and taken out by the first
/// device to show it, so it is seen across devices.
pub const NEW: &str = "new";

/// `by`, with `NEW` after it: the marker's rest of a post by the agent.
pub fn by_new(id: &str, name: &str) -> String {
    format!("{} {NEW}", by(id, name))
}

/// The words in the marker of an answer that came from a research: the
/// pages it read and the seconds it took (`sources=12 took=18s`), shown
/// under the answer (`researchOf` in src/entries.ts).
pub fn researched(sources: usize, seconds: u64) -> String {
    format!("sources={sources} took={seconds}s")
}

/// The words in the marker of an answer that read pages on the web without
/// a research: how many (`sources=3`).
pub fn read_pages(sources: usize) -> String {
    format!("sources={sources}")
}

/// The line over the list of the pages an answer read, at the end of its
/// last reply: the editor folds the list away under the answer's count
/// (src/answersources.ts).
pub const SOURCES: &str = "<!-- sources -->";

/// The longest title a source's row keeps, in characters.
const SOURCE_TITLE: usize = 120;

/// The pages an answer read, as the list under it: `SOURCES`, then a row
/// for each, `- [its title](its address)`; empty with no pages. A page
/// with no title is named by its address.
pub fn sources_list(pages: &[(String, String)]) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let mut out = String::from(SOURCES);
    for (title, url) in pages {
        // One row, and brackets that can't end the link's words early.
        let words: String = title.split_whitespace().collect::<Vec<_>>().join(" ").replace(['[', ']'], "");
        let words: String = if words.chars().count() > SOURCE_TITLE { words.chars().take(SOURCE_TITLE - 1).chain(['…']).collect() } else { words };
        let words = if words.is_empty() { url.clone() } else { words };
        let url = url.trim().replace(' ', "%20").replace('(', "%28").replace(')', "%29");
        out.push_str(&format!("\n- [{words}]({url})"));
    }
    out
}

/// `answer` without a list of sources of the model's own writing (it reads
/// earlier answers' lists in the thread and may copy their form): cut from
/// a `SOURCES` line on. The list is the pod's to write (`sources_list`).
pub fn without_sources(answer: &str) -> &str {
    let mut at = 0;
    for line in answer.split_inclusive('\n') {
        if line.trim() == SOURCES {
            return answer[..at].trim_end();
        }
        at += line.len();
    }
    answer
}

pub fn by(id: &str, name: &str) -> String {
    let mut shown = name.replace('"', "");
    while shown.contains("--") {
        shown = shown.replace("--", "-");
    }
    let shown = shown.trim();
    if shown.is_empty() { format!("by {id}") } else { format!("by {id} \"{shown}\"") }
}

/// The day's unanswered requests to the agent `agent`, asked with
/// `triggers`, one per thread at most, in file order.
///
/// A note's threads are asked the same way (docs/epics/note-threads.md):
/// what I write under a note is mine unless it asks. Until 2026-11-30 a
/// note had a chat, where every post was a request.
pub fn unanswered(log: &DayLog, agent: &str, triggers: &Triggers) -> Vec<Request> {
    let mut requests = Vec::new();
    for (i, entry) in log.entries.iter().enumerate() {
        // No agent in a past day's addendum (epic `done/past-days.md`): its trigger words ask nothing.
        if entry.is_addendum() {
            continue;
        }
        let mut lines: Vec<(String, usize)> = Vec::new();
        let mut sends: Vec<bool> = Vec::new();
        let (mut asked, mut joined) = (false, false);
        let posts = std::iter::once((entry.rest.as_str(), entry.body.as_str())).chain(entry.replies.iter().map(|r| (r.rest.as_str(), r.body.as_str())));
        for (post, (rest, body)) in posts.enumerate() {
            // A file for the agent asks by itself (docs/epics/done/uploads.md,
            // UP-2): the agent looks at it and says what it holds. Alone in
            // its post it needs no Send; with words of mine beside it, they
            // are the request, sent as any other.
            let upload = author(rest).is_none() && !crate::uploads::links(body).is_empty();
            sends.push(sent(rest) || (upload && only_uploads(body)));
            match author(rest) {
                Some(id) if id == agent => {
                    lines.clear();
                    asked = false;
                    joined = true;
                }
                Some(_) => {}
                None => {
                    let requests = request_lines(body, triggers);
                    let found = if !requests.is_empty() {
                        asked = true;
                        requests
                    } else if upload || (rest.split_whitespace().any(|w| w == ASK) && !body.trim().is_empty()) {
                        asked = true;
                        text_lines(body)
                    } else if joined {
                        text_lines(body)
                    } else {
                        Vec::new()
                    };
                    lines.extend(found.into_iter().map(|line| (line, post)));
                    // Done by the agent without a reply: answered here, and
                    // it is in the conversation.
                    if rest.split_whitespace().any(|w| w == DONE) {
                        lines.clear();
                        asked = false;
                        joined = true;
                    }
                    // A note: nothing waits for the agent up to here.
                    if rest.split_whitespace().any(|w| w == NOTE) {
                        lines.clear();
                        asked = false;
                    }
                }
            }
        }
        if !lines.is_empty() {
            requests.push(Request {
                entry: i,
                created: entry.created.clone(),
                asked,
                complete: lines.last().is_some_and(|(_, post)| sends[*post]),
                posts: lines.iter().map(|(_, post)| *post).collect(),
                lines: lines.into_iter().map(|(line, _)| line).collect(),
            });
        }
    }
    requests
}

/// What starts a post that asks the agent, each matched in any case (a
/// phone's keyboard capitalizes a first word, or doesn't).
#[derive(Debug, Clone)]
pub struct Triggers(Vec<String>);

impl Triggers {
    /// The journal's triggers (`settings::Settings::triggers`), its
    /// `NAME_TRIGGER` the agent's name `name` as it is now; none for no name.
    pub fn new(list: &[String], name: &str) -> Self {
        let name = name.trim();
        Triggers(list.iter().map(|t| if t == crate::settings::NAME_TRIGGER { name } else { t.trim() }).filter(|t| !t.is_empty()).map(str::to_owned).collect())
    }

    /// The words after the trigger `line` starts with (spaces before it
    /// don't count), with the commas, colons and such after it dropped;
    /// `None` unless one starts it and words follow. A trigger that ends in
    /// a letter must end a word: `Hey, …` and `Hey …` ask, `Heya` doesn't.
    pub fn asked<'a>(&self, line: &'a str) -> Option<&'a str> {
        self.starts(line, false)
    }

    /// Whether `line` asks: a trigger starts it (`asked`), or one that is a
    /// word starts a sentence in it, after `.`, `?`, `!` or `…` and a
    /// space ("Back from the dentist. Salai, when is the next one?"). A
    /// word elsewhere doesn't ("I told Salai about it"), nor `//` inside a
    /// line (an address, a comment after code). A word with nothing after it
    /// asks too when it ends the line after a space, or is the line ("Hello
    /// world ada", "Hello world\nada": the developer, 2026-11-28); a lone
    /// `//` doesn't, nor a post with nothing but the trigger (`request_lines`).
    pub fn asks(&self, line: &str) -> bool {
        if self.asked(line).is_some() || self.ends(line) {
            return true;
        }
        let mut ended = false;
        let mut spaced = false;
        for (at, c) in line.char_indices() {
            if c.is_whitespace() {
                spaced = ended;
                continue;
            }
            if spaced && self.starts(&line[at..], true).is_some() {
                return true;
            }
            ended = matches!(c, '.' | '?' | '!' | '…' | '。' | '？' | '！');
            spaced = false;
        }
        false
    }

    /// Whether `line` is a trigger alone, with spaces and stops around it.
    fn bare(&self, line: &str) -> bool {
        let rest = trim_marks(line.trim_start()).to_lowercase();
        self.0.iter().any(|t| rest == t.to_lowercase())
    }

    /// Whether a trigger that is a word ends `line` after a space or at its
    /// start, with spaces and stops after it: "Hello world ada", not "Nevada".
    fn ends(&self, line: &str) -> bool {
        let rest = trim_marks(line);
        self.0.iter().filter(|t| t.ends_with(char::is_alphanumeric)).any(|t| {
            let Some((at, _)) = rest.char_indices().rev().nth(t.chars().count() - 1) else { return false };
            let before = &rest[..at];
            rest[at..].to_lowercase() == t.to_lowercase() && (before.is_empty() || before.ends_with(char::is_whitespace))
        })
    }

    /// `asked`, by the triggers that are words only when `words`.
    fn starts<'a>(&self, line: &'a str, words: bool) -> Option<&'a str> {
        let line = line.trim_start();
        self.0.iter().filter(|trigger| !words || trigger.ends_with(char::is_alphanumeric)).find_map(|trigger| {
            let mut at = 0;
            let mut chars = line.chars();
            for t in trigger.chars() {
                let c = chars.next()?;
                if !c.to_lowercase().eq(t.to_lowercase()) {
                    return None;
                }
                at += c.len_utf8();
            }
            let after = &line[at..];
            if trigger.ends_with(char::is_alphanumeric) && after.starts_with(char::is_alphanumeric) {
                return None;
            }
            let words = after.trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ':').trim_end();
            (!words.is_empty()).then_some(words)
        })
    }
}

/// The lines of one entry or reply that asks, all its lines with text,
/// when one of them asks (`Triggers::asks`): its first, or a later one in
/// the middle of what I write. Not in code: a fenced block, or a later
/// line set in by four spaces or a tab. Something besides a trigger alone
/// must be in it: a lone `Hey` asks nothing.
fn request_lines(body: &str, triggers: &Triggers) -> Vec<String> {
    let Some(first) = body.lines().find(|line| !line.trim().is_empty() && !is_image_line(line)) else { return Vec::new() };
    // The fence of the code block a line is in, which only its own kind ends.
    let mut fenced: Option<&str> = None;
    let mut asks = false;
    for line in body.lines() {
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| line.trim_start().starts_with(f)) {
            match fenced {
                None => fenced = Some(fence),
                Some(open) if open == fence => fenced = None,
                Some(_) => {}
            }
            continue;
        }
        let code = fenced.is_some() || (line != first && (line.starts_with("    ") || line.starts_with('\t')));
        if !code && triggers.asks(line) {
            asks = true;
            break;
        }
    }
    if !asks || body.lines().all(|line| line.trim().is_empty() || triggers.bare(line)) {
        return Vec::new();
    }
    text_lines(body).into_iter().map(|line| if line == first { line.trim_start().to_owned() } else { line }).collect()
}

/// `text` without the spaces, commas, colons and stops at its end.
fn trim_marks(text: &str) -> &str {
    text.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ':' | '.' | '?' | '!' | '…' | '。' | '？' | '！'))
}

/// Whether every line with text in `body` is only files for the agent
/// (`[name](upload:id) <!-- size -->`), one or several.
fn only_uploads(body: &str) -> bool {
    body.lines().filter(|line| !line.trim().is_empty()).all(|line| {
        let mut rest = line.trim();
        while let Some(after) = rest.strip_prefix('[').and_then(|r| r.split_once("](upload:")).and_then(|(_, r)| r.split_once(')')).map(|(_, r)| r.trim_start()) {
            rest = match after.strip_prefix("<!--").and_then(|r| r.split_once("-->")) {
                Some((_, r)) => r.trim_start(),
                None => after,
            };
            if rest.is_empty() {
                return true;
            }
        }
        false
    })
}

/// A line that is only an image (`![name](path)`).
fn is_image_line(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("![") && line.ends_with(')') && line.contains("](")
}

/// The lines with text of one entry or reply.
fn text_lines(body: &str) -> Vec<String> {
    body.lines().filter(|line| !line.trim().is_empty()).map(|line| line.trim_end_matches('\r').to_owned()).collect()
}

/// The agent's answer as reply text: a line that would read as a marker
/// (`<!-- entry …`, a section's, a reply's) is set in by a space, so the
/// answer can't split the day.
pub fn reply_text(answer: &str) -> String {
    answer
        .lines()
        .map(|line| if line.starts_with("<!--") || daylog::is_marker(line) { format!(" {line}") } else { line.to_owned() })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A post answering one of the agent's jobs (`job` in its marker) that I
/// haven't seen yet (`NEW`): the desktop pops it up (agent jobs epic,
/// JOB-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobPost {
    /// Its thread's entry's creation time, as its marker has it.
    pub entry: String,
    /// Its own creation time.
    pub created: String,
    /// Its first line, without bold markers or a context link.
    pub text: String,
}

/// The job answers in a day's `text` not seen yet, in the day's order.
pub fn new_job_posts(text: &str) -> Vec<JobPost> {
    let has = |rest: &str, word: &str| rest.split(' ').any(|w| w == word);
    let fresh = |rest: &str| has(rest, "job") && has(rest, NEW);
    let first = |body: &str| {
        let line = body.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        let line = line.split(" ([context](").next().unwrap_or(line);
        line.replace("**", "").trim().to_owned()
    };
    let mut found = Vec::new();
    for e in crate::daylog::DayLog::parse(text).entries {
        if fresh(&e.rest) {
            found.push(JobPost { entry: e.created.clone(), created: e.created.clone(), text: first(&e.body) });
        }
        for r in e.replies.iter().filter(|r| fresh(&r.rest)) {
            found.push(JobPost { entry: e.created.clone(), created: r.created.clone(), text: first(&r.body) });
        }
    }
    found
}

#[cfg(test)]
mod upload_tests {
    use super::*;

    fn found(day: &str) -> Vec<Request> {
        unanswered(&DayLog::parse(day), "a1", &Triggers::new(&["//".to_owned()], "Iris"))
    }

    #[test]
    fn a_file_for_the_agent_asks_by_itself() {
        // Alone in its entry: asked, and sent without Send.
        let alone = found("<!-- entry 09:00 -->\n[keep.zip](upload:7f3a9c21) <!-- 48 MB -->\n");
        assert_eq!(alone.len(), 1);
        assert!(alone[0].asked && alone[0].complete, "{alone:?}");
        // With words of mine it waits for Send, as any request.
        let worded = found("<!-- entry 09:00 -->\nimport these as notes\n[keep.zip](upload:7f3a9c21) <!-- 48 MB -->\n");
        assert!(worded[0].asked && !worded[0].complete, "{worded:?}");
        assert_eq!(worded[0].lines.len(), 2);
        let sent = found("<!-- entry 09:00 sent -->\nimport these as notes\n[keep.zip](upload:7f3a9c21) <!-- 48 MB -->\n");
        assert!(sent[0].complete);
        // Answered, it asks no more; a second file in a reply asks again.
        let answered = "<!-- entry 09:00 -->\n[keep.zip](upload:7f3a9c21) <!-- 48 MB -->\n<!-- reply 09:01 by a1 -->\nIt holds 812 notes.\n";
        assert!(found(answered).is_empty());
        let again = found(&format!("{answered}<!-- reply 09:05 -->\n[more.csv](upload:00ff00ff) <!-- 2 KB -->\n"));
        assert!(again.len() == 1 && again[0].asked && again[0].complete, "{again:?}");
        // A photo, or a web link, asks nothing.
        assert!(found("<!-- entry 09:00 -->\n![p](attachments/2026-11-14/p.png)\n[x](https://x.org)\n").is_empty());
        // The agent's own post naming a file asks nothing.
        assert!(found("<!-- entry 09:00 by a1 -->\n[keep.zip](upload:7f3a9c21)\n").is_empty());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_reply_is_given_the_day_in_outline() {
        let long = "word ".repeat(400);
        let day = format!("<!-- section weekly -->\n## This week\n- [ ] dentist\n<!-- entry 09:00 -->\n// research this\n<!-- reply 09:01 by a1 \"Otis\" -->\n{long}\n<!-- entry 09:30 -->\n{long}\n<!-- entry 10:00 by a1 \"Otis\" job -->\n{long}\n<!-- entry 11:00 -->\n// and this\n<!-- reply 11:01 by a1 \"Otis\" -->\n{long}\n<!-- reply 11:02 -->\nmore?\n");
        // Asked in the last thread: the sections whole, each other entry's start and its replies counted, the thread asked in left to the conversation.
        let given = super::outlined(&day, 3, "a1");
        assert!(given.starts_with("<!-- section weekly -->\n## This week\n- [ ] dentist\n<!-- entry 09:00 -->\n// research this\n(1 reply in its thread, the last at 09:01)\n<!-- entry 09:30 -->\nword word"), "{given}");
        assert!(given.ends_with("<!-- entry 11:00 -->\n(the thread we're talking in: its posts follow)\n"), "{given}");
        // Mine to 240 characters, a post of the agent's own to 120.
        let (mine, its) = (given.split("<!-- entry 09:30 -->\n").nth(1).unwrap().lines().next().unwrap(), given.split("job -->\n").nth(1).unwrap().lines().next().unwrap());
        assert!(mine.ends_with('…') && mine.chars().count() <= 241 && its.ends_with('…') && its.chars().count() <= 121, "{mine}\n{its}");
        assert!(given.len() < 700, "{}", given.len());
        // A day with no entry yet is as it is.
        assert_eq!(super::outlined("<!-- section weekly -->\n## This week\n", 0, "a1"), "<!-- section weekly -->\n## This week\n");
    }

    #[test]
    fn new_job_answers_are_found_in_entries_and_threads() {
        let day = "<!-- entry 19:39 -->\n// check the S&P\n<!-- reply 23:36 by a1 \"Iris\" new job -->\nDown 1.2%.\nMore.\n<!-- reply 23:40 by a1 \"Iris\" job -->\nSeen.\n<!-- entry 23:50 by a1 \"Iris\" new job -->\n**Weather** ([context](2026-11-05.md#10:00))\n\nSunny.\n<!-- entry 23:55 by a1 \"Iris\" new -->\nNot a job.\n";
        let found = super::new_job_posts(day);
        let got: Vec<(&str, &str, &str)> = found.iter().map(|p| (p.entry.as_str(), p.created.as_str(), p.text.as_str())).collect();
        assert_eq!(got, [("19:39", "23:36", "Down 1.2%."), ("23:50", "23:50", "Weather")]);
    }

    use super::*;

    #[test]
    fn the_pages_an_answer_read_are_a_list_under_one_line() {
        assert_eq!(sources_list(&[]), "");
        let pages = [
            ("Naps  and\nmemory [2026]".to_owned(), "https://a.example/naps (1)".to_owned()),
            (String::new(), "https://b.example/".to_owned()),
            ("x".repeat(200), "https://c.example/".to_owned()),
        ];
        let list = sources_list(&pages);
        let rows: Vec<&str> = list.lines().collect();
        assert_eq!(rows[0], "<!-- sources -->");
        assert_eq!(rows[1], "- [Naps and memory 2026](https://a.example/naps%20%281%29)");
        assert_eq!(rows[2], "- [https://b.example/](https://b.example/)");
        assert!(rows[3].starts_with("- [xxx") && rows[3].contains("…](https://c.example/)") && rows[3].chars().count() < 150, "{}", rows[3]);
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn a_list_of_sources_the_model_wrote_itself_is_cut() {
        assert_eq!(without_sources("Naps help.\n\n<!-- sources -->\n- [made up](https://x.example/)\n"), "Naps help.");
        assert_eq!(without_sources("Naps help.\n- [a link](https://x.example/)"), "Naps help.\n- [a link](https://x.example/)");
    }

    fn found(text: &str) -> Vec<Request> {
        unanswered(&DayLog::parse(text), "a1", &triggers())
    }

    #[test]
    fn a_request_is_a_post_of_mine_starting_with_slashes() {
        let text = "<!-- entry 09:00 sent -->\n// what's a good name for a cat?\nmore\n<!-- entry 10:00 -->\nsee https://x.org // not this\n    // nor this, code\n//\n";
        assert_eq!(
            found(text),
            vec![Request { entry: 0, created: "09:00".into(), lines: vec!["// what's a good name for a cat?".into(), "more".into()], posts: vec![0, 0], asked: true, complete: true }]
        );
    }

    #[test]
    fn a_trigger_in_a_past_days_addendum_asks_nothing() {
        let text = "<!-- entry 09:00 -->\n// asked that day\n<!-- entry 2026-11-12 10:00 addendum -->\n// not asked\n<!-- reply 2026-11-12 10:05 -->\nHey, nor this\n";
        assert_eq!(found(text).iter().map(|r| r.created.as_str()).collect::<Vec<_>>(), ["09:00"]);
    }

    /// The default triggers, for the agent Salai.
    fn triggers() -> Triggers {
        Triggers::new(&crate::settings::Settings::default().triggers, "Salai")
    }

    #[test]
    fn a_post_starting_with_a_trigger_asks_the_agent() {
        let asks = |post: &str| found(&format!("<!-- entry 09:00 sent -->\n{post}\n")).first().map(|r| r.lines.clone());
        for post in ["// the weather?", "//the weather?", "Salai, what's the weather?", "salai what's the weather?", "SALAI: the weather", "  Hey, the weather", "hey salai, the weather", "\n   Hey the weather"] {
            assert_eq!(asks(post), Some(vec![post.trim().to_owned()]), "{post:?}");
        }
        // Photos above it don't count; the whole post is asked.
        assert_eq!(asks("![cat](a.jpg)\n// what's this?"), Some(vec!["![cat](a.jpg)".into(), "// what's this?".into()]));
        assert_eq!(asks("Hey, two things:\n\n- the weather\n- the trains"), Some(vec!["Hey, two things:".into(), "- the weather".into(), "- the trains".into()]));
        // Not a longer word, not alone, not inside a sentence, not in code.
        for post in ["Salaid is a word", "Heya there", "Hey", "Salai, ", "I told Salai about it", "It was fun. Heya!", "Salai.", "\n// \n", "Hello world\n//", "We went to Nevada", "Iris, the weather?", "```\n// code\n```", "Some code:\n```\nsalai what\n```", "a list\n    // set in, code", "see https://x.org // a name?", "v1.salai is a host"] {
            assert_eq!(asks(post), None, "{post:?}");
        }
        // In the middle of what I write: a later line, or a word starting a sentence. The whole post is asked.
        for post in ["Thinking about cats.\n// a name?", "Back from the dentist.\nsalai when is the next one?", "Back from the dentist. Salai, when is the next one?", "So tired today! hey what's on tomorrow", "Done… salai: what's left?", "```\ncode\n```\nSalai, what does it do?", "Told her. Salai", "Hello world\nsalai", "Hello world salai ", "What's left, Salai?", "![cat](a.jpg)\nHey"] {
            assert_eq!(asks(post), Some(post.lines().map(str::to_owned).collect()), "{post:?}");
        }
        // Whatever the agent's name is now, in any script; with no name, the others.
        let named = |name: &str| Triggers::new(&["{name}".to_owned()], name);
        assert_eq!(named("살라이").asked("살라이, 날씨 어때?"), Some("날씨 어때?"));
        assert_eq!(named("Sir Hop").asked("sir hop: hi"), Some("hi"));
        assert_eq!(Triggers::new(&["{name}".to_owned(), "//".to_owned()], "").asked("// hi"), Some("hi"));
    }

    #[test]
    fn in_a_notes_thread_a_post_of_mine_asks_only_as_on_a_day() {
        // Its markers carry their date; the rule is the day's.
        let threads = "<!-- entry 2026-11-07 09:00 sent -->\nWhich resort near Perast?\n<!-- entry 2026-11-07 09:10 sent -->\n// And the trains\n<!-- reply 2026-11-07 09:11 by a1 \"Iris\" -->\nTwo lines.\n<!-- reply 2026-11-07 09:15 -->\nPrices?\n";
        let found = unanswered(&DayLog::parse(threads), "a1", &triggers());
        // The first thread never asked; in the second, which the agent is in, my reply speaks to it.
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].entry, found[0].lines.clone(), found[0].asked, found[0].complete), (1, vec!["Prices?".to_owned()], false, false));
    }

    #[test]
    fn a_post_marked_ask_is_a_request_with_no_trigger() {
        // The sparkle's press, then Ask: `ask sent`, the whole post what I ask, a photo with it.
        let day = "<!-- entry 07:25 -->\n![shot](attachments/2026-12-13/shot.png)\n<!-- reply 07:26 ask sent -->\nrome model\n";
        assert_eq!(found(day), vec![Request { entry: 0, created: "07:25".into(), lines: vec!["rome model".into()], posts: vec![1], asked: true, complete: true }]);
        let own = found("<!-- entry 07:25 ask sent -->\n![shot](attachments/2026-12-13/shot.png)\nwhat is this?\n");
        assert_eq!((own[0].lines.len(), own[0].asked, own[0].complete), (2, true, true));
        // Not sent yet, it waits for Ask.
        assert!(!found(&day.replace("ask sent", "ask"))[0].complete);
        // `sent` alone asks nothing (a shared entry has it), nor `ask` on a post with no text.
        assert!(found("<!-- entry 07:25 sent -->\nrome model\n").is_empty());
        assert!(found("<!-- entry 07:25 ask sent -->\n\n").is_empty());
        // Answered, by a reply or by `done` alone, it asks no more.
        assert!(found(&format!("{day}<!-- reply 07:27 by a1 -->\nThe city.\n")).is_empty());
        assert!(found(&day.replace("ask sent", "ask done")).is_empty());
        // Not in a past day's addendum.
        assert!(found("<!-- entry 2026-11-12 10:00 addendum ask sent -->\nnot asked\n").is_empty());
    }

    #[test]
    fn code_blocks_sections_and_the_preamble_wake_nothing() {
        let text = "// in the preamble\n<!-- section notes -->\n// in a section\n<!-- entry 09:00 -->\n```\n// code\n```\n~~~rust\n``` still code\n// code\n~~~\n";
        assert!(found(text).is_empty());
    }

    #[test]
    fn an_agent_reply_answers_what_came_before_it() {
        let text = "<!-- entry 09:00 -->\n// first?\n<!-- reply 09:01 by a1 -->\nAnswer.\n<!-- reply 09:05 -->\n// second?\n\n<!-- entry 10:00 -->\n// done?\n<!-- reply 10:01 by a1 -->\nYes.\n";
        let requests = found(text);
        assert_eq!(requests.len(), 1);
        assert_eq!((requests[0].entry, requests[0].lines.as_slice()), (0, ["// second?".to_owned()].as_slice()));
        assert!(requests[0].asked);
        // Another writer's request isn't mine to ask.
        assert!(found("<!-- entry 09:00 -->\nhi\n<!-- reply 09:01 by p2 -->\n// theirs\nx\n").is_empty());
    }

    #[test]
    fn several_lines_in_a_thread_are_one_request() {
        let text = "<!-- entry 09:00 -->\n// one\n\n<!-- reply 09:02 -->\n// two\n";
        let requests = found(text);
        assert_eq!(requests[0].lines, ["// one", "// two"]);
        assert_eq!(requests[0].posts, [0, 1]);
        // Spaces before it don't count (the developer's ` // add a Parking section…`, 2026-11-09; any number, 2026-11-10).
        assert_eq!(found("<!-- entry 09:00 -->\n // one\n   // two\n")[0].lines, ["// one", "   // two"]);
        assert_eq!(found("<!-- entry 09:00 -->\n    // four\n")[0].lines, ["// four"]);
        // Not sent: Enter and lines after it don't send it.
        assert!(!requests[0].complete);
        assert!(!found("<!-- entry 09:00 -->\n// typing\n\nmore\n<!-- entry 09:05 -->\nx\n")[0].complete);
        // Sent from the post its last line is in.
        assert!(found("<!-- entry 09:00 sent -->\n// asked\n")[0].complete);
        assert!(found("<!-- entry 09:00 -->\n// one\n<!-- reply 09:02 edited 09:03 sent -->\n// two\n")[0].complete);
        // A post sent earlier doesn't send what was written after it.
        assert!(!found("<!-- entry 09:00 sent -->\n// one\n<!-- reply 09:02 -->\n// two\n")[0].complete);
    }

    #[test]
    fn a_note_closes_what_waited_before_it() {
        let thread = "<!-- entry 09:00 -->\n// a cat's name?\n<!-- reply 09:01 by a1 -->\nMiso.\n<!-- reply 09:05 -->\njust a thought\n<!-- reply 09:06 -->\nanother";
        assert_eq!(found(thread)[0].posts, [2, 3]);
        assert!(found(&thread.replace("09:06 -->", "09:06 note -->")).is_empty());
        // What I write after a note speaks to it again.
        let after = format!("{}\n<!-- reply 09:10 -->\nand a dog's?\n", thread.replace("09:06 -->", "09:06 note -->"));
        assert_eq!(found(&after)[0].posts, [4]);
    }

    #[test]
    fn once_it_answered_a_thread_my_replies_speak_to_it() {
        let text = "<!-- entry 09:00 -->\nnot to it\n<!-- reply 09:01 -->\nnor this\n<!-- reply 09:02 sent -->\n// a cat's name?\n<!-- reply 09:03 by a1 -->\nMiso.\n<!-- reply 09:05 sent -->\nNice, and a dog's?\n\nmaybe\n\n";
        let requests = found(text);
        assert_eq!(requests[0].lines, ["Nice, and a dog's?", "maybe"]);
        assert!(!requests[0].asked && requests[0].complete);
        // A // among them asks.
        let asked = format!("{text}<!-- reply 09:06 sent -->\n// really?\n\n");
        assert_eq!(found(&asked)[0].lines, ["Nice, and a dog's?", "maybe", "// really?"]);
        assert!(found(&asked)[0].asked);
        // Its next reply answers that too.
        assert!(found(&format!("{text}<!-- reply 09:06 by a1 -->\nRex.\n")).is_empty());
        // Not sent yet.
        assert!(!found("<!-- entry 09:00 -->\n// q\n<!-- reply 09:01 by a1 -->\nA.\n<!-- reply 09:05 -->\nthanks\n\n")[0].complete);
    }

    #[test]
    fn a_request_done_without_a_reply_is_answered() {
        let day = "<!-- entry 09:00 -->\nx\n<!-- reply 09:01 sent -->\n// delete this thread\n\n";
        let done = daylog::mark_post(day, 0, 1, DONE, SENT).unwrap();
        assert_eq!(done, day.replace("09:01 sent", "09:01 done"));
        assert!(found(&done).is_empty());
        assert!(daylog::mark_post(&done, 0, 1, DONE, SENT).is_none());
        // My next reply there speaks to the agent, as after a reply of its own.
        let next = format!("{done}<!-- reply 09:05 sent -->\nthanks\n");
        assert_eq!(found(&next)[0].lines, ["thanks"]);
        // The entry's own marker, with what it had kept.
        let own = "<!-- entry 09:00 edited 09:02 via phone sent -->\r\n// fix\r\n";
        assert_eq!(daylog::mark_post(own, 0, 0, DONE, SENT).unwrap(), "<!-- entry 09:00 edited 09:02 via phone done -->\r\n// fix\r\n");
    }

    #[test]
    fn authors_are_read_from_the_rest() {
        assert_eq!(author("by a1"), Some("a1"));
        assert_eq!(author("via phone by a2 later"), Some("a2"));
        assert_eq!(author("via phone"), None);
        assert_eq!(author("by"), None);
        assert_eq!(author(r#"by a1 "Otis""#), Some("a1"));
    }

    #[test]
    fn a_reply_keeps_the_name_its_writer_had() {
        assert_eq!(by("a1", "Otis"), r#"by a1 "Otis""#);
        assert_eq!(by("a1", "Sir Hop"), r#"by a1 "Sir Hop""#);
        // Nothing in the name can end the marker or its quotes.
        assert_eq!(by("a1", r#"Ot"is -->"#), r#"by a1 "Otis ->""#);
        assert_eq!(by("a1", " \" "), "by a1");
    }

    #[test]
    fn an_answer_cant_split_the_day() {
        let answer = "Sure:\n<!-- entry 09:00 -->\n<!-- section x -->\nok";
        assert_eq!(reply_text(answer), "Sure:\n <!-- entry 09:00 -->\n <!-- section x -->\nok");
        let day = "<!-- entry 09:00 -->\n// q\n\n";
        let after = daylog::append_reply_to(day, 0, "09:01", &by("a1", "Otis"), &reply_text(answer)).unwrap();
        let log = DayLog::parse(&after);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].replies.len(), 1);
        assert!(found(&after).is_empty());
    }

    #[test]
    fn a_reply_goes_after_the_post_it_answers() {
        let day = "<!-- entry 09:00 -->\n// one?\n\n<!-- reply 09:02 -->\n// two?\n\n<!-- entry 10:00 -->\nx\n";
        let after = daylog::insert_reply_after(day, 0, 0, "09:03", &by("a1", "Otis"), "One.").unwrap();
        assert_eq!(after, "<!-- entry 09:00 -->\n// one?\n<!-- reply 09:03 by a1 \"Otis\" -->\nOne.\n\n<!-- reply 09:02 -->\n// two?\n\n<!-- entry 10:00 -->\nx\n");
        // The follow-up still waits, after the answer.
        assert_eq!(found(&after)[0].lines, ["// two?"]);
        assert!(daylog::insert_reply_after(day, 0, 2, "09:03", "", "x").is_none());
    }
}

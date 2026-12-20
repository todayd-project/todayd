//! A mail the agent wrote for me, sent when I press Send
//! (docs/epics/gmail.md, MAIL-7).
//!
//! The agent never sends. Its tool (`draft_mail`, tools/mail.rs) writes a
//! reply in the thread, marked `mail-draft`: the recipients, the subject
//! and the text, as lines I can read and change. The app draws Send and
//! Discard under it, and a press puts a word on the post's marker
//! (`mail-send`, `mail-drop`), as a plan's buttons do (`workflows.rs`).
//! The outbox here, a routine per journal, reads the word from the synced
//! file and acts on it: **what is sent is what the post says when I press**,
//! parsed again from its text, to the addresses it names.
//!
//! A post is sent at most once. Its marker goes from `mail-draft` to
//! `mail-sending` before anything is said to Gmail, and that write must
//! land first; only then is the mail sent, and the marker made `mail-sent`
//! or `mail-failed`. A post found `mail-sending` when the pod starts was cut short: it is marked failed,
//! saying to look in Gmail's Sent before sending again, and never sent
//! again by itself.

use std::{collections::BTreeMap, io, sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};
use todayd_core::daylog::{self, DayLog};

use super::mail::{self, Outgoing};
use crate::{
    server::PodJournal,
    store::{Expect, Put},
};

/// A draft's state, one of these on its post's marker. Words of their
/// own: `sent` and `new` on a marker mean other things (a request I sent,
/// a post I haven't seen).
pub const DRAFT: &str = "mail-draft";
const SENDING: &str = "mail-sending";
const SENT: &str = "mail-sent";
const DROPPED: &str = "mail-dropped";
const FAILED: &str = "mail-failed";
/// Starts the word that holds a draft's id, and the ones for the
/// addresses to point out and for when it was sent.
const ID: &str = "mail=";
const STRANGERS: &str = "strangers=";
const AT: &str = "mail-at=";
/// The buttons' words (`src/maildraft.ts`).
const SEND: &str = "mail-send";
const DROP: &str = "mail-drop";
/// Starts the line under a draft that says why it wasn't sent. Not part
/// of the mail.
pub const NOTE: &str = "⟵ ";

const LOOK_EVERY: Duration = Duration::from_secs(30);
/// How many days back a press is looked for: a draft older than that is
/// asked for again.
const DAYS: u64 = 7;
/// The most text a mail holds.
pub const MAX_TEXT: usize = 20_000;
pub const MAX_SUBJECT: usize = 300;

/// A draft as its post says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub text: String,
}

impl Draft {
    /// The post's text: who to, the subject, a blank line, the mail.
    pub fn post(&self) -> String {
        let cc = if self.cc.is_empty() { String::new() } else { format!("Cc: {}\n", self.cc.join(", ")) };
        format!("To: {}\n{cc}Subject: {}\n\n{}\n", self.to.join(", "), self.subject, self.text.trim())
    }

    /// The draft a post's text says, as it is now: I may have changed it.
    /// Every address must be one, or nothing is sent.
    pub fn parse(body: &str) -> Result<Self, String> {
        let mut lines = body.lines().map(|l| l.trim_end_matches('\r')).skip_while(|l| l.trim().is_empty()).peekable();
        let mut field = |name: &str| -> Option<String> {
            let value = lines.peek()?.trim().strip_prefix(name)?.trim().to_owned();
            lines.next();
            Some(value)
        };
        let people = |line: &str, what: &str| -> Result<Vec<String>, String> {
            line.split(',').map(str::trim).filter(|a| !a.is_empty()).map(|a| mail::address_of(a).ok_or_else(|| format!("{a} isn't an email address ({what})"))).collect()
        };
        let to = people(&field("To:").ok_or("The draft's first line is To: with who it goes to")?, "To")?;
        let cc = match field("Cc:") {
            Some(line) => people(&line, "Cc")?,
            None => Vec::new(),
        };
        let subject = field("Subject:").ok_or("The draft has no Subject: line after To: and Cc:")?;
        let text: Vec<&str> = lines.filter(|l| !l.starts_with(NOTE)).collect();
        let draft = Self { to, cc, subject, text: text.join("\n").trim().to_owned() };
        draft.check()?;
        Ok(draft)
    }

    /// Whether it can be sent, or why not.
    pub fn check(&self) -> Result<(), String> {
        if self.to.is_empty() {
            return Err("The mail goes to no one: To: is empty".into());
        }
        if self.to.len() + self.cc.len() > mail::MAX_RECIPIENTS {
            return Err(format!("A mail goes to at most {} addresses", mail::MAX_RECIPIENTS));
        }
        if self.subject.trim().is_empty() || self.subject.chars().count() > MAX_SUBJECT {
            return Err(format!("The subject is one line of at most {MAX_SUBJECT} characters"));
        }
        if self.text.trim().is_empty() || self.text.len() > MAX_TEXT {
            return Err(format!("The mail's text is at most {MAX_TEXT} characters, and not empty"));
        }
        Ok(())
    }
}

/// What the pod keeps of a draft beside its post: what the post can't
/// hold in words of a marker.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Kept {
    /// The `Message-ID` of the message it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    in_reply_to: Option<String>,
}

const KEPT: &str = "mail-drafts.json";
/// How many drafts' own facts are kept: the oldest go.
const MOST_KEPT: usize = 200;

fn kept(journal: &PodJournal) -> BTreeMap<String, Kept> {
    std::fs::read_to_string(journal.data_dir().join(KEPT)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// A new draft's id, which sorts by when it was made, and the words of
/// its post's marker after the agent's name: `mail-draft mail=<id>`, and
/// the addresses to point out to me, if any (`strangers=a@x,b@y`).
pub fn start(journal: &PodJournal, in_reply_to: Option<String>, new: &[String]) -> io::Result<String> {
    let id = format!("{:x}", chrono::Utc::now().timestamp_millis());
    let mut all = kept(journal);
    all.insert(id.clone(), Kept { in_reply_to });
    while all.len() > MOST_KEPT {
        all.pop_first();
    }
    std::fs::create_dir_all(journal.data_dir())?;
    todayd_core::journal::atomic_write(&journal.data_dir().join(KEPT), &serde_json::to_vec_pretty(&all).map_err(io::Error::other)?)?;
    let new = if new.is_empty() { String::new() } else { format!(" {STRANGERS}{}", new.join(",")) };
    Ok(format!("{DRAFT} {ID}{id}{new}"))
}

/// The posts of a day's text that are mail: each its entry, its place in
/// the thread (`daylog::set_post_word`'s), and its marker's words.
fn posts(text: &str) -> Vec<(usize, usize, Vec<String>)> {
    let log = DayLog::parse(text);
    let mut found = Vec::new();
    for (i, entry) in log.entries.iter().enumerate() {
        for (n, reply) in entry.replies.iter().enumerate() {
            let words: Vec<String> = reply.rest.split(' ').map(str::to_owned).collect();
            if words.iter().any(|w| w.starts_with(ID)) && todayd_core::requests::author(&reply.rest).is_some() {
                found.push((i, n + 1, words));
            }
        }
    }
    found
}

fn id_of(words: &[String]) -> Option<&str> {
    words.iter().find_map(|w| w.strip_prefix(ID))
}

/// Writes the post of draft `id` in the day file `path` again: its
/// marker without `off` and with `on`, and under its text `note`, or no
/// note. Whether it was written; `false` when the post is gone or the
/// file kept moving.
fn rewrite(journal: &PodJournal, path: &str, id: &str, off: &[&str], on: &[String], note: Option<&str>) -> io::Result<bool> {
    for _ in 0..5 {
        let Some((bytes, rev)) = journal.store.read(path)? else { return Ok(false) };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let Some((i, post, words)) = posts(&text).into_iter().find(|(_, _, words)| id_of(words) == Some(id)) else { return Ok(false) };
        let mut after = text.clone();
        for word in words.iter().filter(|w| off.contains(&w.as_str()) || w.starts_with(AT)) {
            after = daylog::set_post_word(&after, i, post, word, false).unwrap_or(after);
        }
        for word in on {
            after = daylog::set_post_word(&after, i, post, word, true).unwrap_or(after);
        }
        let log = DayLog::parse(&after);
        let body = &log.entries[i].replies[post - 1].body;
        let mut lines: Vec<&str> = body.trim_end().lines().filter(|l| !l.starts_with(NOTE)).collect();
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        let noted = note.map(|n| format!("{NOTE}{}", n.replace(['\r', '\n'], " ")));
        if let Some(noted) = &noted {
            lines.extend(["", noted.as_str()]);
        }
        after = daylog::with_post_body(&after, i, post, &lines.join("\n")).unwrap_or(after);
        if after == text {
            return Ok(true);
        }
        match journal.store.put(path, after.as_bytes(), Expect::Rev(rev), None, "mail")? {
            Put::Stored(_) | Put::Merged(_) => return Ok(true),
            Put::Moved(_) | Put::BaseMissing(_) => continue,
        }
    }
    Ok(false)
}

const STATES: [&str; 6] = [DRAFT, SENDING, SENT, DROPPED, FAILED, SEND];

/// The day files a press is looked for in: today's and the days before.
fn days(journal: &PodJournal) -> Vec<String> {
    let today = todayd_core::journal::today(todayd_core::settings::read(journal.journal.root()).day_start);
    let Ok(today) = chrono::NaiveDate::parse_from_str(&today, "%Y-%m-%d") else { return Vec::new() };
    (0..DAYS).map(|n| format!("{}.md", (today - chrono::Days::new(n)).format("%Y-%m-%d"))).collect()
}

/// The notes' threads files (`notes/<name>/threads.md`): a draft asked for
/// in a note's comments is pressed there (2026-12-07). Found by the
/// folders, without reading the notes; a comment's draft has no age at
/// which a press is no longer looked for.
fn threads(journal: &PodJournal) -> Vec<String> {
    let Ok(notes) = std::fs::read_dir(journal.journal.root().join(todayd_core::notes::FOLDER)) else { return Vec::new() };
    let mut found: Vec<String> = notes
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .map(|name| todayd_core::notes::threads_path(&name))
        .filter(|path| journal.journal.root().join(path).is_file())
        .collect();
    found.sort();
    found
}

/// One look at the journal's drafts: a Discard taken, a Send carried out.
/// `starting`: the pod has just started, so a post still `sending` was cut
/// short.
async fn look(journal: &Arc<PodJournal>, starting: bool) -> io::Result<()> {
    for path in days(journal).into_iter().chain(threads(journal)) {
        // Read from the folder as it is, without the store: a look takes
        // nothing in and changes nothing, so it can't get ahead of the
        // journal's own watch. The store is asked only to write (`rewrite`).
        let Ok(text) = std::fs::read_to_string(journal.journal.root().join(&path)) else { continue };
        if !text.contains(ID) {
            continue;
        }
        for (i, post, words) in posts(&text) {
            let has = |w: &str| words.iter().any(|x| x == w);
            let Some(id) = id_of(&words).map(str::to_owned) else { continue };
            let waiting = has(DRAFT) || has(FAILED);
            let both = [&STATES[..], &[DROP]].concat();
            if starting && has(SENDING) {
                rewrite(journal, &path, &id, &both, &[FAILED.into()], Some("Not known whether this was sent: the pod stopped while sending. Look in Gmail's Sent before sending it again."))?;
            } else if waiting && has(DROP) {
                rewrite(journal, &path, &id, &both, &[DROPPED.into()], None)?;
            } else if waiting && has(SEND) {
                let body = DayLog::parse(&text).entries[i].replies[post - 1].body.clone();
                send(journal, &path, &id, &body).await?;
            }
        }
    }
    Ok(())
}

/// Sends the draft `id` as its post's text `body` says it, once.
async fn send(journal: &Arc<PodJournal>, path: &str, id: &str, body: &str) -> io::Result<()> {
    let both = [&STATES[..], &[DROP]].concat();
    let noted = |note: String| rewrite(journal, path, id, &both, &[FAILED.into()], Some(&note));
    let fail = |why: String| noted(format!("Not sent: {why}"));
    let draft = match Draft::parse(body) {
        Ok(draft) => draft,
        Err(why) => return fail(why).map(drop),
    };
    let Some(account) = journal.mail_account() else {
        return fail("Gmail isn't connected: it is added in settings, under Tools, Connections".into()).map(drop);
    };
    // Marked as being sent before anything is said to Gmail; if that
    // doesn't land, nothing is sent, and the press is still there to take.
    if !rewrite(journal, path, id, &both, &[SENDING.into()], None)? {
        return Ok(());
    }
    let out = Outgoing { to: draft.to, cc: draft.cc, subject: draft.subject, text: draft.text, in_reply_to: kept(journal).get(id).and_then(|k| k.in_reply_to.clone()) };
    match journal.mail().send(&account, &out).await {
        Ok(()) => {
            let at = format!("{AT}{}", chrono::Local::now().format("%H:%M"));
            rewrite(journal, path, id, &both, &[SENT.into(), at], None)?;
        }
        // Handed to Gmail with no answer back: not "not sent".
        Err(unsure @ mail::MailError::Unsure(_)) => {
            noted(unsure.to_string())?;
        }
        Err(why) => {
            fail(why.to_string())?;
        }
    }
    Ok(())
}

/// A journal's outbox: looks at each change of the journal and every
/// `LOOK_EVERY` for a draft I pressed Send or Discard on.
pub async fn drive(journal: Arc<PodJournal>) {
    let mut changes = journal.store.subscribe();
    let mut starting = true;
    loop {
        if let Err(e) = look(&journal, starting).await {
            eprintln!("todayd: a mail's draft in {} couldn't be acted on: {e}", journal.id());
        }
        starting = false;
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
                // Let a burst of writes settle.
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_reads_back_from_its_post_as_i_left_it() {
        let draft = Draft { to: vec!["pat@example.org".into(), "lee@example.org".into()], cc: vec!["kim@example.org".into()], subject: "Re: The papers".into(), text: "Hi Pat,\n\nThanks.\n".into() };
        let post = draft.post();
        assert_eq!(post, "To: pat@example.org, lee@example.org\nCc: kim@example.org\nSubject: Re: The papers\n\nHi Pat,\n\nThanks.\n");
        assert_eq!(Draft::parse(&post), Ok(Draft { text: "Hi Pat,\n\nThanks.".into(), ..draft.clone() }));
        // My changes count: a name beside an address, a line added, no Cc; a note under it isn't the mail's.
        let mine = "\nTo: Pat Lee <pat@example.org>\r\nSubject: Re: The papers, again\n\nHi Pat,\nTo: not a header here\n\n⟵ Not sent: Gmail couldn't be reached\n";
        assert_eq!(Draft::parse(mine), Ok(Draft { to: vec!["pat@example.org".into()], cc: Vec::new(), subject: "Re: The papers, again".into(), text: "Hi Pat,\nTo: not a header here".into() }));
        // What can't be sent says why, and nothing is.
        assert_eq!(Draft::parse("To: pat\nSubject: x\n\nHi"), Err("pat isn't an email address (To)".into()));
        assert!(Draft::parse("To: \nSubject: x\n\nHi").unwrap_err().contains("no one"));
        assert!(Draft::parse("Subject: x\n\nHi").unwrap_err().contains("first line is To:"));
        assert!(Draft::parse("To: a@b.example\n\nHi").unwrap_err().contains("no Subject:"));
        assert!(Draft::parse("To: a@b.example\nSubject: x\n\n \n").unwrap_err().contains("not empty"));
        let many = (0..11).map(|n| format!("p{n}@b.example")).collect::<Vec<_>>().join(", ");
        assert!(Draft::parse(&format!("To: {many}\nSubject: x\n\nHi")).unwrap_err().contains("at most 10"));
    }
}

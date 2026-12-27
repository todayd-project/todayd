//! Three-way merge of a synced text file (docs/epics/done/pod-sync.md, SYNC-5):
//! two versions changed from one base become one text, plus the changes
//! that contradict each other, kept aside as conflicts to accept or reject.
//!
//! `kept` is the version the pod already has: where both sides changed the
//! same lines, its lines stay in the text and the other side's wait in a
//! `Conflict`. Nothing either side wrote is lost.
//!
//! A day file is merged block by block (day log format, daylog.rs):
//! sections by id, entries by the time they were created, so entries added
//! on both sides are all kept, in time order, and an edit to one entry
//! never meets an edit to another. An entry's thread is merged the same
//! way inside it: its own text and each reply as blocks, replies by the
//! time they were created. Within a block, and in any other text
//! file, lines are merged with these rules:
//!
//! - Lines changed on one side only take that change.
//! - Lines added on both sides at the same place are both kept, `kept`'s
//!   first; lines added next to lines the other side changed are no
//!   conflict either.
//! - Lines deleted on one side and changed on the other keep the change.
//! - Lines changed differently on both sides are a conflict.

use serde::{Deserialize, Serialize};
use similar::{MergeResolution, TextMerge};

use crate::daylog::{self, DayLog, Entry, Section};

/// The merged text and the changes it couldn't take in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub text: String,
    pub conflicts: Vec<Conflict>,
}

/// Lines both sides changed: `kept` is in the merged text, `other` waits
/// for the user to accept it in their place or reject it. `block` is the
/// marker line of the entry or section they are in (without its line
/// break), empty outside one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub block: String,
    pub base: String,
    pub kept: String,
    pub other: String,
}

/// Where conflicts wait, in the journal, so they sync to every device:
/// one file per merge that left some, deleted when they are all resolved.
pub const CONFLICTS: &str = ".todayd/conflicts";

/// A merge's conflicts, as kept in `CONFLICTS`: `file` merged when `device`
/// sent its version at `at`; `other` in each conflict is that device's.
/// The agent's proposed edits (AGT-7) are kept the same way, `by` its id
/// and `device` its name: `kept` is my text, `other` its suggestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflicts {
    pub file: String,
    pub device: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// For the agent's suggestions: the thread they were asked for in, by
    /// its entry's created time, so the app can point there to them (the
    /// developer, 2026-11-06: a suggestion off screen goes unseen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_in: Option<String>,
    pub conflicts: Vec<Conflict>,
}

/// The `device` of conflicts an open day found with its file on disk,
/// written there by a sync or another editor.
pub const ON_DISK: &str = "disk";

impl Conflicts {
    /// The file to keep them in, named by time and device (`n` tells
    /// apart two in one second).
    pub fn path(&self, n: usize) -> String {
        let at = self.at.get(..19).unwrap_or(&self.at).replace([':', '-'], "");
        let device: String = self.device.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let n = if n == 0 { String::new() } else { format!("-{n}") };
        format!("{CONFLICTS}/{at}-{device}{n}.json")
    }
}

/// Where `text` is in the day `day`, searched from the marker line of
/// `block` (an entry or section, found by its creation time or id, as
/// stamps change with edits), else anywhere; `None` if it isn't there. As
/// the editor places a conflict (`place` in `src/conflicts.ts`).
pub fn locate(day: &str, block: &str, text: &str) -> Option<usize> {
    if text.is_empty() {
        return None;
    }
    // In a note: the heading line the text is under, so of two copies the
    // one in its own section is found (a removal of `move_content`; the
    // developer's reading notes, 2026-12-03: each person's section had the
    // same `**Things to do next week**` line).
    if block.starts_with('#') {
        let start = if day.starts_with(&format!("{block}\n")) { 0 } else { day.find(&format!("\n{block}\n")).map_or(0, |at| at + 1) };
        return day[start..].find(text).map(|at| start + at).or_else(|| day.find(text));
    }
    let key = block
        .strip_prefix("<!-- ")
        .and_then(|rest| {
            if let Some(after) = rest.strip_prefix("entry ") {
                let time = daylog::marker_fields(block).map(|(created, _, _)| created)?;
                after.starts_with(time).then(|| format!("entry {time}"))
            } else {
                let id: String = rest.strip_prefix("section ")?.chars().take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-').collect();
                (!id.is_empty()).then(|| format!("section {id}"))
            }
        });
    let start = key.map_or(0, |key| {
        let line = format!("<!-- {key} ");
        if day.starts_with(&line) { 0 } else { day.find(&format!("\n{line}")).map_or(0, |at| at + 1) }
    });
    day[start..].find(text).map(|at| start + at).or_else(|| day.find(text))
}

/// Writes `conflicts` into the journal at `root`, in a new file of
/// `CONFLICTS`; its path.
pub fn save(root: &std::path::Path, conflicts: &Conflicts) -> std::io::Result<String> {
    let json = serde_json::to_vec_pretty(conflicts).map_err(std::io::Error::other)?;
    let path = (0..).map(|n| conflicts.path(n)).find(|p| !root.join(p).exists()).expect("some name is free");
    let full = root.join(&path);
    std::fs::create_dir_all(full.parent().expect("in a folder"))?;
    crate::journal::atomic_write(&full, &json)?;
    Ok(path)
}

/// The changes from `old` to `new`, paragraph by paragraph (blocks between
/// blank lines): each a run of changed paragraphs as (the old text, its new
/// text). One that only adds is anchored to the paragraph before it (or
/// after, at the start), as a suggestion is found by its old text. The old
/// text is `old`'s own, from the run's first paragraph to its last, with
/// the blank lines between them as they are: joined again with one blank
/// line each, it wasn't in a note with two between its paragraphs, and the
/// suggestion could only be dismissed (the developer's pasted list of
/// restaurants, 2026-12-19). The pod's agent drafts a note's change so
/// (`store_suggestions` in the pod's `agent/notes.rs`), and a local
/// journal's does (`drafted`).
pub fn hunks(old: &str, new: &str) -> Vec<(String, String)> {
    // Each paragraph and where it starts in its text.
    let split = |t: &str| -> Vec<(usize, String)> {
        t.split("\n\n").map(|p| p.trim_matches('\n')).filter(|p| !p.trim().is_empty()).map(|p| (p.as_ptr() as usize - t.as_ptr() as usize, p.to_owned())).collect()
    };
    let (starts, a): (Vec<usize>, Vec<String>) = split(old).into_iter().unzip();
    let b: Vec<String> = split(new).into_iter().map(|(_, p)| p).collect();
    // The longest common run of paragraphs, by dynamic programming.
    let mut lcs = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    // The old paragraphs gone (by their place in `a`, one run), the new ones come, and the paragraph before them.
    let mut pending: (Vec<usize>, Vec<String>, Option<String>) = (Vec::new(), Vec::new(), None);
    let flush = |pending: &mut (Vec<usize>, Vec<String>, Option<String>), next: Option<&String>, out: &mut Vec<(String, String)>| {
        let (gone, came, before) = std::mem::take(pending);
        if gone.is_empty() && came.is_empty() {
            return;
        }
        if let (Some(&first), Some(&last)) = (gone.first(), gone.last()) {
            out.push((old[starts[first]..starts[last] + a[last].len()].to_owned(), came.join("\n\n")));
        } else if let Some(before) = before {
            out.push((before.clone(), format!("{before}\n\n{}", came.join("\n\n"))));
        } else if let Some(next) = next {
            out.push((next.clone(), format!("{}\n\n{next}", came.join("\n\n"))));
        }
    };
    let mut last_same: Option<String> = None;
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            pending.2 = last_same.clone();
            flush(&mut pending, Some(&a[i]), &mut out);
            last_same = Some(a[i].clone());
            i += 1;
            j += 1;
        } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
            pending.1.push(b[j].clone());
            j += 1;
        } else {
            pending.0.push(i);
            i += 1;
        }
    }
    pending.2 = last_same;
    flush(&mut pending, None, &mut out);
    out
}

/// The change from `doc` to `new_doc`, a note's or an index's document in
/// the journal file `file`, kept as the suggestions of the agent `id`
/// named `name`, to approve or reject one by one where the file is open;
/// the file itself is left as it is. How many, and the path they are kept
/// at: none, and no file, when nothing changes.
pub fn drafted(root: &std::path::Path, file: &str, id: &str, name: &str, at: &str, doc: &str, new_doc: &str) -> std::io::Result<(usize, Option<String>)> {
    let conflicts: Vec<Conflict> = hunks(doc, new_doc).into_iter().map(|(kept, other)| Conflict { block: String::new(), base: kept.clone(), kept, other }).collect();
    if conflicts.is_empty() {
        return Ok((0, None));
    }
    let n = conflicts.len();
    let path = save(root, &Conflicts { file: file.to_owned(), device: name.to_owned(), at: at.to_owned(), by: Some(id.to_owned()), asked_in: None, conflicts })?;
    Ok((n, Some(path)))
}

/// The removal of each of `items` from a note's document `doc`, as a
/// suggestion of its own (a move's removal, `move_content` on the pod and
/// through `todayd-mcp`; the developer's split, 2026-11-09: a checklist's
/// removals came as one suggestion, the list being one paragraph, so one
/// item couldn't be kept): each takes the item and the line break before it
/// (after it, for the document's first line). One not found in `doc` is
/// left out.
pub fn removals(doc: &str, items: &[crate::notes::Piece]) -> Vec<Conflict> {
    let mut conflicts = Vec::new();
    for item in items {
        // Found from the heading it is under (`locate`, as the editor
        // places it): of two copies, its own section's.
        let block = item.heading().to_owned();
        let Some(at) = locate(doc, &block, &item.text) else { continue };
        let kept = if at == 0 { format!("{}\n", item.text) } else { format!("\n{}", item.text) };
        if locate(doc, &block, &kept).is_none() {
            continue;
        }
        conflicts.push(Conflict { block, base: kept.clone(), kept, other: String::new() });
    }
    conflicts
}

/// The conflicts waiting for the journal file `file`: each with the path
/// of the conflicts file it is in, oldest first. Files that can't be read
/// or parsed are left out.
pub fn pending(root: &std::path::Path, file: &str) -> std::io::Result<Vec<(String, Conflicts)>> {
    let dir = root.join(CONFLICTS);
    let mut found = Vec::new();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(found),
        Err(e) => return Err(e),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.starts_with('.') {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
        if let Ok(conflicts) = serde_json::from_str::<Conflicts>(&text)
            && conflicts.file == file
        {
            found.push((format!("{CONFLICTS}/{name}"), conflicts));
        }
    }
    found.sort_by(|(a, x), (b, y)| (&x.at, a).cmp(&(&y.at, b)));
    Ok(found)
}

/// Takes `conflict` out of the conflicts file `path` (accepted or
/// rejected), deleting the file with its last one. Nothing if it is no
/// longer there (resolved on another device).
pub fn resolve(root: &std::path::Path, path: &str, conflict: &Conflict) -> std::io::Result<()> {
    let name = path.strip_prefix(CONFLICTS).and_then(|n| n.strip_prefix('/'));
    if name.is_none_or(|n| n.is_empty() || n.contains(['/', '\\']) || n.starts_with('.') || !n.ends_with(".json")) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("Not a conflicts file: {path}")));
    }
    let full = root.join(path);
    let text = match std::fs::read_to_string(&full) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut conflicts: Conflicts = serde_json::from_str(&text).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{path}: {e}")))?;
    let Some(at) = conflicts.conflicts.iter().position(|c| c == conflict) else {
        return Ok(());
    };
    conflicts.conflicts.remove(at);
    if conflicts.conflicts.is_empty() {
        std::fs::remove_file(&full)
    } else {
        let json = serde_json::to_vec_pretty(&conflicts).map_err(std::io::Error::other)?;
        crate::journal::atomic_write(&full, &json)
    }
}

/// Whether `path`'s versions can be merged as text: markdown (days and
/// templates). Other files are taken whole.
pub fn can_merge(path: &str) -> bool {
    path.ends_with(".md") && !path.starts_with(CONFLICTS)
}

/// Merges `kept` and `other`, both changed from `base`. `path` says how: a
/// day file (`YYYY-MM-DD.md` in the journal's root) block by block.
pub fn merge(path: &str, base: &str, kept: &str, other: &str) -> Merged {
    match day_of(path) {
        Some(day) => merge_day(day, base, kept, other),
        // A reminder list reminder by reminder; only the lines before
        // its first reminder can conflict.
        None if crate::reminders::list_name(path).is_some() => {
            let mut conflicts = Vec::new();
            let text = crate::reminders::merge(base, kept, other, |b, k, o| merge_lines(b, k, o, "", &mut conflicts));
            Merged { text, conflicts }
        }
        // A note's threads post by post, as a day: its markers carry
        // their dates, so it needs none of its own.
        None if crate::notes::threads_of(path).is_some() => merge_day("", base, kept, other),
        // A memory file memory by memory, as a list.
        None if crate::memory::file_of(path).is_some() => {
            let mut conflicts = Vec::new();
            let text = crate::memory::merge(base, kept, other, |b, k, o| merge_lines(b, k, o, "", &mut conflicts));
            Merged { text, conflicts }
        }
        // A week's plan line by line; one made on two devices before
        // either synced started on both from a new plan, not from nothing.
        None if crate::plans::week_of(path).is_some() => {
            let started = match crate::plans::week_of(path).and_then(|week| week.parse().ok()) {
                Some(first) if base.is_empty() => crate::plans::skeleton(first),
                _ => base.to_owned(),
            };
            let mut conflicts = Vec::new();
            let text = merge_lines(&started, kept, other, "", &mut conflicts);
            Merged { text, conflicts }
        }
        None => {
            // The top index made on two devices before either synced: both
            // started from a new index, not from nothing, so its front
            // matter isn't taken as a line each of them added.
            let started = crate::indexes::new_file() + "\n";
            let base = if base.is_empty() && crate::notes::name_of(path) == Some(crate::indexes::TOP) && kept.starts_with(&started) && other.starts_with(&started) { &started } else { base };
            // A note's times, written by each side on its own day: the
            // later update and the earlier making, not a conflict.
            let (kept, other) = if crate::notes::name_of(path).is_some() { crate::notes::merge_times(kept, other) } else { (kept.to_owned(), other.to_owned()) };
            let mut conflicts = Vec::new();
            let text = merge_lines(base, &kept, &other, "", &mut conflicts);
            Merged { text, conflicts }
        }
    }
}

/// Whether `path` is a day file, which merges by entries and sections even
/// without a base: a day both devices created before either synced.
pub fn is_day(path: &str) -> bool {
    day_of(path).is_some()
}

/// Whether `path` merges even without a base, as from an empty file: a
/// day, a reminder list both devices made before either synced (the
/// default list, made by every device), a memory file, or the top index.
pub fn merges_without_base(path: &str) -> bool {
    is_day(path) || crate::reminders::list_name(path).is_some() || crate::memory::file_of(path).is_some() || crate::notes::threads_of(path).is_some()
        // The top index, written by each device with its first row (indexes.rs).
        || crate::notes::name_of(path) == Some(crate::indexes::TOP)
        // A week's plan, which each device starts from the same new plan (plans.rs).
        || crate::plans::week_of(path).is_some()
}

/// The date a day file is named after.
fn day_of(path: &str) -> Option<&str> {
    let day = path.strip_suffix(".md")?;
    (day.len() == 10 && !day.contains('/') && daylog::is_date(day)).then_some(day)
}

fn merge_lines(base: &str, kept: &str, other: &str, block: &str, conflicts: &mut Vec<Conflict>) -> String {
    if kept == other || other == base {
        return kept.to_owned();
    }
    if kept == base {
        return other.to_owned();
    }
    // A last line without a line break would differ from the same line
    // with lines added after it: merged with one, taken off again after.
    let open = |t: &str| !t.is_empty() && !t.ends_with('\n');
    if open(base) || open(kept) || open(other) {
        let close = |t: &str| if open(t) { format!("{t}\n") } else { t.to_owned() };
        let mut text = merge_lines(&close(base), &close(kept), &close(other), block, conflicts);
        if open(kept) && open(other) {
            text.pop();
        }
        return text;
    }
    let merge = TextMerge::from_lines(base, kept, other);
    let (b_lines, k_lines, o_lines) = (lines(base), lines(kept), lines(other));
    let mut text = String::with_capacity(kept.len().max(other.len()));
    for region in merge.regions() {
        let (b, k, o) = (&b_lines[region.base_range()], &k_lines[region.ours_range()], &o_lines[region.theirs_range()]);
        match region.resolution() {
            MergeResolution::Unchanged => push(&mut text, b),
            MergeResolution::Theirs => push(&mut text, o),
            MergeResolution::Conflict => {
                if let Some((before, after)) = added(b, o) {
                    push(&mut text, before);
                    push(&mut text, k);
                    push(&mut text, after);
                } else if let Some((before, after)) = added(b, k) {
                    push(&mut text, before);
                    push(&mut text, o);
                    push(&mut text, after);
                } else if b.is_empty() {
                    push(&mut text, k);
                    push(&mut text, o);
                } else if k.is_empty() {
                    push(&mut text, o);
                } else if o.is_empty() {
                    push(&mut text, k);
                } else if b.len() == k.len() && b.len() == o.len() {
                    // Changed line for line: lines next to each other, each
                    // changed on one side, are no conflict.
                    for ((b, k), o) in b.iter().zip(k).zip(o) {
                        let line = if k == b { o } else { k };
                        text.push_str(line);
                        if k != b && o != b && k != o {
                            conflicts.push(Conflict { block: block.trim_end().to_owned(), base: (*b).into(), kept: (*k).into(), other: (*o).into() });
                        }
                    }
                } else {
                    push(&mut text, k);
                    conflicts.push(Conflict { block: block.trim_end().to_owned(), base: b.concat(), kept: k.concat(), other: o.concat() });
                }
            }
            // Ours, or the same change on both sides.
            _ => push(&mut text, k),
        }
    }
    text
}

/// Pushes `lines`, first closing a last line left without a line break
/// (the end of one side's text, followed by the other side's lines).
fn push(text: &mut String, lines: &[&str]) {
    if lines.is_empty() {
        return;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    lines.iter().for_each(|line| text.push_str(line));
}

/// If `changed` is `base` with lines added only before and after it, those
/// lines.
fn added<'a, 'b>(base: &[&str], changed: &'b [&'a str]) -> Option<(&'b [&'a str], &'b [&'a str])> {
    if base.is_empty() || changed.len() <= base.len() {
        return None;
    }
    (0..=changed.len() - base.len())
        .find(|&at| changed[at..at + base.len()] == *base)
        .map(|at| (&changed[..at], &changed[at + base.len()..]))
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn merge_day(day: &str, base: &str, kept: &str, other: &str) -> Merged {
    let (b, k, o) = (DayLog::parse(base), DayLog::parse(kept), DayLog::parse(other));
    let mut conflicts = Vec::new();
    let mut text = merge_lines(&b.preamble, &k.preamble, &o.preamble, "", &mut conflicts);

    // Sections by id, in `kept`'s order; one new on the other side goes
    // after the section it follows there.
    let section = |log: &DayLog, id: &str| log.sections.iter().find(|s| s.fields.id == id).map(section_text);
    let mut ids: Vec<&str> = k.sections.iter().map(|s| s.fields.id.as_str()).collect();
    for (i, s) in o.sections.iter().enumerate() {
        if !ids.contains(&s.fields.id.as_str()) {
            let after = o.sections[..i].iter().rev().find_map(|p| ids.iter().position(|id| *id == p.fields.id));
            ids.insert(after.map_or(0, |at| at + 1), &s.fields.id);
        }
    }
    let mut blocks = String::new();
    for id in ids {
        let (bs, ks, os) = (section(&b, id), section(&k, id), section(&o, id));
        if let Some(block) = merge_block(bs.as_deref(), ks.as_deref(), os.as_deref(), &mut conflicts, merge_section_marker) {
            push_block(&mut blocks, &block);
        }
    }

    // Entries by the time they were created (and which of that minute's
    // entries they are), in `kept`'s order; one new on the other side goes
    // before the first entry created after it.
    let (bk, kk, ok) = (entry_keys(&b, day), entry_keys(&k, day), entry_keys(&o, day));
    for key in &in_order(&kk, &ok) {
        let (be, ke, oe) = (find_entry(&b, &bk, key), find_entry(&k, &kk, key), find_entry(&o, &ok, key));
        let (bt, kt, ot) = (be.map(entry_text), ke.map(entry_text), oe.map(entry_text));
        match (be, ke, oe) {
            // Written on both sides in the same minute: two entries.
            (None, Some(_), Some(_)) if kt != ot => {
                push_block(&mut blocks, kt.as_deref().unwrap_or_default());
                push_block(&mut blocks, ot.as_deref().unwrap_or_default());
            }
            (Some(be), Some(ke), Some(oe)) if kt != ot && ot != bt && kt != bt => {
                push_block(&mut blocks, &merge_thread(day, be, ke, oe, &mut conflicts));
            }
            _ => {
                if let Some(block) = merge_block(bt.as_deref(), kt.as_deref(), ot.as_deref(), &mut conflicts, merge_entry_marker) {
                    push_block(&mut blocks, &block);
                }
            }
        }
    }
    if !blocks.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&blocks);
    }
    Merged { text, conflicts }
}

/// Appends a block, first closing a last line left without a line break.
fn push_block(text: &mut String, block: &str) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(block);
}

fn section_text(s: &Section) -> String {
    format!("{}{}", s.marker, s.body)
}

/// An entry with its replies: a thread merges by line as one block.
fn entry_text(e: &Entry) -> String {
    format!("{}{}", e.marker, e.text())
}

/// An entry's (or a reply's) place in the day (its created time, with its
/// date), who wrote it (`requests::author`), and which of that writer's
/// posts of that minute it is. The writer is part of it since 2026-11-13:
/// the agent's answer goes in before a reply of mine still being typed
/// (`insert_reply_after`), and in the same minute it took that reply's
/// place in the count, so the two merged as one post: my words inside the
/// answer, or the answer held against them as a conflict.
type Key = ((String, String), Option<String>, usize);

fn entry_keys(log: &DayLog, day: &str) -> Vec<Key> {
    keys(log.entries.iter().map(|e| (e.created.as_str(), e.rest.as_str())), day)
}

/// The keys of posts given as (created, the rest of the marker).
fn keys<'a>(posts: impl Iterator<Item = (&'a str, &'a str)>, day: &str) -> Vec<Key> {
    let mut keys: Vec<Key> = Vec::new();
    for (created, rest) in posts {
        let (at, by) = (when(created, day), crate::requests::author(rest).map(str::to_owned));
        let nth = keys.iter().filter(|(k, b, _)| *k == at && *b == by).count();
        keys.push((at, by, nth));
    }
    keys
}

fn find_entry<'a>(log: &'a DayLog, keys: &[Key], key: &Key) -> Option<&'a Entry> {
    keys.iter().position(|k| k == key).map(|i| &log.entries[i])
}

/// `kept`'s keys in its order, each new one of `other`'s before the first
/// created after it.
fn in_order(kept: &[Key], other: &[Key]) -> Vec<Key> {
    let mut order: Vec<Key> = kept.to_vec();
    for key in other {
        if !order.contains(key) {
            let at = order.iter().position(|k| k.0 > key.0).unwrap_or(order.len());
            order.insert(at, key.clone());
        }
    }
    order
}

/// An entry changed on both sides: its own text and each reply merged as
/// blocks of their own, replies by the time they were created, as entries
/// are. So replies written on both devices are all kept in time order, and
/// an edit to one reply never meets an edit to another or to the entry.
/// The blank lines at the thread's end (before the next entry) stay there.
fn merge_thread(day: &str, base: &Entry, kept: &Entry, other: &Entry, conflicts: &mut Vec<Conflict>) -> String {
    let (b, k, o) = (Thread::of(base), Thread::of(kept), Thread::of(other));
    let mut text = merge_block(Some(&b.head), Some(&k.head), Some(&o.head), conflicts, merge_entry_marker).unwrap_or_default();
    let reply_keys = |e: &Entry| keys(e.replies.iter().map(|r| (r.created.as_str(), r.rest.as_str())), day);
    let (bk, kk, ok) = (reply_keys(base), reply_keys(kept), reply_keys(other));
    let find = |t: &Thread, keys: &[Key], key: &Key| keys.iter().position(|k| k == key).map(|i| t.replies[i].clone());
    let mut order = in_order(&kk, &ok);
    for (t, keys) in [(&k, &kk), (&o, &ok)] {
        follow_answers(&mut order, t, keys, &bk);
    }
    for key in &order {
        let (br, kr, or) = (find(&b, &bk, key), find(&k, &kk, key), find(&o, &ok, key));
        match (&br, &kr, &or) {
            (None, Some(kr), Some(or)) if kr != or => {
                push_block(&mut text, kr);
                push_block(&mut text, or);
            }
            _ => {
                if let Some(block) = merge_block(br.as_deref(), kr.as_deref(), or.as_deref(), conflicts, merge_entry_marker) {
                    push_block(&mut text, &block);
                }
            }
        }
    }
    let tail = merge_lines(&b.tail, &k.tail, &o.tail, "", conflicts);
    push_block(&mut text, &tail);
    text
}

/// Moves each agent's reply new on one side to right after the post it
/// followed there: it answers what it saw, so replies the other side wrote
/// meanwhile come after it, though created earlier (the developer,
/// 2026-11-10: a reply typed while the agent wrote its answer went before
/// the answer, then read as answered, so it could no longer be typed in or
/// reach the agent). As the pod places an answer (`insert_reply_after`).
fn follow_answers(order: &mut Vec<Key>, side: &Thread, keys: &[Key], base: &[Key]) {
    for (i, key) in keys.iter().enumerate() {
        if base.contains(key) || !is_agent_reply(&side.replies[i]) {
            continue;
        }
        let Some(at) = order.iter().position(|k| k == key) else { continue };
        let moved = order.remove(at);
        // After the post before it on its side; first if it was the first reply.
        let to = if i == 0 { 0 } else { order.iter().position(|k| *k == keys[i - 1]).map_or(at, |p| p + 1) };
        order.insert(to, moved);
    }
}

/// Whether a reply block (its marker line first) is an agent's: `by a<n>`.
fn is_agent_reply(block: &str) -> bool {
    let marker = block.lines().next().unwrap_or("");
    let mut words = marker.split_whitespace();
    while let Some(word) = words.next() {
        if word == "by" {
            return words.next().and_then(|id| id.strip_prefix('a')).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        }
    }
    false
}

/// An entry's thread as blocks: its marker and own text, its replies, and
/// the blank lines at its end.
struct Thread {
    head: String,
    replies: Vec<String>,
    tail: String,
}

impl Thread {
    fn of(e: &Entry) -> Self {
        let mut head = format!("{}{}", e.marker, e.body);
        let mut replies: Vec<String> = e.replies.iter().map(|r| format!("{}{}", r.marker, r.body)).collect();
        let last = replies.last_mut().unwrap_or(&mut head);
        let tail = last.split_off(blank_tail(last));
        Thread { head, replies, tail }
    }
}

/// Where the blank lines at the end of a block start (its length if none);
/// never inside its first line, the marker.
fn blank_tail(block: &str) -> usize {
    let mut end = block.len();
    while block[..end].ends_with('\n') {
        let start = block[..end - 1].rfind('\n').map_or(0, |i| i + 1);
        if start == 0 || !block[start..end].trim().is_empty() {
            break;
        }
        end = start;
    }
    end
}

/// A stamp (`[YYYY-MM-DD ]HH:MM`) as (date, time), on `day` if it has no
/// date of its own; compares in time order.
fn when(stamp: &str, day: &str) -> (String, String) {
    match stamp.split_once(' ') {
        Some((date, time)) => (date.to_owned(), time.to_owned()),
        None => (day.to_owned(), stamp.to_owned()),
    }
}

/// Merges one block (a section or an entry: its marker line and body) as
/// it is in each version, `None` where a version doesn't have it. A block
/// deleted on one side goes, unless the other side changed it.
fn merge_block(
    base: Option<&str>,
    kept: Option<&str>,
    other: Option<&str>,
    conflicts: &mut Vec<Conflict>,
    marker: fn(&str, &str, &str) -> String,
) -> Option<String> {
    match (base, kept, other) {
        (_, Some(k), None) | (_, None, Some(k)) if base.is_none_or(|b| b != k) => Some(k.to_owned()),
        (Some(b), Some(k), Some(o)) => {
            let (bm, bb) = split_marker(b);
            let (km, kb) = split_marker(k);
            let (om, ob) = split_marker(o);
            let marker = if km == om || om == bm {
                km.to_owned()
            } else if km == bm {
                om.to_owned()
            } else {
                marker(bm, km, om)
            };
            Some(format!("{marker}{}", merge_lines(bb, kb, ob, &marker, conflicts)))
        }
        (None, Some(k), Some(_)) => Some(k.to_owned()),
        _ => None,
    }
}

/// A block's marker line (with its line break) and the rest.
fn split_marker(block: &str) -> (&str, &str) {
    block.split_at(block.find('\n').map_or(block.len(), |i| i + 1))
}

fn eol(line: &str) -> &str {
    &line[line.trim_end_matches(['\r', '\n']).len()..]
}

/// An entry's (or a reply's) marker changed on both sides (each edited
/// it): the later edit's stamp, and `kept`'s other fields unless only the
/// other side changed them.
fn merge_entry_marker(base: &str, kept: &str, other: &str) -> String {
    let (Some(b), Some(k), Some(o)) = (daylog::marker_fields(base), daylog::marker_fields(kept), daylog::marker_fields(other)) else {
        return kept.to_owned();
    };
    let edited = match (k.1, o.1) {
        (Some(ke), Some(oe)) => Some(if when(oe, "") > when(ke, "") { oe } else { ke }),
        (ke, oe) => ke.or(oe),
    };
    let rest = if k.2 == b.2 { o.2 } else { k.2 };
    let line = if daylog::is_marker(kept) { daylog::marker_line(k.0, edited, rest) } else { daylog::reply_marker_line(k.0, edited, rest) };
    format!("{line}{}", eol(kept))
}

/// A section's marker changed on both sides: the one edited or filled
/// last, `kept`'s on a tie.
fn merge_section_marker(_base: &str, kept: &str, other: &str) -> String {
    let parse = |line: &str| DayLog::parse(line).sections.into_iter().next();
    let (Some(k), Some(o)) = (parse(kept), parse(other)) else {
        return kept.to_owned();
    };
    let last = |s: &Section| s.fields.edited.iter().chain(&s.fields.filled).map(|t| when(t, "")).max();
    if last(&o) > last(&k) { other.to_owned() } else { kept.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "2026-10-25.md";

    fn day(text: &str, base: &str, kept: &str, other: &str) -> Merged {
        let merged = merge(DAY, base, kept, other);
        assert!(text.is_empty() || merged.text == text, "got:\n{}\nwant:\n{text}", merged.text);
        merged
    }


    #[test]
    fn a_top_index_made_on_two_devices_is_one_file_with_both_rows() {
        assert!(merges_without_base("notes/index.md"));
        assert!(!merges_without_base("notes/Travel.md"));
        let (here, there) = ("---\nkind: index\n---\n\n- [Kotor trip](Kotor%20trip.md)\n", "---\nkind: index\n---\n\n- [Budget](Budget.md)\n- [Kotor trip](Kotor%20trip.md)\n");
        let merged = merge("notes/index.md", "", here, there);
        assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
        assert!(merged.text.starts_with("---\nkind: index\n---\n\n- ") && merged.text.matches("kind: index").count() == 1, "{}", merged.text);
        // Both devices' rows, one linked by both drawn once.
        let mut rows = crate::indexes::rows(&merged.text);
        rows.sort();
        assert_eq!(rows, ["Budget", "Kotor trip"]);
        assert!(crate::notes::meta(&merged.text).index);
    }

    #[test]
    fn changes_on_one_side_are_taken() {
        let base = "a\nb\nc\n";
        assert_eq!(merge("x.md", base, base, "a\nB\nc\n").text, "a\nB\nc\n");
        assert_eq!(merge("x.md", base, "A\nb\nc\n", base).text, "A\nb\nc\n");
        assert_eq!(merge("x.md", base, "A\nb\nc\n", "a\nb\nC\n").text, "A\nb\nC\n");
    }

    #[test]
    fn lines_added_at_one_place_are_both_kept() {
        let merged = merge("x.md", "a\n", "a\nmine\n", "a\ntheirs\n");
        assert_eq!(merged.text, "a\nmine\ntheirs\n");
        assert!(merged.conflicts.is_empty());
        // Without a last line break.
        assert_eq!(merge("x.md", "a", "a\nmine", "a\ntheirs").text, "a\nmine\ntheirs");
    }

    #[test]
    fn a_change_beats_a_deletion() {
        let merged = merge("x.md", "a\nb\nc\n", "a\nc\n", "a\nB\nc\n");
        assert_eq!(merged.text, "a\nB\nc\n");
        assert!(merged.conflicts.is_empty());
    }

    #[test]
    fn lines_both_changed_are_a_conflict() {
        let merged = merge("x.md", "a\nb\nc\n", "a\nkept\nc\n", "a\nother\nc\n");
        assert_eq!(merged.text, "a\nkept\nc\n");
        assert_eq!(merged.conflicts, [Conflict { block: String::new(), base: "b\n".into(), kept: "kept\n".into(), other: "other\n".into() }]);
    }

    #[test]
    fn entries_written_on_both_devices_are_all_kept_in_time_order() {
        let base = "<!-- entry 09:00 -->\nmorning\n";
        let kept = "<!-- entry 09:00 -->\nmorning\n<!-- entry 10:00 -->\ndesktop\n<!-- entry 12:00 -->\ndesktop again\n";
        let other = "<!-- entry 09:00 -->\nmorning\n<!-- entry 11:00 -->\nlaptop\n";
        let merged = day(
            "<!-- entry 09:00 -->\nmorning\n<!-- entry 10:00 -->\ndesktop\n<!-- entry 11:00 -->\nlaptop\n<!-- entry 12:00 -->\ndesktop again\n",
            base,
            kept,
            other,
        );
        assert!(merged.conflicts.is_empty());
    }

    #[test]
    fn entries_of_the_same_minute_are_both_kept() {
        let base = "";
        let merged = day("<!-- entry 10:00 -->\nhere\n<!-- entry 10:00 -->\nthere\n", base, "<!-- entry 10:00 -->\nhere\n", "<!-- entry 10:00 -->\nthere\n");
        assert!(merged.conflicts.is_empty());
    }

    #[test]
    fn edits_to_different_entries_meet_no_conflict() {
        let base = "<!-- entry 09:00 -->\none\n<!-- entry 10:00 -->\ntwo\n";
        let kept = "<!-- entry 09:00 edited 11:00 -->\none, edited here\n<!-- entry 10:00 -->\ntwo\n";
        let other = "<!-- entry 09:00 -->\none\n<!-- entry 10:00 edited 11:05 -->\ntwo, edited there\n";
        day(
            "<!-- entry 09:00 edited 11:00 -->\none, edited here\n<!-- entry 10:00 edited 11:05 -->\ntwo, edited there\n",
            base,
            kept,
            other,
        );
    }

    #[test]
    fn one_entry_edited_on_both_sides_takes_the_later_stamp() {
        let base = "<!-- entry 09:00 -->\nfirst line\nsecond line\n";
        let kept = "<!-- entry 09:00 edited 11:00 -->\nfirst line, here\nsecond line\n";
        let other = "<!-- entry 09:00 edited 11:05 -->\nfirst line\nsecond line, there\n";
        day("<!-- entry 09:00 edited 11:05 -->\nfirst line, here\nsecond line, there\n", base, kept, other);
        // The same line: a conflict, `kept`'s line in the text.
        let other = "<!-- entry 09:00 edited 11:05 -->\nfirst line, there\nsecond line\n";
        let merged = day("<!-- entry 09:00 edited 11:05 -->\nfirst line, here\nsecond line\n", base, kept, other);
        assert_eq!(
            merged.conflicts,
            [Conflict {
                block: "<!-- entry 09:00 edited 11:05 -->".into(),
                base: "first line\n".into(),
                kept: "first line, here\n".into(),
                other: "first line, there\n".into(),
            }]
        );
    }

    #[test]
    fn replies_written_on_both_devices_are_all_kept_in_time_order() {
        let base = "<!-- entry 09:00 -->\nq\n<!-- entry 10:00 -->\nnext\n";
        let mine = "<!-- entry 09:00 -->\nq\n<!-- reply 09:10 -->\nhere\n<!-- entry 10:00 -->\nnext\n";
        let theirs = "<!-- entry 09:00 -->\nq\n<!-- reply 09:20 -->\nthere\n<!-- entry 10:00 -->\nnext\n";
        let want = "<!-- entry 09:00 -->\nq\n<!-- reply 09:10 -->\nhere\n<!-- reply 09:20 -->\nthere\n<!-- entry 10:00 -->\nnext\n";
        assert!(day(want, base, mine, theirs).conflicts.is_empty());
        assert!(day(want, base, theirs, mine).conflicts.is_empty());
    }

    #[test]
    fn blank_lines_after_a_thread_stay_at_its_end() {
        let base = "<!-- entry 09:00 -->\nq\n\n<!-- entry 10:00 -->\nnext\n";
        let kept = "<!-- entry 09:00 -->\nq\n<!-- reply 09:10 -->\nhere\n\n<!-- entry 10:00 -->\nnext\n";
        let other = "<!-- entry 09:00 -->\nq\n<!-- reply 09:20 -->\nthere\n\n<!-- entry 10:00 -->\nnext\n";
        day("<!-- entry 09:00 -->\nq\n<!-- reply 09:10 -->\nhere\n<!-- reply 09:20 -->\nthere\n\n<!-- entry 10:00 -->\nnext\n", base, kept, other);
    }

    #[test]
    fn a_deleted_reply_goes_unless_changed() {
        let base = "<!-- entry 09:00 -->\nq\n<!-- reply 09:10 -->\none\n<!-- reply 09:20 -->\ntwo\n";
        let kept = "<!-- entry 09:00 -->\nq\n<!-- reply 09:20 -->\ntwo\n<!-- reply 11:00 -->\nthree\n";
        let other = "<!-- entry 09:00 edited 11:05 -->\nq, edited\n<!-- reply 09:10 -->\none\n<!-- reply 09:20 -->\ntwo\n";
        day("<!-- entry 09:00 edited 11:05 -->\nq, edited\n<!-- reply 09:20 -->\ntwo\n<!-- reply 11:00 -->\nthree\n", base, kept, other);
    }

    #[test]
    fn a_reply_and_an_edit_to_its_thread_meet_no_conflict() {
        let base = "<!-- entry 09:00 -->\nq\n<!-- reply 09:10 -->\nhere\n";
        let kept = "<!-- entry 09:00 edited 11:00 -->\nq, edited\n<!-- reply 09:10 -->\nhere\n";
        let other = "<!-- entry 09:00 -->\nq\n<!-- reply 09:10 edited 11:05 -->\nhere, edited\n<!-- reply 11:06 -->\nmore\n";
        let merged = day(
            "<!-- entry 09:00 edited 11:00 -->\nq, edited\n<!-- reply 09:10 edited 11:05 -->\nhere, edited\n<!-- reply 11:06 -->\nmore\n",
            base,
            kept,
            other,
        );
        assert!(merged.conflicts.is_empty());
    }

    #[test]
    fn an_answer_goes_before_a_reply_written_while_it_was_written() {
        // Asked at 09:00; replied at 09:01 while the agent wrote its answer,
        // which the pod put in at 09:02. Either side kept, the answer
        // follows the question and my reply stays last.
        let base = "<!-- entry 09:00 sent -->\n// q?\n";
        let mine = "<!-- entry 09:00 sent -->\n// q?\n<!-- reply 09:01 -->\nand also\n";
        let pods = "<!-- entry 09:00 sent -->\n// q?\n<!-- reply 09:02 by a1 \"Salai\" -->\nA.\n";
        let want = "<!-- entry 09:00 sent -->\n// q?\n<!-- reply 09:02 by a1 \"Salai\" -->\nA.\n<!-- reply 09:01 -->\nand also\n";
        day(want, base, mine, pods);
        day(want, base, pods, mine);
        // After a reply of mine: the answer follows that one.
        let base = "<!-- entry 09:00 -->\nx\n<!-- reply 09:05 sent -->\n// q?\n";
        let mine = format!("{base}<!-- reply 09:06 -->\nmore\n");
        let pods = format!("{base}<!-- reply 09:07 by a1 -->\nA.\n");
        day(&format!("{base}<!-- reply 09:07 by a1 -->\nA.\n<!-- reply 09:06 -->\nmore\n"), base, &mine, &pods);
        // Someone else's reply is no answer: time order.
        let theirs = format!("{base}<!-- reply 09:07 by p2 -->\nhi\n");
        day(&format!("{base}<!-- reply 09:06 -->\nmore\n<!-- reply 09:07 by p2 -->\nhi\n"), base, &mine, &theirs);
    }

    #[test]
    fn an_answer_and_my_reply_of_the_same_minute_stay_two_posts() {
        // A link sent at 10:12 and a reply started under it in that minute
        // (saved with its first letters); the pod put the link's summary in
        // before it, in that minute too, while I typed on (the developer,
        // 2026-11-13: my words ended up inside the agent's reply).
        let entry = "<!-- entry 10:12 sent -->
https://example.com/post
";
        let base = format!("{entry}<!-- reply 10:12 -->
fa
");
        let pods = format!("{entry}<!-- reply 10:12 by a1 \"Merry\" new -->\nA summary.\n<!-- reply 10:12 -->\nfa\n");
        let mine = format!("{entry}<!-- reply 10:12 -->
fastest model on
");
        let want = format!("{entry}<!-- reply 10:12 by a1 \"Merry\" new -->\nA summary.\n<!-- reply 10:12 -->\nfastest model on\n");
        assert!(day(&want, &base, &pods, &mine).conflicts.is_empty());
        assert!(day(&want, &base, &mine, &pods).conflicts.is_empty());
        // The reply still empty when the answer came.
        let base = format!("{entry}<!-- reply 10:12 -->
");
        let pods = format!("{entry}<!-- reply 10:12 by a1 -->
A summary.
<!-- reply 10:12 -->
");
        let want = format!("{entry}<!-- reply 10:12 by a1 -->
A summary.
<!-- reply 10:12 -->
fastest model on
");
        assert!(day(&want, &base, &pods, &mine).conflicts.is_empty());
        assert!(day(&want, &base, &mine, &pods).conflicts.is_empty());
        // An entry of the agent's and one of mine in a minute, the same way.
        let base = "<!-- entry 09:00 -->
mi
";
        let pods = "<!-- entry 09:00 by a1 reminder -->
Reminder: x
<!-- entry 09:00 -->
mi
";
        let mine = "<!-- entry 09:00 -->
mine, longer
";
        assert!(day("<!-- entry 09:00 by a1 reminder -->
Reminder: x
<!-- entry 09:00 -->
mine, longer
", base, pods, mine).conflicts.is_empty());
    }

    #[test]
    fn a_deleted_entry_goes_unless_changed() {
        let base = "<!-- entry 09:00 -->\none\n<!-- entry 10:00 -->\ntwo\n";
        // Deleted on the other side (merged into the first, say), untouched here.
        day("<!-- entry 09:00 -->\none\ntwo\n", base, base, "<!-- entry 09:00 -->\none\ntwo\n");
        // Deleted here, but changed there: the change stays.
        day(
            "<!-- entry 09:00 -->\none\n<!-- entry 10:00 edited 10:30 -->\ntwo, more\n",
            base,
            "<!-- entry 09:00 -->\none\n",
            "<!-- entry 09:00 -->\none\n<!-- entry 10:00 edited 10:30 -->\ntwo, more\n",
        );
    }

    #[test]
    fn a_run_finished_on_the_pod_and_in_an_editor_is_written_once() {
        // The pod wrote its run's result into the day while a device's
        // editor applied the same result from the run's events (SYNC-6).
        let base = "<!-- section todo plugin=plan pending -->\n## Todo\n<!-- entry 09:00 -->\nhi\n";
        let kept = "<!-- section todo plugin=plan filled 09:01 -->\n## Todo\n- [ ] a\n- [ ] b\n<!-- entry 09:00 -->\nhi\n";
        let other = "<!-- section todo plugin=plan filled 09:02 -->\n## Todo\n- [ ] a\n- [ ] b\n<!-- entry 09:00 -->\nhi\n";
        let merged = day("", base, kept, other);
        assert!(merged.conflicts.is_empty());
        assert_eq!(merged.text.matches("- [ ] a").count(), 1, "{}", merged.text);
        assert_eq!(merge("x.md", "a\n", "a\nsame\n", "a\nsame\n").text, "a\nsame\n");
    }

    #[test]
    fn sections_merge_by_id() {
        let base = "<!-- section todo -->\n## Todo\n- [ ] a\n<!-- section markets plugin=stocks filled 07:00 -->\n## Markets\nold\n<!-- entry 09:00 -->\nhi\n";
        let kept = "<!-- section todo -->\n## Todo\n- [x] a\n<!-- section markets plugin=stocks filled 07:00 -->\n## Markets\nold\n<!-- entry 09:00 -->\nhi\n";
        let other = "<!-- section todo -->\n## Todo\n- [ ] a\n<!-- section markets plugin=stocks filled 07:05 -->\n## Markets\nnew\n<!-- section notes -->\n## Notes\n<!-- entry 09:00 -->\nhi\n";
        day(
            "<!-- section todo -->\n## Todo\n- [x] a\n<!-- section markets plugin=stocks filled 07:05 -->\n## Markets\nnew\n<!-- section notes -->\n## Notes\n<!-- entry 09:00 -->\nhi\n",
            base,
            kept,
            other,
        );
    }

    #[test]
    fn a_day_created_on_both_devices_has_its_sections_once() {
        let kept = "<!-- section todo -->\n## Todo\n<!-- entry 09:00 -->\nhere\n";
        let other = "<!-- section todo -->\n## Todo\n<!-- entry 09:02 -->\nthere\n";
        day("<!-- section todo -->\n## Todo\n<!-- entry 09:00 -->\nhere\n<!-- entry 09:02 -->\nthere\n", "", kept, other);
    }

    #[test]
    fn entries_after_midnight_sort_after_the_day() {
        let base = "<!-- entry 23:00 -->\nlate\n";
        let kept = "<!-- entry 23:00 -->\nlate\n<!-- entry 2026-10-26 00:30 -->\nlater\n";
        let other = "<!-- entry 23:00 -->\nlate\n<!-- entry 23:30 -->\nin between\n";
        day("<!-- entry 23:00 -->\nlate\n<!-- entry 23:30 -->\nin between\n<!-- entry 2026-10-26 00:30 -->\nlater\n", base, kept, other);
    }

    #[test]
    fn conflicts_are_kept_listed_and_resolved_one_by_one() {
        let root = tempfile::TempDir::new().unwrap();
        let one = |kept: &str| Conflict { block: String::new(), base: "b\n".into(), kept: kept.into(), other: "o\n".into() };
        let conflicts = Conflicts { file: DAY.into(), device: "laptop".into(), at: "2026-10-25T10:15:03Z".into(), by: None, asked_in: None, conflicts: vec![one("a\n"), one("c\n")] };
        let path = save(root.path(), &conflicts).unwrap();
        assert_eq!(path, ".todayd/conflicts/20261025T101503-laptop.json");
        // The same second and device: another name.
        let other_day = Conflicts { file: "2026-10-24.md".into(), ..conflicts.clone() };
        assert_eq!(save(root.path(), &other_day).unwrap(), ".todayd/conflicts/20261025T101503-laptop-1.json");
        assert_eq!(pending(root.path(), DAY).unwrap(), [(path.clone(), conflicts)]);

        resolve(root.path(), &path, &one("a\n")).unwrap();
        assert_eq!(pending(root.path(), DAY).unwrap()[0].1.conflicts, [one("c\n")]);
        // Already resolved elsewhere: nothing to do.
        resolve(root.path(), &path, &one("a\n")).unwrap();
        resolve(root.path(), &path, &one("c\n")).unwrap();
        assert!(!root.path().join(&path).exists());
        assert!(pending(root.path(), DAY).unwrap().is_empty());
        assert!(resolve(root.path(), "2026-10-25.md", &one("a\n")).is_err());
        assert!(resolve(root.path(), ".todayd/conflicts/../../x.json", &one("a\n")).is_err());
    }

    #[test]
    fn crlf_and_files_without_entries() {
        day("free text, more\r\n", "free text\r\n", "free text, more\r\n", "free text\r\n");
        let base = "<!-- entry 09:00 -->\r\na\r\n";
        day(
            "<!-- entry 09:00 edited 10:05 -->\r\nb\r\nc\r\n",
            base,
            "<!-- entry 09:00 edited 10:00 -->\r\nb\r\na\r\n",
            "<!-- entry 09:00 edited 10:05 -->\r\nc\r\n",
        );
    }

    #[test]
    fn text_is_located_from_its_entry_or_section_then_anywhere() {
        let day = "<!-- section notes -->\n## Notes\nsame\n<!-- entry 09:00 -->\nsame\n<!-- entry 10:00 edited 10:05 -->\nsame\nonly here\n";
        let second = day.find("<!-- entry 09:00").unwrap() + "<!-- entry 09:00 -->\n".len();
        assert_eq!(locate(day, "<!-- entry 09:00 -->", "same\n"), Some(second));
        let third = day.rfind("same\n").unwrap();
        // Found by its creation time, whatever its edit stamp now.
        assert_eq!(locate(day, "<!-- entry 10:00 -->", "same\n"), Some(third));
        assert_eq!(locate(day, "<!-- section notes color=blue -->", "same\n"), Some(day.find("same").unwrap()));
        assert_eq!(locate(day, "<!-- entry 11:00 -->", "same\n"), Some(day.find("same").unwrap()));
        assert_eq!(locate(day, "<!-- entry 10:00 -->", "gone"), None);
        assert_eq!(locate(day, "", ""), None);
        // In a note: from its heading line, then anywhere.
        let note = "## Priya\n\n**Things to do next week**\n\n## Diego\n\n**Things to do next week**\n";
        let diego = note.rfind("\n**Things to do").unwrap();
        assert_eq!(locate(note, "## Diego", "\n**Things to do next week**"), Some(diego));
        assert_eq!(locate(note, "## Priya", "\n**Things to do next week**"), note.find("\n**Things to do"));
        assert_eq!(locate(note, "## Robin", "\n**Things to do next week**"), note.find("\n**Things to do"));
    }

    #[test]
    fn changes_paragraph_by_paragraph_anchored_where_they_only_add() {
        let old = "## Stay\n\nA resort.\n\n## Plan\n\nFlights first.\n";
        assert!(hunks(old, old).is_empty());
        assert_eq!(hunks(old, "## Stay\n\nA resort near Perast.\n\n## Plan\n\nFlights first.\n"), [("A resort.".to_owned(), "A resort near Perast.".to_owned())]);
        assert_eq!(hunks(old, "## Stay\n\nA resort.\n\n## Trains\n\nBus pass.\n\n## Plan\n\nFlights first.\n"), [("A resort.".to_owned(), "A resort.\n\n## Trains\n\nBus pass.".to_owned())]);
        assert_eq!(hunks(old, "Intro.\n\n## Stay\n\nA resort.\n\n## Plan\n\nFlights first.\n"), [("## Stay".to_owned(), "Intro.\n\n## Stay".to_owned())]);
        assert_eq!(hunks(old, "## Stay\n\nA resort.\n\n## Plan\n"), [("Flights first.".to_owned(), String::new())]);
        // Pasted text, two or three blank lines between its paragraphs: the old text is the note's own, so it is found there.
        let pasted = "One\nmemo\n\n\n\nTwo\n\n\nThree\n\n\n\nFour\n";
        assert_eq!(hunks(pasted, "One\nmemo\n\n- Two\n- Three\n\nFour\n"), [("Two\n\n\nThree".to_owned(), "- Two\n- Three".to_owned())]);
        let all = hunks(pasted, "## List\n\n- One\n- Two\n- Three\n- Four\n");
        assert_eq!(all, [("One\nmemo\n\n\n\nTwo\n\n\nThree\n\n\n\nFour".to_owned(), "## List\n\n- One\n- Two\n- Three\n- Four".to_owned())]);
        assert!(pasted.contains(&all[0].0));
    }

    #[test]
    fn a_moves_removals_are_one_an_item_each_found_under_its_heading() {
        let doc = "- First of all\n\n## Hall\n\n- Paint it\n- A lamp\n\n## Stairs\n\n- Paint it\n";
        let all = crate::notes::pieces(doc);
        let made = removals(doc, &[all[0].clone(), all[3].clone()]);
        // The document's first line with the break after it, any other with the one before.
        assert_eq!(made.iter().map(|c| (c.block.as_str(), c.kept.as_str(), c.other.as_str())).collect::<Vec<_>>(), [("", "- First of all\n", ""), ("## Stairs", "\n- Paint it", "")]);
        assert!(made.iter().all(|c| c.base == c.kept));
        // Of two copies, its own section's.
        assert_eq!(locate(doc, &made[1].block, &made[1].kept), doc.rfind("\n- Paint it"));
        // One that isn't in the document is left out.
        let other = crate::notes::pieces("- Not here\n");
        assert!(removals(doc, &other).is_empty());
    }

    #[test]
    fn a_drafted_change_waits_beside_the_file_and_is_resolved_one_by_one() {
        let dir = tempfile::tempdir().unwrap();
        let old = "## Stay\n\nA resort.\n\n## Plan\n\nFlights first.\n";
        assert_eq!(drafted(dir.path(), "notes/trip.md", "a1", "Otis", "2026-03-04T09:10:00Z", old, old).unwrap(), (0, None));
        assert!(!dir.path().join(CONFLICTS).exists());
        let (n, path) = drafted(dir.path(), "notes/trip.md", "a1", "Otis", "2026-03-04T09:10:00Z", old, "## Stay\n\nA resort near the bay.\n\n## Plan\n\nTrains first.\n").unwrap();
        assert_eq!((n, path.as_deref()), (2, Some(".todayd/conflicts/20260304T091000-otis.json")));
        let waiting = pending(dir.path(), "notes/trip.md").unwrap();
        assert_eq!(waiting.len(), 1);
        let (path, file) = &waiting[0];
        assert_eq!((file.by.as_deref(), file.device.as_str()), (Some("a1"), "Otis"));
        assert_eq!(file.conflicts, [Conflict { block: String::new(), base: "A resort.".into(), kept: "A resort.".into(), other: "A resort near the bay.".into() }, Conflict { block: String::new(), base: "Flights first.".into(), kept: "Flights first.".into(), other: "Trains first.".into() }]);
        // Approved or rejected, each leaves the file; the last takes the file with it.
        resolve(dir.path(), path, &file.conflicts[0]).unwrap();
        assert_eq!(pending(dir.path(), "notes/trip.md").unwrap()[0].1.conflicts.len(), 1);
        resolve(dir.path(), path, &file.conflicts[1]).unwrap();
        assert!(pending(dir.path(), "notes/trip.md").unwrap().is_empty());
    }
}

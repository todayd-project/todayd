//! What an agent suggests for my text on a day, worked out from the day's
//! text alone: a change to lines of mine (the edit-text guide, AGT-7) and
//! the deletion of a reply, an entry's text or a whole thread (the
//! delete-posts guide). Neither writes the day: each is a `merge::Conflict`,
//! my lines against the agent's, kept beside the journal's files
//! (`.todayd/conflicts/`) for me to approve or reject where the day is open.
//!
//! Here and not with one agent because both make them the same way: the
//! pod's (`pod/src/agent/tools/edit.rs`, `delete.rs`), which keeps a run's
//! suggestions with its answer, and a local journal's, through
//! `todayd-mcp`, which keeps each as it is made (`keep`).

use std::{io, path::Path};

use crate::{
    daylog::{self, DayLog, Entry},
    merge::{self, Conflict, Conflicts},
    requests,
};

/// The most text one suggested change may put in.
pub const MAX_NEW: usize = 8_000;

/// The sections whose text is mine to write, by tool: those with none
/// are headings I write under.
const MY_SECTIONS: &[&str] = &["weekly-todo"];

/// A change suggested to my text.
#[derive(Debug, Clone)]
pub struct Edit {
    /// The marker line of the post or section changed.
    pub post: String,
    /// The lines it covers, in that post's or section's text.
    pub from: usize,
    pub to: usize,
    pub conflict: Conflict,
}

/// Why `old` and `new` can't be a suggested change, whatever the day says;
/// `None` if they can.
pub fn edit_refused(old: &str, new: &str) -> Option<String> {
    if old.trim().is_empty() {
        return Some("old is the text to change, copied from my text".into());
    }
    if new.len() > MAX_NEW {
        return Some(format!("new is longer than {MAX_NEW} bytes: suggest a smaller change"));
    }
    if new.lines().any(|line| line.starts_with("<!--") || daylog::is_marker(line)) {
        return Some("new can't have lines that read as the journal's markers (<!-- …)".into());
    }
    None
}

/// A post or section of today where text may be found.
struct Place<'a> {
    /// The marker line of its entry or section (`merge::locate`'s block).
    block: &'a str,
    /// Its own marker line, with its line ending, and its text.
    marker: &'a str,
    body: &'a str,
    in_thread: bool,
    /// Why it isn't mine to change, if it isn't.
    not_mine: Option<&'static str>,
}

/// The edit replacing `old` with `new` in my text on `day`, for the thread
/// whose entry's marker line is `thread` (empty for none): the post's
/// marker line, the lines it covers in its text, and the suggestion; or
/// why there is none. My text anywhere on the day is in reach: my entries
/// and replies, and the sections I write (no tool, or the weekly todo);
/// not an agent's posts, nor a section its tool writes. The text is looked
/// for in the thread first, then in the whole of the day.
pub fn edit(day: &str, thread: &str, old: &str, new: &str) -> Result<Edit, String> {
    let log = DayLog::parse(day);
    let line = |m: &str| m.trim_end_matches(['\n', '\r']).len();
    let mut places = Vec::new();
    for section in &log.sections {
        let mine = section.fields.runs.as_deref().is_none_or(|p| MY_SECTIONS.contains(&p));
        let not_mine = (!mine).then_some("That section is written by its tool, which would write over a change: you can suggest changes only to my own text");
        places.push(Place { block: &section.marker[..line(&section.marker)], marker: &section.marker, body: &section.body, in_thread: false, not_mine });
    }
    const AGENTS: &str = "That isn't my text: you can suggest changes only to my own entries, replies and sections on today";
    for entry in &log.entries {
        let block = &entry.marker[..line(&entry.marker)];
        let in_thread = block == thread;
        let mine = |rest: &str| requests::author(rest).is_none();
        places.push(Place { block, marker: &entry.marker, body: &entry.body, in_thread, not_mine: (!mine(&entry.rest)).then_some(AGENTS) });
        for reply in &entry.replies {
            places.push(Place { block, marker: &reply.marker, body: &reply.body, in_thread, not_mine: (!mine(&reply.rest)).then_some(AGENTS) });
        }
    }
    let found: Vec<(&Place, usize)> = places.iter().flat_map(|p| p.body.match_indices(old).map(move |(at, _)| (p, at))).collect();
    let here: Vec<_> = found.iter().filter(|(p, _)| p.in_thread).collect();
    let (place, at) = match (&here[..], &found[..]) {
        ([one], _) => **one,
        ([_, _, ..], _) => return Err("old is in this thread more than once: give more of it, so it is found once".into()),
        ([], []) => return Err("old isn't on today: copy it exactly from my text".into()),
        ([], [one]) => *one,
        ([], _) => return Err("old is on today more than once: give more of it, so it is found once".into()),
    };
    if let Some(why) = place.not_mine {
        return Err(why.into());
    }
    let body = place.body;
    // Widened to whole lines.
    let from = body[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = at + old.len();
    let to = if body[..end].ends_with('\n') { end } else { body[end..].find('\n').map_or(body.len(), |i| end + i + 1) };
    let kept = &body[from..to];
    let mut other = format!("{}{new}{}", &body[from..at], &body[end..to]);
    if kept.ends_with('\n') && !other.is_empty() && !other.ends_with('\n') {
        other.push('\n');
    }
    if other == kept {
        return Err("new is the same as the text there now".into());
    }
    // The app and the pod place a suggestion by its block and its text
    // (`merge::locate`): the same lines earlier in the block would take it.
    let start = day.find(&format!("{}{body}", place.marker)).ok_or("Today changed while I looked: try again")?;
    if merge::locate(day, place.block, kept) != Some(start + place.marker.len() + from) {
        return Err("Those lines come earlier in the same entry or section too: give more of them, so they are found once".into());
    }
    let conflict = Conflict { block: place.block.to_owned(), base: kept.to_owned(), kept: kept.to_owned(), other };
    Ok(Edit { post: place.marker[..line(place.marker)].to_owned(), from, to, conflict })
}

/// What a deletion takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// One reply.
    Reply,
    /// An entry's own text; its replies stay.
    Entry,
    /// An entry with all its replies.
    Thread,
}

impl What {
    /// As a call names it: `reply`, `entry` or `thread`.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "reply" => Some(What::Reply),
            "entry" => Some(What::Entry),
            "thread" => Some(What::Thread),
            _ => None,
        }
    }
}

/// What deleting means in `day`: the suggestion, or why there is none.
/// `marker` is the post's marker line (for a reply, the reply's; for an
/// entry or thread, the entry's) and `starts` the first words of its text.
/// A deletion is a suggestion with no lines of its own (`other` empty):
/// for a reply or a whole thread, `kept` runs from its marker, and the app
/// asks "Delete this reply?" rather than showing a diff
/// (`src/conflicts.ts`, `isDeletion`).
pub fn deletion(day: &str, what: What, marker: &str, starts: &str) -> Result<Conflict, String> {
    let log = DayLog::parse(day);
    let fits = |m: &str, body: &str| m.trim() == marker && body.trim_start().starts_with(starts);
    // Each candidate: the entry's marker (the block), and the text deleting it takes.
    let mut found: Vec<(String, String, String)> = Vec::new();
    for entry in &log.entries {
        let block = entry.marker.trim_end_matches(['\n', '\r']).to_owned();
        match what {
            What::Reply => {
                for reply in entry.replies.iter().filter(|r| fits(&r.marker, &r.body)) {
                    found.push((block.clone(), format!("{}{}", reply.marker, reply.body), String::new()));
                }
            }
            What::Entry | What::Thread if fits(&entry.marker, &entry.body) => {
                let whole = format!("{}{}{}", entry.marker, entry.body, entry.replies.iter().map(|r| format!("{}{}", r.marker, r.body)).collect::<String>());
                if what == What::Entry && !entry.replies.is_empty() {
                    if entry.body.trim().is_empty() {
                        return Err("That entry's own text is already empty: to delete its replies too, use thread".into());
                    }
                    found.push((block.clone(), entry.body.clone(), String::new()));
                } else {
                    // An entry with no replies is deleted whole.
                    found.push((block.clone(), whole, String::new()));
                }
            }
            _ => {}
        }
    }
    let (block, kept, other) = match found.len() {
        0 => return Err(format!("There is no {} on today with that marker and start: copy both exactly from the day", if what == What::Reply { "reply" } else { "entry" })),
        1 => found.remove(0),
        _ => return Err("More than one post has that marker and start: give more of its first words".into()),
    };
    if day.matches(&kept).count() != 1 {
        return Err("That text is in the day more than once: give more of its first words".into());
    }
    Ok(Conflict { block, base: kept.clone(), kept, other })
}

/// The deletions `proposed` from the day as it was read (`before`), made
/// to stand by it as the answer wrote it (`after`): a post's marker the
/// answer changed (`sent` to `done`) or a reply it added to a
/// thread it would delete is followed, the post found by its time. Else a
/// thread asked to delete itself lost its suggestion, its text no longer
/// in the day (the developer, 2026-11-10: "delete this thread", marked done,
/// and nothing to confirm). Edits, and posts the answer didn't touch, are
/// as they were.
pub fn carried(before: &str, after: &str, proposed: Vec<Conflict>) -> Vec<Conflict> {
    if proposed.iter().all(|c| !c.other.is_empty() || after.contains(&c.kept)) {
        return proposed;
    }
    let (was, now) = (DayLog::parse(before), DayLog::parse(after));
    let thread = |e: &Entry| format!("{}{}{}", e.marker, e.body, e.replies.iter().map(|r| format!("{}{}", r.marker, r.body)).collect::<String>());
    let block = |e: &Entry| e.marker.trim_end_matches(['\n', '\r']).to_owned();
    proposed
        .into_iter()
        .map(|c| {
            if !c.other.is_empty() || after.contains(&c.kept) {
                return c;
            }
            for e in &was.entries {
                let Some(e2) = now.entries.iter().find(|n| n.created == e.created) else { continue };
                if c.kept == thread(e) {
                    let kept = thread(e2);
                    return Conflict { block: block(e2), base: kept.clone(), kept, other: String::new() };
                }
                for r in &e.replies {
                    if c.kept != format!("{}{}", r.marker, r.body) {
                        continue;
                    }
                    if let Some(r2) = e2.replies.iter().find(|n| n.created == r.created && requests::author(&n.rest) == requests::author(&r.rest)) {
                        let kept = format!("{}{}", r2.marker, r2.body);
                        return Conflict { block: block(e2), base: kept.clone(), kept, other: String::new() };
                    }
                }
            }
            c
        })
        .collect()
}

/// Keeps `conflict`, a suggestion of the agent `id` named `name` for the
/// journal file `file` whose text is `text`, in a file of its own beside
/// the journal's (`merge::save`), for a local journal's agent, which has
/// no answer to keep it with; the path it is kept at. `asked_in` is the
/// thread it was asked for in, by its entry's created time, where the app
/// points to it. Refused when it meets lines an agent's suggestion for the
/// file already waits on: one suggestion per place, as in a pod's run.
#[allow(clippy::too_many_arguments)]
pub fn keep(root: &Path, file: &str, text: &str, id: &str, name: &str, at: &str, asked_in: Option<&str>, conflict: Conflict) -> io::Result<Result<String, String>> {
    let lines = |c: &Conflict| merge::locate(text, &c.block, &c.kept).map(|from| (from, from + c.kept.len()));
    if let Some((from, to)) = lines(&conflict) {
        let waiting = merge::pending(root, file)?;
        let taken = waiting.iter().filter(|(_, f)| f.by.is_some()).flat_map(|(_, f)| &f.conflicts).filter_map(lines).any(|(a, b)| a < to && from < b);
        if taken {
            return Ok(Err("A change or deletion is already suggested there, and waits for me: one suggestion per place".into()));
        }
    }
    let kept = Conflicts { file: file.to_owned(), device: name.to_owned(), at: at.to_owned(), by: Some(id.to_owned()), asked_in: asked_in.map(str::to_owned), conflicts: vec![conflict] };
    merge::save(root, &kept).map(Ok)
}

/// Makes the deletions the agent `id` suggested for the journal file
/// `file` stand by its text as an answer left it (`carried`): a local
/// journal's agent's are kept while it runs (`keep`), and its answer is
/// written after them, marking the request done and adding a reply to its
/// thread. The files of those that changed are written again.
pub fn carry(root: &Path, file: &str, id: &str, before: &str, after: &str) -> io::Result<()> {
    for (path, mut kept) in merge::pending(root, file)? {
        if kept.by.as_deref() != Some(id) {
            continue;
        }
        let now = carried(before, after, kept.conflicts.clone());
        if now != kept.conflicts {
            kept.conflicts = now;
            crate::journal::atomic_write(&root.join(&path), &serde_json::to_vec_pretty(&kept).map_err(io::Error::other)?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "<!-- section weekly plugin=weekly-todo -->\n## This week\n- [ ] taxes\n- [ ] call the bank\n\n<!-- section market plugin=stocks -->\n## Market\nNVDA up 3%.\n\n<!-- section notes -->\n## Notes\nBuy milk.\n\n<!-- entry 09:00 -->\nFirst line of mine.\nA rambling second line, which goes on.\n<!-- reply 09:05 by a1 -->\nThe agent's words.\n<!-- reply 09:06 -->\n// tighten the second line\n\n<!-- entry 10:00 -->\nAnother entry.\nFirst line of mine.\n\n<!-- entry 11:00 by a1 \"Iris\" -->\nIris posted this.\n";
    const THREAD: &str = "<!-- entry 09:00 -->";

    fn edit(old: &str, new: &str) -> Result<Edit, String> {
        super::edit(DAY, THREAD, old, new)
    }

    #[test]
    fn a_change_to_my_text_covers_whole_lines() {
        let c = edit("rambling second line, which goes on", "short second line").unwrap().conflict;
        assert_eq!((c.block.as_str(), c.kept.as_str(), c.other.as_str()), (THREAD, "A rambling second line, which goes on.\n", "A short second line.\n"));
        assert_eq!(c.base, c.kept);
    }

    #[test]
    fn my_text_anywhere_on_today_is_in_reach() {
        // Another entry, and my sections: the weekly todo, and one with no tool.
        let other = edit("Another entry.", "Another one.").unwrap().conflict;
        assert_eq!((other.block.as_str(), other.kept.as_str()), ("<!-- entry 10:00 -->", "Another entry.\n"));
        let todo = edit("- [ ] taxes", "- [x] taxes").unwrap().conflict;
        assert_eq!((todo.block.as_str(), todo.kept.as_str(), todo.other.as_str()), ("<!-- section weekly plugin=weekly-todo -->", "- [ ] taxes\n", "- [x] taxes\n"));
        assert_eq!(merge::locate(DAY, &todo.block, &todo.kept), DAY.find("- [ ] taxes"));
        let added = edit("- [ ] call the bank", "- [ ] call the bank\n- [ ] call mom").unwrap().conflict;
        assert_eq!(added.other, "- [ ] call the bank\n- [ ] call mom\n");
        assert_eq!(edit("Buy milk.", "Buy oat milk.").unwrap().conflict.block, "<!-- section notes -->");
        // Text in the thread asked in wins over the same text elsewhere.
        let mine = edit("First line of mine.", "Line one.").unwrap().conflict;
        assert_eq!((mine.block.as_str(), mine.kept.as_str()), (THREAD, "First line of mine.\n"));
        // With no thread, text there twice names no place.
        assert!(super::edit(DAY, "", "First line of mine.", "Line one.").unwrap_err().contains("more than once"));
    }

    #[test]
    fn not_the_agents_text_nor_a_tools() {
        let refused = |old: &str, new: &str| edit(old, new).err().unwrap_or_default();
        assert!(refused("The agent's words", "x").contains("isn't my text"));
        assert!(refused("Iris posted", "x").contains("isn't my text"));
        assert!(refused("NVDA up", "x").contains("its tool"));
        assert!(refused("Nowhere at all", "x").contains("isn't on today"));
        assert!(refused("line", "x").contains("more than once"));
        assert!(refused("First line of mine.", "First line of mine.").contains("the same"));
    }

    #[test]
    fn a_change_is_checked_before_the_day_is_read() {
        assert!(edit_refused(" ", "x").is_some());
        assert!(edit_refused("First line", "<!-- entry 11:00 -->\nsplit").unwrap().contains("markers"));
        assert!(edit_refused("First line", &"x".repeat(MAX_NEW + 1)).unwrap().contains("longer"));
        assert_eq!(edit_refused("First line", "x"), None);
    }

    const POSTS: &str = "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 -->\nA test.\n<!-- reply 09:06 by a1 \"Iris\" -->\nIts answer.\n\n<!-- entry 10:00 -->\nAlone.\n\n<!-- entry 10:00 -->\nAnother at ten.\n";

    #[test]
    fn a_reply_an_entrys_text_or_a_whole_thread() {
        let reply = deletion(POSTS, What::Reply, "<!-- reply 09:06 by a1 \"Iris\" -->", "Its").unwrap();
        assert_eq!((reply.block.as_str(), reply.kept.as_str(), reply.other.as_str()), ("<!-- entry 09:00 -->", "<!-- reply 09:06 by a1 \"Iris\" -->\nIts answer.\n\n", ""));
        let text = deletion(POSTS, What::Entry, "<!-- entry 09:00 -->", "First").unwrap();
        assert_eq!(text.kept, "First.\n");
        let thread = deletion(POSTS, What::Thread, "<!-- entry 09:00 -->", "First").unwrap();
        assert_eq!(thread.kept, "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 -->\nA test.\n<!-- reply 09:06 by a1 \"Iris\" -->\nIts answer.\n\n");
        // An entry with no replies goes whole; two at one time are told apart by their words.
        assert_eq!(deletion(POSTS, What::Entry, "<!-- entry 10:00 -->", "Alone").unwrap().kept, "<!-- entry 10:00 -->\nAlone.\n\n");
        assert!(deletion(POSTS, What::Entry, "<!-- entry 10:00 -->", "").unwrap_err().contains("More than one"));
        assert!(deletion(POSTS, What::Reply, "<!-- reply 09:07 -->", "A").unwrap_err().contains("no reply"));
        assert!(deletion(POSTS, What::Thread, "<!-- entry 11:00 -->", "").is_err());
        assert_eq!((What::named("thread"), What::named("day")), (Some(What::Thread), None));
    }

    /// A local journal's agent's suggestions are kept as they are made,
    /// one a place, and a deletion follows the answer written after it.
    #[test]
    fn a_suggestion_is_kept_once_a_place_and_a_deletion_follows_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let day = "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 sent -->\n@otis delete this thread\n\n<!-- entry 10:00 -->\nAlone.\n";
        let keep = |conflict: Conflict| super::keep(root, "2026-11-05.md", day, "a1", "Otis", "2026-11-05T09:06:00Z", Some("09:00"), conflict).unwrap();
        let thread = deletion(day, What::Thread, "<!-- entry 09:00 -->", "First").unwrap();
        let path = keep(thread.clone()).unwrap();
        assert!(path.starts_with(".todayd/conflicts/") && path.ends_with("-otis.json"), "{path}");
        let waiting = merge::pending(root, "2026-11-05.md").unwrap();
        assert_eq!((waiting[0].1.by.as_deref(), waiting[0].1.device.as_str(), waiting[0].1.asked_in.as_deref(), &waiting[0].1.conflicts), (Some("a1"), "Otis", Some("09:00"), &vec![thread]));
        // Lines a suggestion waits on take no second one; other lines do.
        let again = keep(super::edit(day, "", "First.", "The first.").unwrap().conflict).unwrap_err();
        assert!(again.contains("already suggested"), "{again}");
        keep(super::edit(day, "", "Alone.", "On its own.").unwrap().conflict).unwrap();
        assert_eq!(merge::pending(root, "2026-11-05.md").unwrap().len(), 2);

        // The answer marks the request done and adds its reply: the thread's deletion takes both in.
        let after = "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 done -->\n@otis delete this thread\n<!-- reply 09:06 by a1 \"Otis\" via claude -->\nIt waits for you.\n\n<!-- entry 10:00 -->\nAlone.\n";
        carry(root, "2026-11-05.md", "a1", day, after).unwrap();
        let waiting = merge::pending(root, "2026-11-05.md").unwrap();
        assert_eq!(waiting.len(), 2);
        let kept = &waiting.iter().find(|(at, _)| *at == path).unwrap().1.conflicts[0].kept;
        assert_eq!(kept, "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 done -->\n@otis delete this thread\n<!-- reply 09:06 by a1 \"Otis\" via claude -->\nIt waits for you.\n\n");
        assert_eq!(merge::locate(after, "<!-- entry 09:00 -->", kept), Some(0));
        // Another agent's, and another file's, are left alone.
        carry(root, "2026-11-05.md", "a2", after, day).unwrap();
        assert_eq!(&merge::pending(root, "2026-11-05.md").unwrap().iter().find(|(at, _)| *at == path).unwrap().1.conflicts[0].kept, kept);
    }
}

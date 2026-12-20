//! Links to a day, an entry or a section in the same journal, as plain
//! relative markdown links: `[the dentist](2026-10-12.md#09:12)`. The path
//! is the day's file, so other apps (Obsidian, GitHub) open the day; the
//! anchor is an entry's creation time as its marker writes it (`09:12`, or
//! `2026-10-18T01:30` for one created on another calendar date, a `T` for
//! the space), or a section's id (`weekly`). No anchor: the whole day.
//! Pure text, no I/O.

use crate::daylog::{marker_fields, parse_section_marker};

/// A link to a day, read from a link's target.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DayLink {
    /// `YYYY-MM-DD`.
    pub date: String,
    /// What in the day it points at: an entry's creation time (with a `T`
    /// for the space) or a section's id; `None` for the day itself.
    pub anchor: Option<String>,
}

/// The day link a link's `target` is, or `None` if it isn't one: a real
/// date's file at the journal's root (`./` allowed before it), then
/// optionally `#` and an anchor of letters, digits, `-` and `:`.
pub fn parse(target: &str) -> Option<DayLink> {
    let target = target.trim();
    let target = target.strip_prefix("./").unwrap_or(target);
    let (file, anchor) = match target.split_once('#') {
        Some((file, anchor)) => (file, Some(anchor)),
        None => (target, None),
    };
    let date = file.strip_suffix(".md")?;
    if !crate::daylog::is_date(date) {
        return None;
    }
    let anchor = match anchor {
        None | Some("") => None,
        Some(a) if a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ':') => Some(a.to_owned()),
        Some(_) => return None,
    };
    Some(DayLink { date: date.to_owned(), anchor })
}

/// The target of a link to the entry created at `created` (as its marker
/// has it) in `date`'s file.
pub fn entry_target(date: &str, created: &str) -> String {
    format!("{date}.md#{}", created.replace(' ', "T"))
}

/// The target of a link to the section `id` in `date`'s file.
pub fn section_target(date: &str, id: &str) -> String {
    format!("{date}.md#{id}")
}

/// The target of a link to the day `date`.
pub fn day_target(date: &str) -> String {
    format!("{date}.md")
}

/// A post's anchor read: its creation time as its marker writes it (`09:12`,
/// `2026-10-18 01:30`) and, after a `-`, which post of that minute it is
/// (`09:12-2`, from 1, in file order). `None` if `anchor` isn't one (a
/// section's id).
fn post_anchor(anchor: &str) -> Option<(String, Option<usize>)> {
    let is_time = |t: &str| {
        let b = t.as_bytes();
        let hm = |b: &[u8]| b.len() == 5 && b[2] == b':' && [0, 1, 3, 4].iter().all(|&i| b[i].is_ascii_digit());
        hm(b) || (b.len() == 16 && b[10] == b'T' && crate::daylog::is_date(&t[..10]) && hm(&b[11..]))
    };
    if is_time(anchor) {
        return Some((anchor.replace('T', " "), None));
    }
    let (time, nth) = anchor.rsplit_once('-')?;
    let nth: usize = nth.parse().ok().filter(|n| *n >= 1)?;
    is_time(time).then(|| (time.replace('T', " "), Some(nth)))
}

/// Every post's marker in `text`, in file order: its line (1-based), whether
/// it is an entry (not a reply), and its creation time.
fn posts(text: &str) -> impl Iterator<Item = (usize, bool, &str)> {
    text.lines().enumerate().filter_map(|(i, line)| {
        let entry = line.starts_with("<!-- entry ");
        if !entry && !line.starts_with("<!-- reply ") {
            return None;
        }
        marker_fields(line).map(|(at, _, _)| (i + 1, entry, at))
    })
}

/// The line (1-based) in a day's `text` of the marker `anchor` points at:
/// the first entry created then, else the first reply (links to replies,
/// 2026-11-21: before, an anchor named entries only, and an older link
/// still opens the entry it meant); `-1` and on, that post of the minute,
/// entries and replies counted in file order; or the section with that id.
/// `None` if the day has neither.
pub fn locate(text: &str, anchor: &str) -> Option<usize> {
    if let Some((created, nth)) = post_anchor(anchor) {
        let mut same = posts(text).filter(|(_, _, at)| *at == created);
        return match nth {
            Some(n) => same.nth(n - 1).map(|(line, _, _)| line),
            None => {
                let same: Vec<_> = same.collect();
                same.iter().find(|(_, entry, _)| *entry).or(same.first()).map(|(line, _, _)| *line)
            }
        };
    }
    text.lines().position(|line| parse_section_marker(line).is_some_and(|fields| fields.id == anchor)).map(|i| i + 1)
}

/// A link to a post: its target and the words to show for it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PostLink {
    pub target: String,
    pub words: String,
}

/// The most of a post's first line a link shows, in characters.
const WORDS: usize = 50;

/// The link to the post (entry or reply) whose marker is at `line` (1-based)
/// in `date`'s `text`: its creation time as the anchor, with `-1` and on
/// (which post of the minute) when the plain time opens another (`locate` finds it the same
/// way), and its first line of text as the words, cut at `WORDS`; a post
/// with no words (a photo alone) is named by its time. `None` if no post's
/// marker is at `line`. For "Copy link" (2026-11-21).
pub fn post_link(date: &str, text: &str, line: usize) -> Option<PostLink> {
    let (_, _, created) = posts(text).find(|(at, _, _)| *at == line)?;
    let plain = created.replace(' ', "T");
    let anchor = if locate(text, &plain) == Some(line) {
        plain
    } else {
        let nth = posts(text).filter(|(_, _, at)| *at == created).position(|(at, _, _)| at == line)? + 1;
        format!("{plain}-{nth}")
    };
    let first = text
        .lines()
        .skip(line)
        .take_while(|l| marker_fields(l).is_none() && parse_section_marker(l).is_none())
        .map(words_of)
        .find(|w| !w.is_empty());
    let words = match first {
        Some(w) if w.chars().count() > WORDS => format!("{}…", w.chars().take(WORDS).collect::<String>().trim_end()),
        Some(w) => w,
        None => format!("Log {}", created.rsplit(' ').next().unwrap_or(created)),
    };
    Some(PostLink { target: format!("{date}.md#{anchor}"), words })
}

/// A line's words for a link: no list mark, heading, quote or checkbox, an
/// image left out, a link's words kept, no app comments, nothing a link's
/// words would break on (`[`, `]`).
fn words_of(line: &str) -> String {
    let mut t = line.trim();
    for mark in ["- [ ] ", "- [x] ", "- ", "* ", "> "] {
        t = t.strip_prefix(mark).unwrap_or(t);
    }
    let t = t.trim_start_matches('#').trim();
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find(['!', '[', '<']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let skip = if let Some(after) = tail.strip_prefix("<!--") {
            after.find("-->").map(|e| 4 + e + 3)
        } else {
            let image = tail.starts_with("![");
            let open = if image { 1 } else { 0 };
            tail[open..].strip_prefix('[').and_then(|t2| {
                let close = t2.find("](")?;
                let end = t2[close..].find(')')? + close;
                if !image {
                    out.push_str(&t2[..close]);
                }
                Some(open + 1 + end + 1)
            })
        };
        match skip {
            Some(n) => rest = &tail[n..],
            None => {
                out.push_str(&tail[..1]);
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out.replace(['[', ']'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The own text of the entry `anchor` points at in a day's `text` (the
/// first created then), trimmed; `None` if the day has no such entry. For
/// a preview of where a reminder came from (docs/epics/reminders.md, REM-3).
pub fn entry_text(text: &str, anchor: &str) -> Option<String> {
    let created = anchor.replace('T', " ");
    let log = crate::daylog::DayLog::parse(text);
    log.entries.iter().find(|e| e.created == created).map(|e| e.body.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(date: &str, anchor: Option<&str>) -> Option<DayLink> {
        Some(DayLink { date: date.into(), anchor: anchor.map(Into::into) })
    }

    const DAY: &str = "<!-- entry 09:00 -->\n- [ ] Call **the** [dentist](https://x.com) about ![x](attachments/a.png) teeth\n<!-- reply 09:00 by a1 -->\nSure.\n<!-- reply 09:05 -->\n\n![only](attachments/b.png)\n<!-- entry 09:05 -->\n<!-- section notes color=blue -->\nNotes\n<!-- entry 10:00 -->\nA reply at 09:00 above: <!-- shown --> fine\n";

    #[test]
    fn locates_entries_then_replies_and_the_nth_of_a_minute() {
        // An entry first, as an older link meant; its reply of the same minute by `-2`.
        assert_eq!(locate(DAY, "09:00"), Some(1));
        assert_eq!(locate(DAY, "09:00-2"), Some(3));
        // The entry of 09:05 comes after a reply of 09:05: the plain anchor is still the entry's.
        assert_eq!(locate(DAY, "09:05"), Some(8));
        assert_eq!(locate(DAY, "09:05-2"), Some(8));
        assert_eq!(locate(DAY, "09:00-3"), None);
        assert_eq!(locate(DAY, "notes"), Some(9));
        // A reply alone in its minute, by its time.
        let only = "<!-- entry 08:00 -->\nA\n<!-- reply 08:30 -->\nB\n";
        assert_eq!(locate(only, "08:30"), Some(3));
        assert_eq!(locate(only, "08:30-1"), Some(3));
        assert_eq!(locate(only, "08:30-0"), None);
    }

    #[test]
    fn links_a_post_with_its_first_words() {
        let link = |line| post_link("2026-11-21", DAY, line).map(|l| (l.target, l.words));
        assert_eq!(link(1), Some(("2026-11-21.md#09:00".into(), "Call **the** dentist about teeth".into())));
        assert_eq!(link(3), Some(("2026-11-21.md#09:00-2".into(), "Sure.".into())));
        // A photo alone: named by its time; the reply of 09:05 is that minute's first post, its entry the plain anchor.
        assert_eq!(link(5), Some(("2026-11-21.md#09:05-1".into(), "Log 09:05".into())));
        assert_eq!(link(8), Some(("2026-11-21.md#09:05".into(), "Log 09:05".into())));
        assert_eq!(link(11), Some(("2026-11-21.md#10:00".into(), "A reply at 09:00 above: fine".into())));
        assert_eq!(link(2), None);
        // Cut at 50 characters, and every link it makes opens its own post.
        let long = format!("<!-- entry 2026-11-22 01:30 -->\n{}\n", "word ".repeat(20));
        let made = post_link("2026-11-21", &long, 1).unwrap();
        assert_eq!(made.target, "2026-11-21.md#2026-11-22T01:30");
        assert!(made.words.ends_with('…') && made.words.chars().count() == 50);
        for line in [1, 3, 5, 8, 11] {
            let target = post_link("2026-11-21", DAY, line).unwrap().target;
            assert_eq!(locate(DAY, target.split_once('#').unwrap().1), Some(line), "{target}");
        }
    }

    #[test]
    fn reads_day_links() {
        assert_eq!(parse("2026-10-12.md"), link("2026-10-12", None));
        assert_eq!(parse("2026-10-12.md#09:12"), link("2026-10-12", Some("09:12")));
        assert_eq!(parse(" ./2026-10-12.md#weekly "), link("2026-10-12", Some("weekly")));
        assert_eq!(parse("2026-10-17.md#2026-10-18T01:30"), link("2026-10-17", Some("2026-10-18T01:30")));
        assert_eq!(parse("2026-10-12.md#"), link("2026-10-12", None));
    }

    #[test]
    fn refuses_other_targets() {
        for target in [
            "",
            "https://example.com/2026-10-12.md",
            "2026-02-30.md",
            "2026-10-12",
            "../2026-10-12.md",
            "notes/2026-10-12.md",
            "attachments/2026-10-12/a.png",
            "2026-10-12.md#a b",
            "2026-10-12.md#<x>",
            "2026-10-12.MD",
        ] {
            assert_eq!(parse(target), None, "{target}");
        }
    }

    #[test]
    fn makes_targets_that_read_back() {
        let target = entry_target("2026-10-17", "2026-10-18 01:30");
        assert_eq!(target, "2026-10-17.md#2026-10-18T01:30");
        assert_eq!(parse(&target), link("2026-10-17", Some("2026-10-18T01:30")));
        assert_eq!(parse(&entry_target("2026-10-12", "09:12")), link("2026-10-12", Some("09:12")));
        assert_eq!(parse(&section_target("2026-10-12", "weekly")), link("2026-10-12", Some("weekly")));
        assert_eq!(parse(&day_target("2026-10-12")), link("2026-10-12", None));
    }

    #[test]
    fn finds_the_marker() {
        let day = "<!-- subtitle Quiet rain -->\n\
                   <!-- section weekly plugin=weekly-todo -->\n\
                   ## This week\n\
                   - [ ] taxes\n\
                   \n\
                   <!-- entry 09:12 -->\n\
                   Dentist at ten.\n\
                   <!-- reply 10:00 -->\n\
                   Went fine.\n\
                   \n\
                   <!-- entry 10:00 edited 11:00 -->\n\
                   Coffee.\n\
                   \n\
                   <!-- entry 2026-10-13 01:30 -->\n\
                   Late.\n";
        assert_eq!(locate(day, "weekly"), Some(2));
        assert_eq!(locate(day, "09:12"), Some(6));
        // The reply at 10:00 isn't an entry.
        assert_eq!(locate(day, "10:00"), Some(11));
        assert_eq!(locate(day, "2026-10-13T01:30"), Some(14));
        assert_eq!(locate(day, "08:00"), None);
        assert_eq!(locate(day, "taxes"), None);
    }

    #[test]
    fn an_entrys_own_text() {
        let day = "<!-- entry 09:12 -->\nCall mom\nabout the trip\n\n<!-- reply 09:13 -->\nok\n<!-- entry 2026-10-18 01:30 -->\nlate\n";
        assert_eq!(entry_text(day, "09:12").as_deref(), Some("Call mom\nabout the trip"));
        assert_eq!(entry_text(day, "2026-10-18T01:30").as_deref(), Some("late"));
        assert_eq!(entry_text(day, "09:13"), None);
        assert_eq!(entry_text(day, "10:00"), None);
    }
}

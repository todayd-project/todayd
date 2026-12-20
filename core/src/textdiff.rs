//! The changes that turn one text into another, as an editor applies them:
//! for an open day to take in what the pod or another editor wrote (SYNC-4)
//! as an editor change, so the text being typed and the cursor stay where
//! they are. Positions are in UTF-16 code units, as CodeMirror counts.
//!
//! Lines are compared first, then each changed run of lines is trimmed to
//! the characters that differ, so a change on one line leaves the rest of
//! the line, and a cursor on it, alone.

use serde::Serialize;
use similar::{DiffTag, TextDiff};

use crate::merge;

/// Replace `from..to` of the old text with `insert`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}

/// The changes from `old` to `new`, in order, not overlapping, each
/// position in `old`.
pub fn changes(old: &str, new: &str) -> Vec<Change> {
    let diff = TextDiff::from_lines(old, new);
    let starts = |lines: Vec<&str>| {
        let mut at = vec![0];
        for line in lines {
            at.push(at.last().unwrap() + line.len());
        }
        at
    };
    let (old_at, new_at) = (starts(diff.iter_old_slices().collect()), starts(diff.iter_new_slices().collect()));
    let mut changes = Vec::new();
    for op in diff.ops() {
        let (tag, old_lines, new_lines) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            continue;
        }
        let mut a = &old[old_at[old_lines.start]..old_at[old_lines.end]];
        let mut b = &new[new_at[new_lines.start]..new_at[new_lines.end]];
        let mut from = old_at[old_lines.start];
        let prefix = common_prefix(a, b);
        (a, b, from) = (&a[prefix..], &b[prefix..], from + prefix);
        let suffix = common_suffix(a, b);
        (a, b) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
        changes.push((from, from + a.len(), b.to_owned()));
    }
    // Byte offsets to UTF-16, in one pass over the old text.
    let mut units = 0;
    let mut last = 0;
    let mut utf16 = |byte: usize| {
        units += old[last..byte].encode_utf16().count();
        last = byte;
        units
    };
    changes.into_iter().map(|(from, to, insert)| Change { from: utf16(from), to: utf16(to), insert }).collect()
}

/// What an open day does to take in `theirs`, the file `path` as now on
/// disk, when the editor has `ours` and both were changed from `base`, the
/// text last saved or loaded: the changes to apply to `ours`, merged as a
/// sync merges (merge.rs), the editor's text kept where both changed the
/// same lines, and `theirs`' lines there as conflicts. Texts use `\n`
/// line breaks.
pub fn take_in(path: &str, base: &str, ours: &str, theirs: &str) -> TakeIn {
    if ours == base {
        return TakeIn { changes: changes(ours, theirs), conflicts: Vec::new() };
    }
    let merged = merge::merge(path, base, ours, theirs);
    TakeIn { changes: changes(ours, &merged.text), conflicts: merged.conflicts }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TakeIn {
    pub changes: Vec<Change>,
    pub conflicts: Vec<merge::Conflict>,
}

/// The bytes the two texts start with alike, ending on a character boundary.
fn common_prefix(a: &str, b: &str) -> usize {
    a.char_indices().zip(b.chars()).find(|((_, x), y)| x != y).map_or(a.len().min(b.len()), |((i, _), _)| i)
}

fn common_suffix(a: &str, b: &str) -> usize {
    a.chars().rev().zip(b.chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "2026-10-25.md";

    /// Applies `changes` to `old`, as the editor would.
    fn apply(old: &str, changes: &[Change]) -> String {
        let units: Vec<u16> = old.encode_utf16().collect();
        let mut out = Vec::new();
        let mut at = 0;
        for c in changes {
            out.extend_from_slice(&units[at..c.from]);
            out.extend(c.insert.encode_utf16());
            at = c.to;
        }
        out.extend_from_slice(&units[at..]);
        String::from_utf16(&out).unwrap()
    }

    #[test]
    fn the_changes_make_the_new_text() {
        let cases = [
            ("", "a new day\n"),
            ("one\ntwo\nthree\n", "one\ntwo\nthree\nfour\n"),
            ("one\ntwo\nthree\n", "one\n2\nthree\n"),
            ("one\ntwo\nthree", "zero\none\nthree"),
            ("화이트보드 🙂 메모\n끝\n", "화이트보드 🙂🙂 메모\n끝\n새 줄\n"),
            ("same\n", "same\n"),
            ("a\n", ""),
        ];
        for (old, new) in cases {
            assert_eq!(apply(old, &changes(old, new)), new, "{old:?} -> {new:?}");
        }
    }

    #[test]
    fn taking_in_keeps_what_was_typed() {
        let base = "<!-- entry 09:00 -->\nmorning\n<!-- entry 10:00 -->\nlater\n";
        // Typed here on the last line, while the pod added an entry and
        // another device fixed the first one.
        let ours = "<!-- entry 09:00 -->\nmorning\n<!-- entry 10:00 -->\nlater, typing\n";
        let theirs = "<!-- entry 09:00 -->\nmorning run\n<!-- entry 10:00 -->\nlater\n<!-- entry 11:00 -->\nfrom the laptop\n";
        let merged = apply(ours, &take_in(DAY, base, ours, theirs).changes);
        assert_eq!(merged, "<!-- entry 09:00 -->\nmorning run\n<!-- entry 10:00 -->\nlater, typing\n<!-- entry 11:00 -->\nfrom the laptop\n");
        // Nothing typed: the new text as it is.
        assert_eq!(apply(base, &take_in(DAY, base, base, theirs).changes), theirs);
    }

    #[test]
    fn lines_both_changed_keep_the_editors_and_set_the_others_aside() {
        let taken = take_in("x.md", "a\nb\n", "a\nmine\n", "a\ntheirs\n");
        assert_eq!(apply("a\nmine\n", &taken.changes), "a\nmine\n");
        assert_eq!(taken.conflicts.len(), 1);
        assert_eq!((taken.conflicts[0].kept.as_str(), taken.conflicts[0].other.as_str()), ("mine\n", "theirs\n"));
    }

    #[test]
    fn a_change_is_only_what_differs() {
        assert_eq!(changes("one\ntwo\n", "one\ntwo\nthree\n"), [Change { from: 8, to: 8, insert: "three\n".into() }]);
        assert_eq!(changes("I wrote this.\n", "I wrote all this.\n"), [Change { from: 8, to: 8, insert: "all ".into() }]);
        // After an emoji (two UTF-16 units) and Hangul (one each).
        assert_eq!(changes("🙂 가\n", "🙂 가나\n"), [Change { from: 4, to: 4, insert: "나".into() }]);
        assert!(changes("same", "same").is_empty());
    }
}

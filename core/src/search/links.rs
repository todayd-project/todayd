//! What my notes say of the logs they link (epic links, LINK-3): a log a
//! note's document links is about that note's subject, by my word or a
//! merge I asked for. Search reads the note's title as words of the log: a
//! thread that never says "pantry" is found by it once the note pantry
//! links it, and a Korean log in an English note by the note's English
//! name. Read from the link index (`crate::links`), links alone: a log only
//! proposed in a note's New (by me or the agent) is no link, so not found
//! by the note's name (the developer, 2026-12-03: "Proposal is not a fact
//! and should not be included in the search"). Until then (epic
//! proposals, 2026-12-02) a log waiting in New counted, and its row's line
//! was more of its words.

use std::collections::HashMap;

/// A note linking a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The note's file name.
    pub note: String,
    pub title: String,
}

/// Every log my notes link, by its target (`2026-12-02.md#07:30`).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Links {
    by_target: HashMap<String, Vec<Link>>,
}

impl Links {
    /// Read from the link `index`: every note that isn't an index, the
    /// archived too (what it gathered is still about its subject).
    pub fn from_index(index: &crate::links::Links) -> Links {
        let mut links = Links::default();
        for from in index.files() {
            let Some(name) = from.note() else { continue };
            if from.index {
                continue;
            }
            for link in index.forward(&from.path) {
                let Some(target) = link.log() else { continue };
                let held = links.by_target.entry(target.to_owned()).or_default();
                if !held.iter().any(|l| l.note == name) {
                    held.push(Link { note: name.to_owned(), title: from.title.clone() });
                }
            }
        }
        links
    }

    /// Read from the journal at `root`'s files, with an index of its own.
    pub fn read(root: &std::path::Path) -> Links {
        Self::from_index(&crate::links::Links::build(root))
    }

    /// The notes linking the log at `target`.
    pub fn of(&self, target: &str) -> &[Link] {
        self.by_target.get(target).map_or(&[], Vec::as_slice)
    }

    /// What the notes linking the log at `target` say of it, as words to
    /// find it by: each one's title.
    pub fn words(&self, target: &str) -> String {
        self.of(target).iter().map(|l| format!("{}\n", l.title)).collect()
    }

    /// A number that changes when what the notes say of day `date`'s logs
    /// changes (the notes linking them, their titles); 0 for a day none holds. The index keeps it with the day, to
    /// know a day to read again though its own file didn't change.
    pub fn stamp(&self, date: &str) -> u64 {
        let prefix = format!("{date}.md#");
        let mut of_day: Vec<(&String, String)> = self.by_target.keys().filter(|t| t.starts_with(&prefix)).map(|t| (t, self.words(t))).collect();
        if of_day.is_empty() {
            return 0;
        }
        of_day.sort();
        let mut hash = FNV;
        for (target, words) in of_day {
            for byte in target.bytes().chain([0]).chain(words.bytes()).chain([0]) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        hash.max(1)
    }

    /// Every log linked, with each note linking it.
    pub fn all(&self) -> impl Iterator<Item = (&str, &Link)> {
        self.by_target.iter().flat_map(|(target, links)| links.iter().map(move |l| (target.as_str(), l)))
    }
}

/// FNV-1a's offset: the same number on every device and build.
const FNV: u64 = 0xcbf2_9ce4_8422_2325;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_is_a_notes_by_its_documents_link_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("notes")).unwrap();
        let pantry = "---\ntitle: pantry\nstatus: active\n---\n\n## New\n\n- [Lesson](../2026-12-02.md#07:30): adds how pantry tells two people apart\n\n- Benchmarks ([log](../2026-11-20.md#09:00))\n";
        std::fs::write(root.join("notes/pantry notes.md"), pantry).unwrap();
        std::fs::write(root.join("notes/Top.md"), "---\nkind: index\n---\n\n- [pantry](pantry%20notes.md)\n- [log](../2026-11-20.md#09:00)\n").unwrap();
        let links = Links::read(root);
        let of = |t: &str| links.of(t).iter().map(|l| (l.note.as_str(), l.title.as_str())).collect::<Vec<_>>();
        // Linked by the document: the note's; proposed in New: not; an index's link isn't a note's.
        assert_eq!(of("2026-11-20.md#09:00"), [("pantry notes", "pantry")]);
        assert!(of("2026-12-02.md#07:30").is_empty());
        assert_eq!(links.words("2026-11-20.md#09:00"), "pantry\n");
        // A day's stamp moves with what is said of its logs, and is 0 for a day none links.
        let before = links.stamp("2026-11-20");
        assert!(before != 0 && links.stamp("2026-12-02") == 0);
        std::fs::write(root.join("notes/Bike.md"), "---\nstatus: active\n---\n\nA [lesson](../2026-11-20.md#09:00).\n").unwrap();
        assert_ne!(Links::read(root).stamp("2026-11-20"), before);
    }
}

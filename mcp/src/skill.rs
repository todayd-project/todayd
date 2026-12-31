//! The skills I wrote, for a local journal's agent: `read_skill` gives the
//! instructions of one (`skills/<name>.md` in the journal, the core's
//! skills.rs, "Skills of mine"). A run is told which there are, by name and
//! what each is for (the core's `local::standing`).
//!
//! Only mine, and the tour: a built-in skill or tool guide is written for
//! the pod's agent and its tools, and what of them works here is in the
//! run's instructions. The tour is words only and too long for those, so
//! `tour` reads the one written for a journal with no pod
//! (`skills::TOUR_HERE`). A skill of mine may name the pod's tools too; it is read
//! all the same, its instructions being words. Read only: drafting a
//! change to a skill is the pod's (`propose_skill_change`).

use todayd_core::{journal::Journal, skills};

/// The instructions of my skill `name`, or why not.
pub fn read(journal: &Journal, name: &str) -> Result<String, String> {
    let name = name.trim();
    let mine = skills::mine(journal.root());
    let Some(skill) = mine.iter().find(|skill| skill.name == name) else {
        // The one built-in text read here: the tour, in a local journal's words. A skill of mine named so takes its place, above.
        if name == skills::TOUR {
            return Ok(skills::TOUR_HERE.trim_end().to_owned());
        }
        return Err(match mine.as_slice() {
            [] => format!("You have no skill named {name}: I have written no skill in this journal."),
            mine => format!("You have no skill named {name}. The skills I wrote: {}.", mine.iter().map(|skill| skill.name.as_str()).collect::<Vec<_>>().join(", ")),
        });
    };
    Ok(skill.body.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_skill_of_mine_is_read_by_its_name_and_no_other_file_is() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        assert!(read(&journal, "weekly-review").unwrap_err().contains("I have written no skill"));
        fs::create_dir(dir.path().join("skills")).unwrap();
        // It names tools only the pod's agent has: read all the same.
        fs::write(dir.path().join("skills/weekly-review.md"), "---\nname: weekly-review\ndescription: Look back at my week.\ntools: [list_days, read_day, start_workflow]\n---\n\nRead the last seven days.\n\n- Say what got done.\n").unwrap();
        fs::write(dir.path().join("skills/broken.md"), "no header").unwrap();
        fs::write(dir.path().join("2026-11-05.md"), "<!-- entry 09:00 -->\nA day.\n").unwrap();
        assert_eq!(read(&journal, " weekly-review ").unwrap(), "Read the last seven days.\n\n- Say what got done.");
        // The tour is Todayd's own, in a local journal's words: no credits, no pod's seal.
        let tour = read(&journal, "tour").unwrap();
        assert!(tour.contains("This journal has no pod") && tour.contains("Who can see it") && !tour.contains("credits;") && !tour.contains("sealed"), "{tour}");
        // Not a file that doesn't read as a skill, a built-in one, or a path.
        for name in ["broken", "research", "notes", "../2026-11-05", "skills/weekly-review"] {
            assert_eq!(read(&journal, name).unwrap_err(), format!("You have no skill named {name}. The skills I wrote: weekly-review."));
        }
    }
}

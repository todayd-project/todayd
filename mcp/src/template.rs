//! My daily template (docs/areas/templates.md, "The agent and my
//! template"): the active one read, with what a section can name, and a
//! change to it, given as the whole template.
//!
//! As the pod's agent's tools do (`pod/src/agent/tools/template.rs`): a
//! draft is checked first as the editor checks what I type
//! (`template::check`), and one with a problem goes back to the caller to
//! correct. With `--drafts` it isn't written: it is kept as that agent's
//! suggestion beside the file (`.todayd/conflicts/`), my text against its
//! own, which I approve or reject in the template's editor; a new draft
//! takes an earlier one's place. Without, it is written at once, as a
//! note's change is. Only the active template is reached, and no secret:
//! a section names `calendar`, never its addresses.

use std::path::PathBuf;

use todayd_core::{
    journal::{self, FileText, Journal},
    local,
    merge::{self, Conflict, Conflicts},
    settings, template,
};

/// The active template: its name, its path in the journal, and its file.
fn active(journal: &Journal) -> Result<(String, String, PathBuf, FileText), String> {
    let root = journal.root();
    let name = settings::read(root).template.ok_or("No template is active in this journal: the user picks one in Todayd's settings, under Day, and then it can be changed.")?;
    let path = template::path(root, &name)?;
    let file = journal::read_text(&path).map_err(|e| e.message)?;
    if file.mtime.is_none() {
        return Err(format!("The active template, {name}, has no file: the user picks one again in Todayd's settings."));
    }
    Ok((format!("{}/{name}.md", template::DIR), name, path, file))
}

/// The active template as its file is written, whether a draft waits for
/// me on it, and what a section can name.
pub fn read(journal: &Journal) -> Result<String, String> {
    let (at, name, _, file) = active(journal)?;
    let waits = merge::pending(journal.root(), &at).map_err(|e| e.to_string())?.iter().any(|(_, kept)| kept.by.is_some());
    Ok(template::read_as(&name, &file.content, waits, false))
}

/// Changes the active template to `wanted`, the whole of it, and says so.
/// With `drafts`, the agent's name, the template isn't written: the
/// change waits as that agent's draft, in place of an earlier one.
pub fn propose(journal: &Journal, wanted: &str, drafts: Option<&str>) -> Result<String, String> {
    let draft = template::draft_text(wanted)?;
    let (at, name, path, file) = active(journal)?;
    if let Some(why) = template::draft_refused(&file.content, &draft) {
        return Err(why);
    }
    // The file's own line endings.
    let other = if file.content.contains("\r\n") { draft.replace('\n', "\r\n") } else { draft };
    let Some(agent) = drafts else {
        return match journal::write_text(&path, &other, file.mtime, false) {
            Ok(_) => Ok(format!("Changed the template {name}. It shapes each new day from the next one on; today stays as it is.")),
            Err(e) if e.kind == "conflict" => Err("The template changed on disk meanwhile; nothing was written. Read it again.".into()),
            Err(e) => Err(e.message),
        };
    };
    let root = journal.root();
    for (old, kept) in merge::pending(root, &at).map_err(|e| e.to_string())? {
        if kept.by.is_some() {
            std::fs::remove_file(root.join(old)).map_err(|e| e.to_string())?;
        }
    }
    let kept = file.content;
    let draft = Conflicts {
        file: at,
        device: agent.to_owned(),
        at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        by: Some(local::AGENT.to_owned()),
        asked_in: None,
        conflicts: vec![Conflict { block: String::new(), base: kept.clone(), kept, other }],
    };
    merge::save(root, &draft).map_err(|e| e.to_string())?;
    Ok(format!(
        "Drafted. Nothing has changed yet: it waits for the user's approval in the template's editor in Todayd. Tell them in a line what the change does, and give them this link to it, exactly: {}. Once approved it shapes each new day; today follows it only if they choose so as they leave the editor.",
        template::LINK
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TEMPLATE: &str = "Notes on the template.\n\n<!-- section today color=green -->\n## Today\n- [ ] \n";
    const WANTED: &str = "Notes on the template.\n\n<!-- section today color=green -->\n## Today\n- [ ] \n\n<!-- section week plugin=calendar days=7 -->\n## The week ahead\n";

    /// A journal whose active template is `daily`, holding `text`.
    fn journal(text: Option<&str>) -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(template::DIR)).unwrap();
        if let Some(text) = text {
            fs::write(dir.path().join(template::DIR).join("daily.md"), text).unwrap();
        }
        fs::write(dir.path().join(settings::FILE_NAME), r#"{ "template": "daily" }"#).unwrap();
        let journal = Journal::open(dir.path()).unwrap();
        (dir, journal)
    }

    fn file(dir: &tempfile::TempDir) -> String {
        fs::read_to_string(dir.path().join(template::DIR).join("daily.md")).unwrap()
    }

    const AT: &str = ".todayd/templates/daily.md";

    #[test]
    fn the_active_template_is_read_with_what_a_section_can_name() {
        let (_dir, journal) = journal(Some(TEMPLATE));
        let read = read(&journal).unwrap();
        assert!(read.starts_with(&format!("<template name=\"daily\">\n{TEMPLATE}</template>\n\nWhat a section can name")), "{read}");
        assert!(read.contains("- calendar (\"Calendar\"; tool, no model). Inputs: days ("), "{read}");
        // A skill's section is a pod's agent's to write: not a name to give here.
        assert!(read.contains("- a skill (") && !read.contains("written by you each day"), "{read}");
    }

    #[test]
    fn a_change_for_the_apps_agent_waits_as_its_draft_and_a_new_one_takes_its_place() {
        let (dir, journal) = journal(Some(TEMPLATE));
        let said = propose(&journal, WANTED.trim_end(), Some("Otis")).unwrap();
        assert!(said.starts_with("Drafted. Nothing has changed yet") && said.contains("[my template](todayd:template)"), "{said}");
        assert_eq!(file(&dir), TEMPLATE);
        let waiting = merge::pending(dir.path(), AT).unwrap();
        assert_eq!(waiting.len(), 1);
        let kept = &waiting[0].1;
        assert_eq!((kept.by.as_deref(), kept.device.as_str(), kept.asked_in.as_deref(), kept.conflicts.len()), (Some("a1"), "Otis", None, 1));
        assert_eq!((kept.conflicts[0].block.as_str(), kept.conflicts[0].kept.as_str(), kept.conflicts[0].other.as_str()), ("", TEMPLATE, WANTED));
        assert!(read(&journal).unwrap().contains("A change you drafted waits"));

        // A second draft is against the template as it is, and the first is gone.
        let renamed = TEMPLATE.replace("## Today", "## This day");
        propose(&journal, &renamed, Some("Otis")).unwrap();
        let waiting = merge::pending(dir.path(), AT).unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].1.conflicts[0].other, renamed);
        assert_eq!(file(&dir), TEMPLATE);
    }

    #[test]
    fn a_change_outside_the_app_is_written_at_once() {
        let (dir, journal) = journal(Some(TEMPLATE));
        assert_eq!(propose(&journal, WANTED, None).unwrap(), "Changed the template daily. It shapes each new day from the next one on; today stays as it is.");
        assert_eq!(file(&dir), WANTED);
        assert!(merge::pending(dir.path(), AT).unwrap().is_empty());
    }

    #[test]
    fn a_draft_with_a_problem_or_nothing_to_change_is_not_kept() {
        let (dir, journal) = journal(Some(TEMPLATE));
        for drafts in [Some("Otis"), None] {
            assert!(propose(&journal, "  ", drafts).unwrap_err().contains("can't be empty"));
            assert!(propose(&journal, &"x".repeat(template::MAX_DRAFT + 1), drafts).unwrap_err().contains("at most"));
            assert!(propose(&journal, TEMPLATE, drafts).unwrap_err().contains("as it is"));
            let twice = propose(&journal, &format!("{TEMPLATE}\n<!-- section today -->\n## Again\n"), drafts).unwrap_err();
            assert!(twice.starts_with("The draft has problems, so it wasn't kept."), "{twice}");
            let entry = propose(&journal, "<!-- section a -->\n## A\n<!-- entry 09:00 -->\nNot a day.\n", drafts).unwrap_err();
            assert!(entry.starts_with("The draft has problems") && entry.contains("- line 3: This is an entry marker"), "{entry}");
        }
        assert_eq!(file(&dir), TEMPLATE);
        assert!(merge::pending(dir.path(), AT).unwrap().is_empty());
    }

    #[test]
    fn no_active_template_or_no_file_of_it_says_so() {
        let (_dir, missing) = journal(None);
        assert!(read(&missing).unwrap_err().contains("has no file"));
        assert!(propose(&missing, WANTED, Some("Otis")).unwrap_err().contains("has no file"));
        let dir = tempfile::tempdir().unwrap();
        let none = Journal::open(dir.path()).unwrap();
        assert!(read(&none).unwrap_err().starts_with("No template is active"));
        assert!(propose(&none, WANTED, None).unwrap_err().starts_with("No template is active"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_templates_line_endings_are_its_drafts() {
        let crlf = TEMPLATE.replace('\n', "\r\n");
        let (dir, journal) = journal(Some(&crlf));
        propose(&journal, WANTED, Some("Otis")).unwrap();
        let waiting = merge::pending(dir.path(), AT).unwrap();
        assert_eq!((waiting[0].1.conflicts[0].kept.as_str(), waiting[0].1.conflicts[0].other.as_str()), (crlf.as_str(), WANTED.replace('\n', "\r\n").as_str()));
        propose(&journal, WANTED, None).unwrap();
        assert_eq!(file(&dir), WANTED.replace('\n', "\r\n"));
    }
}

//! The tool that drafts a skill of mine (docs/areas/agent.md, "Skills of
//! mine"): a new one, or a change to one, a built-in one included, as a
//! file in the journal's `skills/` (the core's skills.rs).
//!
//! A skill is instructions the agent follows, so it never writes one: the
//! draft is kept as a suggestion beside the file (`.todayd/conflicts/`),
//! its text against the skill's as it is, and the file changes only when I
//! approve it where the skill opens in the app. The draft is put together
//! here from its parts and checked (`skills::problem`, and every tool it
//! names is one there is), so what I am shown always reads as a skill. A
//! new draft takes an earlier one's place. Reading a skill is `read_skill`.

use std::io;

use serde_json::{Value, json};
use todayd_core::skills;

use super::{Bounds, Checked, Lands, Tool, fields, object, template, text};
use crate::server::PodJournal;

/// The most a skill's instructions may be.
const MAX_BODY: usize = 12_000;
const MAX_LINE: usize = 400;

pub struct ProposeSkillChange;

#[derive(Debug, PartialEq, Eq)]
pub struct ProposeCall {
    skill: String,
    /// The skill's whole file as it should be.
    file: String,
    id: String,
    name: String,
}

/// The link that opens the skill `name` in the app (the app's
/// `skillOfLink`), built in or mine.
pub fn link(name: &str) -> String {
    format!("[the {name} skill](todayd:skill/{name})")
}

impl Tool for ProposeSkillChange {
    fn name(&self) -> &'static str {
        "propose_skill_change"
    }
    fn lands(&self) -> Lands {
        Lands::WaitsForMe
    }

    fn description(&self) -> &'static str {
        "Drafts a skill of mine: a new one, or a change to one I have (read it first with read_skill). Give every part, changed and unchanged. Nothing changes until I approve the draft where the skill opens."
    }

    fn input(&self) -> Value {
        object(
            json!({
                "name": { "type": "string", "description": "The skill's name: lowercase letters, digits and hyphens, as weekly-review. An existing skill's name changes that skill." },
                "title": { "type": "string", "description": "A few words for settings, as \"Review my week\"." },
                "description": { "type": "string", "description": "One line: what it does and when to use it, with a few things I might say. This is what you see in your list of skills." },
                "tools": { "type": "array", "items": { "type": "string" }, "description": "The tools it uses, by name, as you have them." },
                "instructions": { "type": "string", "description": "How to do it, as markdown, written to you (the agent), with \"I\" as me: the steps, what to look at, what the answer looks like." },
            }),
            &["name", "title", "description", "tools", "instructions"],
        )
    }

    /// In a thread I asked in: the draft is mine to ask for.
    fn needs_thread(&self) -> bool {
        true
    }

    fn check(&self, input: &Value, bounds: &Bounds) -> Result<Box<dyn Checked>, String> {
        let fields = fields(input, &["name", "title", "description", "tools", "instructions"], self.name())?;
        let line = |key: &str| -> Result<String, String> {
            let value = text(fields, key).map(str::trim).filter(|v| !v.is_empty()).ok_or_else(|| format!("propose_skill_change takes {key}"))?;
            if value.contains('\n') || value.len() > MAX_LINE {
                return Err(format!("{key} is one line, at most {MAX_LINE} characters"));
            }
            Ok(value.to_owned())
        };
        let (skill, title, description) = (line("name")?, line("title")?, line("description")?);
        let instructions = text(fields, "instructions").map(str::trim).filter(|v| !v.is_empty()).ok_or("propose_skill_change takes instructions")?;
        if instructions.len() > MAX_BODY {
            return Err(format!("Instructions are at most {MAX_BODY} characters: a skill is a page, not a manual"));
        }
        // A line of `---` alone would end the header early for another reader.
        if instructions.lines().next().is_some_and(|first| first.trim() == "---") {
            return Err("Instructions can't start with a line of ---".into());
        }
        let named = fields.get("tools").and_then(Value::as_array).ok_or("tools is a list of tool names, as [\"web_search\", \"fetch_page\"]")?;
        let mut tools = Vec::new();
        for tool in named {
            let tool = tool.as_str().unwrap_or_default();
            if super::find(tool).is_none() {
                return Err(format!("There is no tool named {tool:?}: name tools as you have them"));
            }
            if !tools.contains(&tool) {
                tools.push(tool);
            }
        }
        let file = format!("---\nname: {skill}\ntitle: {title}\ndescription: {description}\ntools: [{}]\n---\n\n{}\n", tools.join(", "), instructions.replace("\r\n", "\n"));
        if let Some(why) = skills::problem(&skill, &file) {
            return Err(why);
        }
        let (id, name) = template::drafter(bounds, self.name())?;
        Ok(Box::new(ProposeCall { skill, file, id, name }))
    }
}

impl Checked for ProposeCall {
    fn label(&self) -> String {
        format!("drafted the skill {}", self.skill)
    }

    fn run(&self, journal: &PodJournal) -> io::Result<String> {
        let path = skills::path(&self.skill);
        // What the skill opens as in the app: my file, the built-in one's
        // text until I have one, or nothing for a new skill.
        let kept = match journal.store.read(&path)? {
            Some((bytes, _)) => String::from_utf8_lossy(&bytes).into_owned(),
            None => skills::built_in_text(&self.skill).unwrap_or_default().to_owned(),
        };
        if kept.replace("\r\n", "\n") == self.file {
            return Ok("That is the skill as it is: nothing to change.".into());
        }
        let new = kept.is_empty();
        let other = if kept.contains("\r\n") { self.file.replace('\n', "\r\n") } else { self.file.clone() };
        template::keep_draft(journal, &path, kept, other, &self.id, &self.name)?;
        Ok(format!(
            "Drafted. Nothing has changed yet: {} waits for my approval where the skill opens. Tell me in a line what it does, and give me this link to it, exactly: {}. Until I approve it you {}.",
            if new { "the new skill" } else { "the change" },
            link(&self.skill),
            if new { "don't have it" } else { "have the skill as it was" },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use std::sync::{Arc, Mutex, atomic::AtomicBool};

    fn bounds(author: Option<&str>) -> Bounds {
        Bounds { today: NaiveDate::from_ymd_opt(2026, 11, 12).unwrap(), skills: skills::on(&[]), thread: Some(Arc::new(super::super::ThreadScope::new(&todayd_core::daylog::DayLog::parse("<!-- entry 09:00 -->\nhi\n").entries[0]))), given: Mutex::default(), private: Mutex::default(), fetched: Default::default(), own_links: Mutex::default(), sources: Default::default(), researched: AtomicBool::new(false), parts: Default::default(), closed: AtomicBool::new(false), round: (AtomicBool::new(true), AtomicBool::new(true)), tainted: AtomicBool::new(false), read_file: AtomicBool::new(false), read_mail: AtomicBool::new(false), note: None, reads_only: false, suggests_only: false, plan: Mutex::default(), ends: Mutex::default(), writes: Default::default(), author: author.map(str::to_owned), lazy: false, loaded: Mutex::default() }
    }

    fn draft() -> Value {
        json!({ "name": "weekly-review", "title": "Review my week", "description": "Look back at my week: what got done. Use it when I say \"review my week\".", "tools": ["list_days", "read_day", "read_day"], "instructions": "Read the last seven days.\r\n\r\n- Say what got done." })
    }

    #[test]
    fn a_draft_is_put_together_as_a_skills_file_and_checked() {
        let iris = bounds(Some("by a1 \"Iris\""));
        let call = super::super::check("propose_skill_change", &draft(), &iris).unwrap();
        assert_eq!(call.label(), "drafted the skill weekly-review");
        let file = "---\nname: weekly-review\ntitle: Review my week\ndescription: Look back at my week: what got done. Use it when I say \"review my week\".\ntools: [list_days, read_day]\n---\n\nRead the last seven days.\n\n- Say what got done.\n";
        assert!(format!("{call:?}").contains(&format!("file: {file:?}, id: \"a1\", name: \"Iris\"")), "{call:?}");
        // It reads back as the skill meant.
        let read = skills::parse(file, true).unwrap();
        assert_eq!((read.name.as_str(), read.tools.len(), read.body.as_str()), ("weekly-review", 2, "Read the last seven days.\n\n- Say what got done."));

        let with = |key: &str, value: Value| {
            let mut input = draft();
            input[key] = value;
            super::super::check("propose_skill_change", &input, &iris).err().unwrap_or_default()
        };
        assert!(with("name", json!("Weekly Review")).contains("lowercase"));
        assert!(with("name", json!("notes")).contains("tool's guide"));
        assert!(with("tools", json!(["read_day", "shell"])).contains("no tool named \"shell\""));
        assert!(with("tools", json!("read_day")).contains("a list"));
        assert!(with("description", json!("two\nlines")).contains("one line"));
        assert!(with("title", json!(" ")).contains("takes title"));
        assert!(with("instructions", json!("---\nname: x")).contains("can't start"));
        assert!(with("instructions", json!("x".repeat(MAX_BODY + 1))).contains("at most"));
        assert!(with("extra", json!(1)).contains("takes only"));
        // A built-in skill's name is fine: mine takes its place.
        assert!(with("name", json!("research")).is_empty());
        assert!(super::super::check("propose_skill_change", &draft(), &bounds(None)).unwrap_err().contains("only in an answer"));
        assert_eq!(ProposeSkillChange.lands(), Lands::WaitsForMe);
        assert!(!ProposeSkillChange.undoable());
        assert_eq!(link("weekly-review"), "[the weekly-review skill](todayd:skill/weekly-review)");
    }
}

//! Daily templates: markdown files in `.todayd/templates/` in the journal,
//! written in the day file's section format (docs/areas/templates.md, "Template
//! files"). The journal setting `template` names the active one.
//!
//! Only the sections are used. Text before the first section marker is notes
//! about the template, and a marker is read for `id`, `tool` and `color`
//! only: the other fields belong to a day.

use std::{
    collections::HashMap,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::{
    daylog::{self, DayLog, SectionFields},
    tools,
};

/// The colours a section can have (`color=<name>`), in the order sections
/// without one are given them (`fill_colors`). The editor draws each from
/// `--color-section-<name>` in index.css; other names get a neutral grey.
pub const COLORS: [&str; 10] = [
    "blue", "green", "amber", "purple", "teal", "red", "olive", "indigo", "orange", "pink",
];

/// The most lines of a section shown on a day: a tool or skill that fills
/// one is asked for no more (`FillInput::max_lines`), and the editor folds
/// what is over (`sections.ts`). The file keeps everything.
pub const SECTION_LINES: usize = 10;

/// The most sections a template has: the top of a day is a glance, and the
/// log starts below it. Checked when a template is saved (`check`); a
/// template that already has more still makes its days.
pub const MAX_SECTIONS: usize = 8;

/// The templates folder, relative to the journal root.
pub const DIR: &str = ".todayd/templates";

/// The starter template, created when it is picked in settings.
pub const STARTER: &str = "default";
const STARTER_TEXT: &str = "\
This is Todayd's daily template: each new day starts with the sections below.
A section is a `<!-- section <id> -->` line, a heading (its title), and the
text to start the day with. Text above the first section, like this, is not
copied. Change, reorder or remove sections freely; changes apply from the
next new day. Today shows the day's list from the week's plan: what you
write in it is kept there, and what you plan ahead is here when its day comes.

<!-- section today plugin=plan color=green -->
## Today
- [ ] 
";

/// Writes the starter template, unless a file of that name exists.
pub fn create_starter(root: &Path) -> io::Result<()> {
    match create(root, STARTER, STARTER_TEXT) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

/// Writes a new template `name` holding `text`; refused (`AlreadyExists`)
/// if a file of that name exists, so it never overwrites one. The name must
/// be checked first (`path`).
pub fn create(root: &Path, name: &str, text: &str) -> io::Result<()> {
    let dir = root.join(DIR);
    fs::create_dir_all(&dir)?;
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(dir.join(format!("{name}.md")))?;
    file.write_all(text.as_bytes())
}

/// The text a new template starts from: a copy of the template `from`, or
/// the starter's text when there is none to copy.
pub fn new_text(root: &Path, from: Option<&str>) -> Result<String, String> {
    let Some(from) = from else {
        return Ok(STARTER_TEXT.to_owned());
    };
    let path = path(root, from)?;
    match fs::read(&path) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| format!("Template {from}.md is not UTF-8 text")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(STARTER_TEXT.to_owned()),
        Err(e) => Err(format!("Template {from}.md can't be read: {e}")),
    }
}

/// The file of the template `name`, after checking the name, so a path
/// built from it stays in the templates folder.
pub fn path(root: &Path, name: &str) -> Result<PathBuf, String> {
    if !daylog::is_name(name) {
        return Err(format!("Template name \"{name}\" should be lowercase letters, digits and hyphens"));
    }
    Ok(root.join(DIR).join(format!("{name}.md")))
}

#[derive(Debug, PartialEq, Eq)]
pub struct Template {
    pub sections: Vec<TemplateSection>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TemplateSection {
    /// `id`, `tool` and `color` from the marker; everything else default.
    pub fields: SectionFields,
    /// The section's first line if it is a heading (with its `\n`), else empty.
    pub heading: String,
    /// The text under the heading: a plain section's starting text, ignored
    /// for a tool; for a skill, what I ask of it.
    pub body: String,
}

/// The templates in the journal at `root`, by name (the file name without
/// `.md`), sorted. Only regular `.md` files whose name is `[a-z0-9-]+` count.
pub fn list(root: &Path) -> Vec<String> {
    let Ok(items) = fs::read_dir(root.join(DIR)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = items
        .flatten()
        .filter(|item| item.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|item| item.file_name().into_string().ok())
        .filter_map(|name| Some(name.strip_suffix(".md")?.to_owned()))
        .filter(|name| daylog::is_name(name))
        .collect();
    names.sort();
    names
}

/// Reads and checks the template `name`. The error is a warning in plain
/// words for the settings panel; a day is then created without sections.
pub fn load(root: &Path, name: &str) -> Result<Template, String> {
    let path = path(root, name)?;
    let text = match fs::read(&path) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| format!("Template {name}.md is not UTF-8 text"))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(format!(
                "Template {name}.md is not in {DIR}: pick another template, or edit this one to create it"
            ));
        }
        Err(e) => return Err(format!("Template {name}.md can't be read: {e}")),
    };
    let mut template = parse(&text).map_err(|problem| format!("Template {name}.md: {problem}"))?;
    // A template from before the week's plan still names the tool that showed the week's list on each
    // day ("This week"). The list is on the plan's page now: new days leave that section out, with
    // nothing said, and the template's file stays as I wrote it (the developer, 2026-12-27).
    template.sections.retain(|section| section.fields.runs.as_deref() != Some(crate::plans::OLD_WEEK_TOOL));
    Ok(template)
}

/// Gives each section of the template `name` without a colour one, and
/// saves the template with them: the section's colour on `today` (id and
/// colour of today's sections) if it has one there, else the first in
/// `COLORS` that neither today nor the template uses; once all are used
/// they repeat. Only those marker lines change. A missing template or one
/// that changes meanwhile is left alone.
pub fn fill_colors(root: &Path, name: &str, today: &[(String, Option<String>)]) -> Result<(), String> {
    edit_markers(root, name, |markers| {
        let mut used: Vec<&str> = today.iter().filter_map(|(_, c)| c.as_deref()).collect();
        let template_colors: Vec<String> = markers.iter().filter_map(|f| f.color.clone()).collect();
        used.extend(template_colors.iter().map(String::as_str));
        let mut next = 0;
        for fields in markers.iter_mut().filter(|f| f.color.is_none()) {
            let kept = today.iter().find(|(id, _)| *id == fields.id).and_then(|(_, c)| c.clone());
            let color = kept.unwrap_or_else(|| {
                let color = COLORS.iter().find(|c| !used.contains(c)).copied().unwrap_or_else(|| {
                    next += 1;
                    COLORS[(next - 1) % COLORS.len()]
                });
                used.push(color);
                color.to_owned()
            });
            fields.color = Some(color);
        }
    })
}

/// Sets the colour of section `id` in the template `name` (a colour picked
/// on today's header bar) and saves the template. A template without that
/// section is left alone.
pub fn set_color(root: &Path, name: &str, id: &str, color: &str) -> Result<(), String> {
    edit_markers(root, name, |markers| {
        if let Some(fields) = markers.iter_mut().find(|f| f.id == id) {
            fields.color = Some(color.to_owned());
        }
    })
}

/// Lets `edit` change the template's section markers, then writes back the
/// marker lines that changed, each keeping its line ending, and nothing
/// else. Markers after an entry marker aren't sections and aren't given.
fn edit_markers(root: &Path, name: &str, edit: impl FnOnce(&mut Vec<SectionFields>)) -> Result<(), String> {
    let path = path(root, name)?;
    let note = crate::journal::read_text(&path).map_err(|e| e.message)?;
    if note.mtime.is_none() {
        return Ok(());
    }
    let lines: Vec<&str> = note.content.split_inclusive('\n').collect();
    let mut at = Vec::new();
    let mut markers = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if daylog::is_marker(line) {
            break;
        }
        if let Some(fields) = daylog::parse_section_marker(line) {
            at.push(i);
            markers.push(fields);
        }
    }
    let before = markers.clone();
    edit(&mut markers);
    if markers == before {
        return Ok(());
    }
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
    for ((i, old), new) in at.iter().zip(&before).zip(&markers) {
        if old != new {
            let eol = &lines[*i][lines[*i].trim_end_matches(['\r', '\n']).len()..];
            out[*i] = format!("{}{eol}", daylog::section_marker_line(new));
        }
    }
    crate::journal::write_text(&path, &out.concat(), note.mtime, false).map(|_| ()).map_err(|e| e.message)
}

/// A problem in a template's text: the line it is on (from 1) and what to
/// do about it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub line: usize,
    pub message: String,
    /// New days get no sections from a file with this problem (a repeated
    /// id, an entry marker). Otherwise the problem is text that does
    /// nothing, which the editor won't save but a file may hold.
    pub breaks_days: bool,
}

/// Every problem in a template's text, in line order. The template editor
/// saves only text without problems; `load` refuses a file with one that
/// `breaks_days`.
pub fn check(text: &str) -> Vec<Problem> {
    check_in(None, text)
}

/// `check`, for a template of the journal at `root`: its own skills are
/// names a section can use.
pub fn check_in(root: Option<&Path>, text: &str) -> Vec<Problem> {
    let find = |name: &str| match root {
        Some(root) => tools::find_in(root, name),
        None => tools::find(name),
    };
    let mut problems = Vec::new();
    // Each id with the line of its first section.
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut in_entries = false;
    // Why text under the open section's heading would do nothing, until
    // that is flagged; and whether the next line may be that heading.
    let mut unused: Option<String> = None;
    let mut heading_next = false;
    // Read line by line as `DayLog::parse` does: section markers after an
    // entry marker would be part of that entry.
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let line_no = i + 1;
        if daylog::is_marker(line) {
            in_entries = true;
            problems.push(Problem {
                line: line_no,
                message: "This is an entry marker; a template holds sections only, so remove this line".to_owned(),
                breaks_days: true,
            });
        } else if !in_entries && let Some(fields) = daylog::parse_section_marker(line) {
            unused = fields.runs.as_deref().and_then(|name| match find(name) {
                None if name == crate::plans::OLD_WEEK_TOOL => Some(format!("{name} is gone (the week's list is on the Plan page): new days leave this section out, so it can be removed")),
                None => Some(format!("no tool or skill is named {name}")),
                Some(tool) if !tool.uses_template_text() => Some(format!("{} ignores it", tool.title())),
                Some(_) => None,
            });
            // Inputs its tool doesn't take, or values that don't fit; and
            // one written after the colour, where it isn't read.
            if let Some(tool) = fields.runs.as_deref().and_then(find) {
                let misplaced = fields.rest.split(' ').filter(|word| daylog::input_word(word).is_some()).map(|word| format!("{word} isn't read here: put it right after plugin={}", tool.name()));
                for message in tools::inputs::problems(&*tool, &fields.inputs).into_iter().chain(misplaced) {
                    problems.push(Problem { line: line_no, message, breaks_days: false });
                }
            }
            heading_next = true;
            match ids.get(&fields.id) {
                Some(first) => problems.push(Problem {
                    line: line_no,
                    message: format!("The id \"{}\" is also used on line {first}; give this section another id", fields.id),
                    breaks_days: true,
                }),
                None => {
                    ids.insert(fields.id, line_no);
                    if ids.len() == MAX_SECTIONS + 1 {
                        problems.push(Problem {
                            line: line_no,
                            message: format!("A template has at most {MAX_SECTIONS} sections; remove this one or another"),
                            breaks_days: false,
                        });
                    }
                }
            }
        } else if !in_entries {
            let heading = heading_next && !daylog::split_heading(line).0.is_empty();
            heading_next = false;
            if !heading
                && !line.trim().is_empty()
                && let Some(why) = unused.take()
            {
                problems.push(Problem {
                    line: line_no,
                    message: format!(
                        "Text here isn't used: {why}. Remove it, or move it into a section that names none"
                    ),
                    breaks_days: false,
                });
            }
        }
    }
    problems
}

/// The sections of a template's text. New days are written with `\n` line
/// endings, so `\r\n` in the template becomes `\n`.
fn parse(text: &str) -> Result<Template, String> {
    let text = text.replace("\r\n", "\n");
    if let Some(problem) = check(&text).into_iter().find(|p| p.breaks_days) {
        return Err(format!("line {}: {}", problem.line, problem.message));
    }
    let sections = DayLog::parse(&text)
        .sections
        .into_iter()
        .map(|section| {
            let (heading, body) = daylog::split_heading(&section.body);
            TemplateSection {
                fields: SectionFields {
                    id: section.fields.id,
                    runs: section.fields.runs,
                    inputs: section.fields.inputs,
                    color: section.fields.color,
                    ..Default::default()
                },
                heading: heading.to_owned(),
                body: body.to_owned(),
            }
        })
        .collect();
    Ok(Template { sections })
}

/// The link an agent gives to the template's editor (the app's
/// `TEMPLATE_LINK`).
pub const LINK: &str = "[my template](todayd:template)";

/// The most text a template an agent drafts may be.
pub const MAX_DRAFT: usize = 16_000;

/// What an agent is told when the journal has no active template.
pub const NONE_ACTIVE: &str = "No template is active in this journal: I pick one in settings, under Day, and then you can change it.";

/// What a section can name, with its inputs, for an agent that drafts a
/// change to my template: a line for each tool, and for each built-in
/// skill when `skills`.
pub fn names_listed(skills: bool) -> String {
    let mut listed = String::new();
    for (name, title, skill) in tools::names() {
        if skill && !skills {
            continue;
        }
        let Some(tool) = tools::find(name) else { continue };
        let takes: Vec<String> = tools::inputs::of(&*tool).iter().map(|i| format!("{} ({})", i.key, i.help)).collect();
        let what = if skill {
            let when = crate::skills::skill(name).map_or("", |s| s.description.as_str());
            format!("skill, written by you each day: {when} The text under the section's heading is what it is asked")
        } else {
            "tool, no model".to_owned()
        };
        listed.push_str(&format!("- {name} (\"{title}\"; {what}). Inputs: {}\n", takes.join("; ")));
    }
    listed
}

/// The active template `name`, whose file holds `text`, as an agent reads
/// it before drafting a change: the file, whether a draft of its own
/// `waits` for me, and what a section can name. `pod` says whether the
/// journal has a pod, whose agent writes a skill's section each morning:
/// without one a skill is no name to give a section.
pub fn read_as(name: &str, text: &str, waits: bool, pod: bool) -> String {
    let waiting = if waits { "\nA change you drafted waits for my approval there: a new draft takes its place.\n" } else { "" };
    let skills = if pod {
        String::new()
    } else {
        let named: Vec<&str> = tools::names().into_iter().filter(|(_, _, skill)| *skill).map(|(name, _, _)| name).collect();
        format!("- a skill ({}): written each morning by a pod's agent, which this journal doesn't have. Leave a section that names one as it is, and don't add one.\n", named.join(", "))
    };
    format!(
        "<template name=\"{name}\">\n{text}</template>\n{waiting}\nWhat a section can name, as plugin=<name> on its marker, its inputs right after as key=value with no spaces:\n{}- nothing: a heading I write under, with the text below it as the day's starting text.\n{skills}\nAt most {} sections. Each id is its own, lowercase letters, digits and hyphens; keep a section's id when you rename or move it, as the id carries its content from day to day. Colours: {}.",
        names_listed(pod),
        MAX_SECTIONS,
        COLORS.join(", "),
    )
}

/// The whole template an agent drafts, `wanted`, as it is kept: its line
/// endings `\n` and its last line ended; or why it can't be one.
pub fn draft_text(wanted: &str) -> Result<String, String> {
    if wanted.trim().is_empty() {
        return Err("text is the whole template as it should be: it can't be empty".into());
    }
    if wanted.len() > MAX_DRAFT {
        return Err(format!("A template is short: at most {MAX_DRAFT} characters"));
    }
    let mut text = wanted.replace("\r\n", "\n");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

/// Why a draft isn't kept, for the agent to correct: it is the template
/// as it is (`now`), or has a problem the editor would refuse (`check`).
/// `None` if it can be kept.
pub fn draft_refused(now: &str, draft: &str) -> Option<String> {
    if now.replace("\r\n", "\n") == draft {
        return Some("That is the template as it is: nothing to change.".into());
    }
    let problems = check(draft);
    if problems.is_empty() {
        return None;
    }
    let listed: String = problems.iter().map(|p| format!("- line {}: {}\n", p.line, p.message)).collect();
    Some(format!("The draft has problems, so it wasn't kept. Correct them and call propose_template_change again:\n{listed}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn what_a_section_can_name_is_listed_with_its_inputs_for_an_agent() {
        let listed = names_listed(true);
        assert!(listed.contains("- calendar (\"Calendar\"; tool, no model). Inputs: days ("), "{listed}");
        assert!(listed.contains("- stocks (\"Markets\"; tool, no model). Inputs: symbols ("), "{listed}");
        assert!(listed.contains("- yesterday (\"Summary of yesterday\"; skill, written by you each day"), "{listed}");
        assert!(listed.lines().all(|l| l.contains("lines (")), "{listed}");
        // Without a pod no skill is a name to give: the template says so in a line.
        assert!(!names_listed(false).contains("yesterday") && names_listed(false).contains("- calendar ("));
        let read = read_as("default", "<!-- section a -->\n## A\n", true, false);
        assert!(read.starts_with("<template name=\"default\">\n<!-- section a -->\n## A\n</template>\n\nA change you drafted waits"), "{read}");
        assert!(read.contains("- a skill (research, yesterday): written each morning by a pod's agent") && !read.contains("written by you each day"), "{read}");
        let read = read_as("default", "<!-- section a -->\n## A\n", false, true);
        assert!(!read.contains("waits for my approval") && read.contains("written by you each day") && !read.contains("- a skill ("), "{read}");
    }

    #[test]
    fn a_draft_is_the_whole_template_and_one_the_editor_would_take() {
        assert_eq!(draft_text("<!-- section a -->\r\n## A").unwrap(), "<!-- section a -->\n## A\n");
        assert!(draft_text("  ").unwrap_err().contains("can't be empty"));
        assert!(draft_text(&"x".repeat(MAX_DRAFT + 1)).unwrap_err().contains("at most"));
        let now = "<!-- section a -->\r\n## A\r\n";
        assert!(draft_refused(now, "<!-- section a -->\n## A\n").unwrap().contains("as it is"));
        assert_eq!(draft_refused(now, "<!-- section a -->\n## A\n\n<!-- section b -->\n## B\n"), None);
        let twice = draft_refused(now, "<!-- section a -->\n## A\n\n<!-- section a -->\n## B\n").unwrap();
        assert!(twice.starts_with("The draft has problems") && twice.contains("- line 4: "), "{twice}");
    }

    fn journal_with(templates: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join(DIR)).unwrap();
        for (name, text) in templates {
            fs::write(dir.path().join(DIR).join(name), text).unwrap();
        }
        dir
    }

    #[test]
    fn a_template_gives_its_sections_with_layout_fields_only() {
        let dir = journal_with(&[(
            "workday.md",
            "Notes about this template.\r\n\
             <!-- section weekly plugin=plan filled 07:00 hidden -->\r\n\
             ## Weekly todo\r\n\
             <!-- section intentions color=green -->\r\n\
             ## Intentions for today\r\n\
             - [ ] \r\n\
             <!-- section bare -->\r\n\
             no heading here\r\n",
        )]);
        let template = load(dir.path(), "workday").unwrap();
        let ids: Vec<_> = template.sections.iter().map(|s| s.fields.id.as_str()).collect();
        assert_eq!(ids, ["weekly", "intentions", "bare"]);

        let weekly = &template.sections[0];
        assert_eq!(weekly.fields.runs.as_deref(), Some("plan"));
        assert_eq!((weekly.fields.filled.as_deref(), weekly.fields.hidden), (None, false));
        assert_eq!((weekly.heading.as_str(), weekly.body.as_str()), ("## Weekly todo\n", ""));

        let intentions = &template.sections[1];
        assert_eq!(intentions.fields.color.as_deref(), Some("green"));
        assert_eq!(intentions.body, "- [ ] \n");

        assert_eq!((template.sections[2].heading.as_str(), template.sections[2].body.as_str()), ("", "no heading here\n"));
    }

    #[test]
    fn sections_without_a_colour_get_unused_ones_and_only_their_markers_change() {
        let text = "Notes.\r\n\
                    <!-- section weekly plugin=plan -->\r\n\
                    ## Weekly\r\n\
                    <!-- section notes color=blue -->\r\n\
                    ## Notes\r\n\
                    <!-- section markets plugin=stocks rest-field -->\r\n\
                    ## Markets\r\n";
        let dir = journal_with(&[("t.md", text)]);
        // Markets is on today in purple; Weekly takes the first colour not in use.
        fill_colors(dir.path(), "t", &[("x".into(), Some("green".into())), ("markets".into(), Some("purple".into()))]).unwrap();
        let written = fs::read_to_string(dir.path().join(DIR).join("t.md")).unwrap();
        assert_eq!(
            written,
            text.replace("plan -->", "plan color=amber -->")
                .replace("stocks rest-field", "stocks color=purple rest-field")
        );

        // Nothing to give: the file is left as it is.
        let before = fs::metadata(dir.path().join(DIR).join("t.md")).unwrap().modified().unwrap();
        fill_colors(dir.path(), "t", &[]).unwrap();
        assert_eq!(fs::metadata(dir.path().join(DIR).join("t.md")).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn colours_repeat_once_all_are_used_and_a_picked_one_is_saved() {
        let text: String = (0..12).map(|i| format!("<!-- section s{i} -->\n")).collect();
        let dir = journal_with(&[("t.md", &text)]);
        fill_colors(dir.path(), "t", &[]).unwrap();
        let colors: Vec<_> = load(dir.path(), "t").unwrap().sections.into_iter().map(|s| s.fields.color.unwrap()).collect();
        assert_eq!(colors[..10], COLORS.map(String::from));
        assert_eq!(colors[10..], ["blue", "green"]);

        set_color(dir.path(), "t", "s3", "pink").unwrap();
        set_color(dir.path(), "t", "missing", "pink").unwrap();
        let template = load(dir.path(), "t").unwrap();
        assert_eq!(template.sections[3].fields.color.as_deref(), Some("pink"));
        assert_eq!(template.sections[4].fields.color.as_deref(), Some("teal"));
    }

    #[test]
    fn broken_templates_are_reported() {
        let dir = journal_with(&[
            ("twice.md", "<!-- section a -->\n# A\n<!-- section a -->\n# A again\n"),
            ("entries.md", "<!-- section a -->\n# A\n<!-- entry 09:00 -->\nhi\n"),
            ("binary.md", ""),
        ]);
        fs::write(dir.path().join(DIR).join("binary.md"), [0xff, 0xfe, 0x00]).unwrap();
        for name in ["twice", "entries", "binary", "missing", "../x", "Workday"] {
            let problem = load(dir.path(), name).unwrap_err();
            assert!(!problem.is_empty(), "{name}");
        }
        assert!(load(dir.path(), "twice").unwrap_err().contains("line 3: The id \"a\" is also used on line 1"));
    }

    #[test]
    fn check_finds_every_problem_with_its_line() {
        let text = "Notes\r\n\
                    <!-- section a plugin=stocks -->\r\n\
                    # A\r\n\
                    <!-- section b -->\r\n\
                    <!-- section a -->\r\n\
                    <!-- section b -->\r\n\
                    <!-- entry 09:00 -->\r\n\
                    <!-- section b -->\r\n";
        let problems: Vec<_> = check(text).into_iter().map(|p| (p.line, p.message)).collect();
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert_eq!(problems[0].0, 5);
        assert!(problems[0].1.contains("\"a\" is also used on line 2"));
        assert_eq!(problems[1].0, 6);
        assert!(problems[1].1.contains("\"b\" is also used on line 4"));
        assert_eq!(problems[2].0, 7);
        assert!(problems[2].1.contains("entry marker"));
        // Unknown tools and look-alike lines don't stop new days; text
        // under an unknown tool does nothing.
        assert!(check("<!-- section a plugin=nope -->\n<!-- section p -->\n<!-- section A -->\n").is_empty());
        let problems = check("<!-- section a plugin=nope -->\n# A\nhello\n");
        assert_eq!((problems[0].line, problems[0].breaks_days), (3, false));
        assert!(problems[0].message.contains("no tool or skill is named nope"));

        // Text a tool ignores: flagged once per section, at its first line.
        let text = "<!-- section m plugin=stocks -->\n## Markets\n\nnot used\nnor this\n\
                    <!-- section w plugin=plan -->\n## Weekly\n- [ ] \n\
                    <!-- section p -->\n## Plain\nstarting text\n\
                    <!-- section c plugin=calendar -->\n\n";
        let problems: Vec<_> = check(text).into_iter().map(|p| (p.line, p.message)).collect();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].0, 4);
        assert!(problems[0].1.contains("Markets ignores it"));
        // Without a heading, the first line is already text.
        assert_eq!(check("<!-- section m plugin=stocks -->\nS&P\n")[0].line, 2);
        // A file with only unused text still gives new days its sections.
        let dir = journal_with(&[("unused.md", "<!-- section m plugin=stocks -->\n## Markets\nS&P\n")]);
        assert_eq!(load(dir.path(), "unused").unwrap().sections.len(), 1);
    }

    #[test]
    fn a_section_of_the_tool_that_showed_the_weeks_list_is_left_out_of_new_days() {
        let dir = journal_with(&[("old.md", "<!-- section weekly plugin=weekly-todo color=blue -->\n## This week\n- [ ] \n<!-- section today plugin=plan -->\n## Today\n- [ ] \n")]);
        let ids: Vec<_> = load(dir.path(), "old").unwrap().sections.into_iter().map(|s| s.fields.id).collect();
        assert_eq!(ids, ["today"]);
        // The editor says why, at the section's first line of text.
        let problems = check("<!-- section weekly plugin=weekly-todo -->\n## This week\n- [ ] \n");
        assert_eq!((problems.len(), problems[0].breaks_days), (1, false));
        assert!(problems[0].message.contains("is gone (the week's list is on the Plan page)"), "{}", problems[0].message);
    }

    #[test]
    fn the_starter_is_a_valid_template_and_never_overwrites() {
        let dir = TempDir::new().unwrap();
        create_starter(dir.path()).unwrap();
        let ids: Vec<_> = load(dir.path(), STARTER).unwrap().sections.into_iter().map(|s| s.fields.id).collect();
        assert_eq!(ids, ["today"]);
        let path = dir.path().join(DIR).join("default.md");
        fs::write(&path, "mine").unwrap();
        create_starter(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "mine");
    }

    #[test]
    fn a_new_template_copies_another_or_the_starter_and_never_overwrites() {
        let dir = journal_with(&[("workday.md", "<!-- section a -->\n# A\n")]);
        let copy = new_text(dir.path(), Some("workday")).unwrap();
        create(dir.path(), "weekend", &copy).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join(DIR).join("weekend.md")).unwrap(), copy);
        assert_eq!(new_text(dir.path(), Some("missing")).unwrap(), STARTER_TEXT);
        assert_eq!(new_text(dir.path(), None).unwrap(), STARTER_TEXT);
        assert!(new_text(dir.path(), Some("../x")).is_err());

        let refused = create(dir.path(), "workday", "new").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(dir.path().join(DIR).join("workday.md")).unwrap(), "<!-- section a -->\n# A\n");
    }

    #[test]
    fn template_paths_stay_in_the_templates_folder() {
        let root = Path::new("/j");
        assert_eq!(path(root, "work-day2").unwrap(), root.join(DIR).join("work-day2.md"));
        for bad in ["../x", "a/b", "Work", "", "a.md"] {
            assert!(path(root, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn list_names_the_usable_template_files() {
        let dir = journal_with(&[("workday.md", ""), ("weekend.md", ""), ("Odd Name.md", ""), ("notes.txt", "")]);
        fs::create_dir(dir.path().join(DIR).join("folder.md")).unwrap();
        assert_eq!(list(dir.path()), ["weekend", "workday"]);
        assert!(list(TempDir::new().unwrap().path()).is_empty());
    }

    #[test]
    fn a_template_has_only_so_many_sections() {
        let sections = |n: usize| (1..=n).map(|i| format!("<!-- section s{i} -->\n## S{i}\n")).collect::<String>();
        assert!(check(&sections(MAX_SECTIONS)).is_empty());
        let problems = check(&sections(MAX_SECTIONS + 2));
        // Said once, where the first one over is; days are still made from it.
        assert_eq!(problems.len(), 1);
        assert_eq!((problems[0].line, problems[0].breaks_days), (MAX_SECTIONS * 2 + 1, false));
        assert!(problems[0].message.contains(&format!("at most {MAX_SECTIONS} sections")), "{}", problems[0].message);
    }

    #[test]
    fn a_sections_inputs_are_read_and_checked() {
        let text = "<!-- section week plugin=calendar days=7 lines=12 color=green -->\n## Week\n<!-- section asia plugin=stocks symbols=^N225,^KS11 -->\n## Asia\n";
        assert!(check(text).is_empty(), "{:?}", check(text));
        let dir = journal_with(&[("t.md", text)]);
        let template = load(dir.path(), "t").unwrap();
        assert_eq!(template.sections[0].fields.inputs, [("days".to_owned(), "7".to_owned()), ("lines".to_owned(), "12".to_owned())]);
        assert_eq!(template.sections[1].fields.inputs, [("symbols".to_owned(), "^N225,^KS11".to_owned())]);

        // Each problem on its marker's line; days are still made from it.
        let bad = "<!-- section a plugin=calendar days=99 -->\n## A\n<!-- section b plugin=stocks days=2 -->\n## B\n<!-- section c plugin=calendar color=red days=3 -->\n## C\n";
        let problems = check(bad);
        assert_eq!(problems.iter().map(|p| (p.line, p.breaks_days)).collect::<Vec<_>>(), [(1, false), (3, false), (5, false)]);
        assert!(problems[0].message.contains("days is a number from 1 to 14"), "{}", problems[0].message);
        assert!(problems[1].message.contains("takes no input named days"), "{}", problems[1].message);
        assert!(problems[2].message.contains("put it right after plugin=calendar"), "{}", problems[2].message);
    }
}

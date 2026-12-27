//! The week's plan (docs/areas/plan.md): one file per calendar week,
//! `plans/<the week's first day>.md`, written as the top of a day is: a
//! section for the week's list (`week`) and one for each of its days, whose
//! id is its date. One parser reads both (`daylog.rs`), and the app draws
//! the plan's cards as it draws a day's sections.
//!
//! The plan is where the week's list and each day's list are kept. One
//! section at the top of today shows it: the one filled by `plan`, today's
//! list. The week's own list is on the plan's page only. While it is today a
//! change on either side is written to the other (`changed_in_day`,
//! `changed_in_plan`); a day that has ended keeps its sections as they
//! were. Pure text here; the files are read and written in `journal.rs`.

use chrono::{Days, NaiveDate, Weekday};

use crate::daylog::{DayLog, Section, SectionFields};

/// The folder of the plans in a journal.
pub const FOLDER: &str = "plans";

/// The id of the section that holds the week's list.
pub const WEEK: &str = "week";

/// The tool whose section on a day held the week's list until 2026-12-27,
/// copied from day to day. It is gone: the week's list is on the plan's
/// page only. A week's first plan still starts from such a section left on
/// today (`seeded`), so the list written there isn't lost.
pub const OLD_WEEK_TOOL: &str = "weekly-todo";

/// The tool whose section on a day shows that day's list.
pub const DAY_TOOL: &str = "plan";

/// What an empty list starts with: one box to write by.
const START: &str = "- [ ] ";

/// The first day of the week `date` is in, for weeks that start on `week_start`.
pub fn first_day(date: NaiveDate, week_start: Weekday) -> NaiveDate {
    date.week(week_start).first_day()
}

/// The seven days of the week that starts on `first`.
pub fn days(first: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    (0..7).filter_map(move |i| first.checked_add_days(Days::new(i)))
}

/// Where the plan of the week that starts on `week` (`YYYY-MM-DD`) is in the journal.
pub fn path(week: &str) -> String {
    format!("{FOLDER}/{week}.md")
}

/// The week a plan's file is for, by its first day, if `path` is a plan's.
pub fn week_of(path: &str) -> Option<&str> {
    let week = path.strip_prefix(FOLDER)?.strip_prefix('/')?.strip_suffix(".md")?;
    crate::journal::parse_date(week).ok().map(|_| week)
}

fn date_id(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

fn new_section(id: String, title: &str, color: &str) -> Section {
    Section::new(SectionFields { id, color: Some(color.to_owned()), ..Default::default() }, &format!("## {title}\n"), START, "\n")
}

/// The sections a plan has, in order: the week's list, then its days.
fn wanted(first: NaiveDate) -> Vec<Section> {
    let mut sections = vec![new_section(WEEK.to_owned(), "This week", "blue")];
    sections.extend(days(first).map(|day| new_section(date_id(day), &day.format("%A, %b %-d").to_string(), "green")));
    sections
}

/// A new plan for the week that starts on `first`: every list empty.
pub fn skeleton(first: NaiveDate) -> String {
    DayLog { preamble: String::new(), sections: wanted(first), entries: Vec::new() }.to_text()
}

/// The plan `text` with every section its week has, each one's list held
/// to `rows`: a section that is missing (a file written by hand, or cut
/// short) is put in, empty, the others in their order and anything else
/// after them; a list with a plain line, a blank one or nothing at all is
/// made boxes. A whole plan of boxes comes back as it is, byte for byte.
pub fn complete(text: &str, first: NaiveDate) -> String {
    let wanted = wanted(first);
    let ids: Vec<String> = wanted.iter().map(|w| w.fields.id.clone()).collect();
    let has = |log: &DayLog, id: &str| log.sections.iter().any(|s| s.fields.id == id);
    let whole = if wanted.iter().all(|w| has(&DayLog::parse(text), &w.fields.id)) {
        text.to_owned()
    } else {
        // A last line without its line break would run into the marker put after it.
        let ended = if text.is_empty() || text.ends_with('\n') { text.to_owned() } else { format!("{text}\n") };
        let mut log = DayLog::parse(&ended);
        let mut sections = Vec::new();
        for want in wanted {
            match log.sections.iter().position(|s| s.fields.id == want.fields.id) {
                Some(i) => sections.push(log.sections.remove(i)),
                None => sections.push(want),
            }
        }
        sections.append(&mut log.sections);
        log.sections = sections;
        log.to_text()
    };
    let mut log = DayLog::parse(&whole);
    let loose: Vec<(String, String)> = log
        .sections
        .iter()
        .filter(|s| ids.contains(&s.fields.id))
        .map(|s| (s.fields.id.clone(), s.content().replace("\r\n", "\n"), rows(s.content())))
        .filter(|(_, written, rows)| written.trim_end_matches('\n') != rows)
        .map(|(id, _, rows)| (id, rows))
        .collect();
    if loose.is_empty() {
        return whole;
    }
    for (id, rows) in loose {
        set_list(&mut log, &id, &rows);
    }
    log.to_text()
}

/// Puts `content`, as `rows`, under the heading of the plan's section `id`,
/// with no blank line after it: a plan's list is its rows and nothing
/// else. False if the plan has no such section.
fn set_list(log: &mut DayLog, id: &str, content: &str) -> bool {
    if !log.set_section_content(id, &rows(content)) {
        return false;
    }
    if let Some(section) = log.sections.iter_mut().find(|s| s.fields.id == id) {
        let eol = if section.marker.ends_with("\r\n") { "\r\n" } else { "\n" };
        section.body = format!("{}{eol}", section.body.trim_end_matches(['\n', '\r']));
    }
    true
}

/// A line of a list as a row of the plan: its indent, a box, its words. A
/// plain line and a bullet get a box, a box keeps its tick; `None` for a
/// line with nothing on it.
fn row(line: &str) -> Option<String> {
    let rest = line.trim_start();
    if rest.is_empty() {
        return None;
    }
    let indent = &line[..line.len() - rest.len()];
    let item = ["- ", "* ", "+ "].iter().find_map(|bullet| rest.strip_prefix(bullet)).unwrap_or(if matches!(rest, "-" | "*" | "+") { "" } else { rest });
    let (tick, words) = match item.get(..3) {
        Some("[ ]") => (' ', &item[3..]),
        Some("[x]" | "[X]") => ('x', &item[3..]),
        _ => (' ', item),
    };
    Some(format!("{indent}- [{tick}] {}", words.trim()))
}

/// A list as the plan keeps it (the developer, 2026-12-27: "enforce the
/// type of each row to only begin with `- [ ]`. When the day has no rows,
/// it should always fill with one `- [ ]` as a placeholder"): every line a
/// box, blank lines gone, and one empty box when nothing is left. The
/// plan's page holds its text to the same (`src/planrows.ts`).
pub fn rows(content: &str) -> String {
    let rows: Vec<String> = content.lines().filter_map(row).collect();
    if rows.is_empty() { START.to_owned() } else { rows.join("\n") }
}

/// A list's text as it is compared and carried between a plan and a day:
/// its `rows`, `\n` between them.
pub fn normal(content: &str) -> String {
    rows(content)
}

/// Whether a list holds nothing written: no line but empty ones and bare
/// bullets or boxes.
pub fn is_blank(content: &str) -> bool {
    content.lines().all(|line| matches!(line.trim(), "" | "-" | "*" | "+" | "- [ ]" | "* [ ]" | "+ [ ]" | "- [x]" | "- [X]"))
}

/// The list under the heading of the section `id` of the plan (or the day)
/// `text`, `normal`; `None` if it has no such section.
pub fn block(text: &str, id: &str) -> Option<String> {
    DayLog::parse(text).sections.iter().find(|s| s.fields.id == id).map(|s| normal(s.content()))
}

/// The plan `text` with `content` as the list of its section `id`; `None`
/// if it has no such section.
pub fn with_block(text: &str, id: &str, content: &str) -> Option<String> {
    let mut log = DayLog::parse(text);
    set_list(&mut log, id, content).then(|| log.to_text())
}

/// The plan `text` with `line` added to the list of its section `id`, in
/// the place of an empty box if the list ends with one; `None` if it has no
/// such section.
pub fn with_line(text: &str, id: &str, line: &str) -> Option<String> {
    let list = block(text, id)?;
    let mut lines: Vec<&str> = list.lines().collect();
    if lines.last().is_some_and(|last| is_blank(last)) {
        lines.pop();
    }
    lines.push(line);
    with_block(text, id, &lines.join("\n"))
}

/// A change to one line of a list (`with_item`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemChange {
    /// Ticks its box, or unticks it.
    Done(bool),
    /// New words, its box as it was.
    Words(String),
    Delete,
}

/// Where a list line's words start, after its indent, bullet and box, and
/// whether it has a box.
fn words_at(line: &str) -> (usize, bool) {
    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent..];
    let bullet = if rest.starts_with("- ") || rest.starts_with("* ") || rest.starts_with("+ ") { 2 } else { 0 };
    let boxed = bullet > 0 && ["[ ]", "[x]", "[X]"].iter().any(|b| rest[bullet..].starts_with(b));
    let mut at = indent + bullet + if boxed { 3 } else { 0 };
    if boxed && line[at..].starts_with(' ') {
        at += 1;
    }
    (at, boxed)
}

/// The plan `text` with the line `line` of its section `id`'s list
/// changed: found by its text, spaces at its ends aside, and only when one
/// line of the list has it. `Err` says why not, in words for whoever asked.
pub fn with_item(text: &str, id: &str, line: &str, change: &ItemChange) -> Result<String, String> {
    let list = block(text, id).ok_or("The plan has no such day")?;
    let mut lines: Vec<String> = list.lines().map(str::to_owned).collect();
    let found: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.trim() == line.trim() && !is_blank(l)).map(|(i, _)| i).collect();
    let at = match found[..] {
        [at] => at,
        [] => return Err("No line of that list reads so: read the plan again and copy the line exactly".into()),
        _ => return Err("Two lines of that list read so: change it on the plan's page by hand".into()),
    };
    match change {
        ItemChange::Delete => {
            lines.remove(at);
        }
        ItemChange::Done(done) => {
            let (words, boxed) = words_at(&lines[at]);
            if !boxed {
                return Err("That line has no box to tick".into());
            }
            // The box is the three bytes before the space before the words.
            let open = lines[at][..words].rfind('[').expect("a box");
            lines[at].replace_range(open..open + 3, if *done { "[x]" } else { "[ ]" });
        }
        ItemChange::Words(new) => {
            let (words, _) = words_at(&lines[at]);
            lines[at].truncate(words);
            lines[at].push_str(new);
        }
    }
    // A list is never left without a line to write on.
    if lines.is_empty() {
        lines.push(START.to_owned());
    }
    with_block(text, id, &lines.join("\n")).ok_or_else(|| "The plan has no such day".into())
}

/// The week that starts on `first` in words: `Oct 18 – 24`, `Dec 27 – Jan 2`.
pub fn title(first: NaiveDate) -> String {
    let last = first.checked_add_days(Days::new(6)).unwrap_or(first);
    let to = if last.format("%b").to_string() == first.format("%b").to_string() { last.format("%-d") } else { last.format("%b %-d") };
    format!("{} – {to}", first.format("%b %-d"))
}

/// The plan `text` of the week that starts on `first` as it is told to the
/// agent: each list under a line saying which it is and how to name it.
pub fn told(text: &str, first: NaiveDate, today: &str) -> String {
    let mut out = format!("The plan of the week {} ({}). Today is {today}.\n", title(first), path(&date_id(first)));
    for section in wanted(first) {
        let id = &section.fields.id;
        let list = block(text, id).unwrap_or_default();
        let name = match crate::journal::parse_date(id) {
            Ok(day) => format!("{}{} (day {id})", day.format("%A, %b %-d"), if id == today { ", today" } else { "" }),
            Err(_) => format!("The week's own list (week {})", date_id(first)),
        };
        out.push_str(&format!("\n## {name}\n{}\n", if is_blank(&list) { "(nothing yet)" } else { &list }));
    }
    out
}

/// The section of the plan that a day's section shows, if it shows one:
/// the list of the day `date`.
pub fn part(fields: &SectionFields, date: &str) -> Option<String> {
    (fields.runs.as_deref()? == DAY_TOOL).then(|| date.to_owned())
}

/// The first section with each id, which is the one a tool acts on.
fn firsts(log: &DayLog) -> Vec<&Section> {
    let mut seen = std::collections::HashSet::new();
    log.sections.iter().filter(|s| seen.insert(s.fields.id.as_str())).collect()
}

/// What a change of the day `date` from `before` to `after` means for the
/// plan: each plan section, with its new list, whose section on the day
/// was changed. Only a list I changed counts: a section that is new, or
/// that a tool was or is still writing (`pending`), says nothing, so a run
/// that failed and left its section empty doesn't empty the plan.
pub fn changed_in_day(date: &str, before: &str, after: &str) -> Vec<(String, String)> {
    let (before, after) = (DayLog::parse(before), DayLog::parse(after));
    let was = firsts(&before);
    firsts(&after)
        .into_iter()
        .filter_map(|now| {
            let id = part(&now.fields, date)?;
            let old = was.iter().find(|s| s.fields.id == now.fields.id)?;
            if old.fields.pending || now.fields.pending || part(&old.fields, date).as_deref() != Some(id.as_str()) {
                return None;
            }
            let list = normal(now.content());
            (normal(old.content()) != list).then_some((id, list))
        })
        .collect()
}

/// The sections of a plan whose list changed from `before` to `after`,
/// each with its new list.
pub fn changed_in_plan(before: &str, after: &str) -> Vec<(String, String)> {
    let (before, after) = (DayLog::parse(before), DayLog::parse(after));
    let was = firsts(&before);
    firsts(&after)
        .into_iter()
        .filter_map(|now| {
            let list = normal(now.content());
            let old = was.iter().find(|s| s.fields.id == now.fields.id).map(|s| normal(s.content()));
            (old.as_deref() != Some(list.as_str())).then(|| (now.fields.id.clone(), list))
        })
        .collect()
}

/// The day `date`'s text with the plan's changed lists (`changed`, by plan
/// section) written into the sections that show them, each stamped as
/// filled at `filled`; `None` if nothing on the day changes. A section a
/// tool is still writing is left to its run.
pub fn into_day(date: &str, text: &str, changed: &[(String, String)], filled: &str) -> Option<String> {
    let mut log = DayLog::parse(text);
    let mut ids = Vec::new();
    for section in firsts(&log) {
        let Some(id) = part(&section.fields, date) else { continue };
        let Some((_, list)) = changed.iter().find(|(changed, _)| *changed == id) else { continue };
        if !section.fields.pending && normal(section.content()) != *list {
            ids.push((section.fields.id.clone(), list.clone()));
        }
    }
    for (id, list) in &ids {
        log.finish_section(id, crate::daylog::RunEnd::Done { content: list, filled: filled.to_owned() });
    }
    (!ids.is_empty()).then(|| log.to_text())
}

/// A new plan for the week of `first`, started from what today (`date`,
/// its file's `text`) shows of it: before the week had a plan, the lists
/// were kept in the day's own sections.
pub fn seeded(first: NaiveDate, date: &str, text: &str) -> String {
    let mut plan = skeleton(first);
    let day = DayLog::parse(text);
    for section in firsts(&day) {
        let old_week = (section.fields.runs.as_deref() == Some(OLD_WEEK_TOOL)).then(|| WEEK.to_owned());
        let Some(id) = part(&section.fields, date).or(old_week) else { continue };
        let list = normal(section.content());
        if !section.fields.pending && !is_blank(&list) {
            plan = with_block(&plan, &id, &list).unwrap_or(plan);
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn a_week_starts_on_the_journals_day() {
        // 2026-10-21 is a Wednesday.
        assert_eq!(first_day(date("2026-10-21"), Weekday::Sun), date("2026-10-18"));
        assert_eq!(first_day(date("2026-10-21"), Weekday::Mon), date("2026-10-19"));
        assert_eq!(first_day(date("2026-10-18"), Weekday::Sun), date("2026-10-18"));
        assert_eq!(days(date("2026-12-27")).last(), Some(date("2027-01-02")));
    }

    #[test]
    fn a_plans_path_names_its_week() {
        assert_eq!(path("2026-10-18"), "plans/2026-10-18.md");
        assert_eq!(week_of("plans/2026-10-18.md"), Some("2026-10-18"));
        for other in ["plans/2026-13-01.md", "plans/notes.md", "plans/2026-10-18.txt", "plans/a/2026-10-18.md", "2026-10-18.md", "plansx/2026-10-18.md"] {
            assert_eq!(week_of(other), None, "{other}");
        }
    }

    #[test]
    fn a_new_plan_has_the_weeks_list_and_its_seven_days() {
        let plan = skeleton(date("2026-10-18"));
        assert!(plan.starts_with("<!-- section week color=blue -->\n## This week\n- [ ] \n<!-- section 2026-10-18 color=green -->\n## Sunday, Oct 18\n- [ ] \n"));
        assert!(plan.ends_with("<!-- section 2026-10-24 color=green -->\n## Saturday, Oct 24\n- [ ] \n"));
        let log = DayLog::parse(&plan);
        assert_eq!(log.sections.len(), 8);
        assert_eq!(log.to_text(), plan);
        assert_eq!(block(&plan, WEEK).as_deref(), Some("- [ ] "));
        assert!(is_blank(&block(&plan, "2026-10-20").unwrap()));
    }

    #[test]
    fn a_plan_cut_short_gets_its_missing_days_and_a_whole_one_is_kept() {
        let first = date("2026-10-18");
        let whole = skeleton(first).replace("## This week\n- [ ] \n", "## This week\n- [ ] paint the fence\n\n");
        assert_eq!(complete(&whole, first), whole);
        let cut = "About the week.\n<!-- section 2026-10-20 -->\n## Tuesday\n- [ ] dentist\n<!-- section extra -->\n## Extra\nkept";
        let made = complete(cut, first);
        let log = DayLog::parse(&made);
        let ids: Vec<&str> = log.sections.iter().map(|s| s.fields.id.as_str()).collect();
        assert_eq!(ids, ["week", "2026-10-18", "2026-10-19", "2026-10-20", "2026-10-21", "2026-10-22", "2026-10-23", "2026-10-24", "extra"]);
        assert!(made.starts_with("About the week.\n<!-- section week"));
        assert_eq!(block(&made, "2026-10-20").as_deref(), Some("- [ ] dentist"));
        assert_eq!(block(&made, "extra").as_deref(), Some("- [ ] kept"));
        assert_eq!(complete("", first), skeleton(first));
        assert!(complete("no line break", first).starts_with("no line break\n<!-- section week"));
    }

    #[test]
    fn a_list_is_read_and_written_under_its_heading() {
        let plan = skeleton(date("2026-10-18"));
        let plan = with_block(&plan, "2026-10-19", "- [ ] call the bank\n- [x] post the letter\n\n").unwrap();
        assert_eq!(block(&plan, "2026-10-19").as_deref(), Some("- [ ] call the bank\n- [x] post the letter"));
        assert!(plan.contains("## Monday, Oct 19\n- [ ] call the bank\n- [x] post the letter\n<!-- section 2026-10-20"));
        assert_eq!(with_block(&plan, "2026-11-01", "x"), None);
        // A line takes the place of the empty box, or follows the list.
        let plan = with_line(&plan, WEEK, "- [ ] paint the fence").unwrap();
        assert_eq!(block(&plan, WEEK).as_deref(), Some("- [ ] paint the fence"));
        let plan = with_line(&plan, WEEK, "- [ ] mow the lawn").unwrap();
        assert_eq!(block(&plan, WEEK).as_deref(), Some("- [ ] paint the fence\n- [ ] mow the lawn"));
    }

    #[test]
    fn blank_is_a_list_with_nothing_written() {
        for blank in ["", "- [ ] ", "- [ ]\n\n- ", "  \n"] {
            assert!(is_blank(blank), "{blank:?}");
        }
        for written in ["- [ ] a", "words", "- [ ] \n- b"] {
            assert!(!is_blank(written), "{written:?}");
        }
    }

    const DAY: &str = "<!-- section weekly plugin=weekly-todo color=blue filled 07:00 -->\n## This week\n- [ ] paint the fence\n<!-- section today plugin=plan filled 07:00 -->\n## Today\n- [ ] call the bank\n<!-- section notes -->\n## Notes\nfree\n<!-- entry 09:12 -->\nStarted.\n";

    #[test]
    fn a_plan_is_read_with_every_list_made_boxes_and_one_of_boxes_as_it_is() {
        let first = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        let whole = with_line(&skeleton(first), "2026-10-19", "- [ ] Call the plumber").unwrap();
        assert_eq!(complete(&whole, first), whole);
        // A list left with a blank line, a plain line or nothing gets its boxes; the others stay.
        let loose = whole.replace("## Tuesday, Oct 20\n- [ ] \n", "## Tuesday, Oct 20\n\n").replace("## Sunday, Oct 18\n- [ ] \n", "## Sunday, Oct 18\nTidy the shed\n").replace("## Thursday, Oct 22\n- [ ] \n", "## Thursday, Oct 22\n");
        assert_ne!(loose, whole);
        let read = complete(&loose, first);
        assert_eq!((block(&read, "2026-10-20").as_deref(), block(&read, "2026-10-18").as_deref(), block(&read, "2026-10-22").as_deref()), (Some("- [ ] "), Some("- [ ] Tidy the shed"), Some("- [ ] ")));
        assert_eq!(read, whole.replace("## Sunday, Oct 18\n- [ ] \n", "## Sunday, Oct 18\n- [ ] Tidy the shed\n"));
    }

    #[test]
    fn every_line_of_a_list_is_a_box_and_an_empty_list_has_one() {
        assert_eq!(rows("Pay the rent\n\n- Water the ferns\n* [x] Tidy\n  - sub\n- [X]  spaced \n-\n"), "- [ ] Pay the rent\n- [ ] Water the ferns\n- [x] Tidy\n  - [ ] sub\n- [x] spaced\n- [ ] ");
        assert_eq!(rows("- [ ] [a link](x.md)\r\n"), "- [ ] [a link](x.md)");
        for empty in ["", "\n\n", "  "] {
            assert_eq!(rows(empty), START);
        }
        // Written into a plan, a list is held to it.
        let plan = with_block(&skeleton(NaiveDate::from_ymd_opt(2026, 10, 18).unwrap()), "2026-10-20", "dentist\n").unwrap();
        assert_eq!(block(&plan, "2026-10-20").as_deref(), Some("- [ ] dentist"));
        assert_eq!(block(&with_block(&plan, "2026-10-20", "").unwrap(), "2026-10-20").as_deref(), Some(START));
    }

    #[test]
    fn a_days_changed_lists_are_the_plans() {
        // A list of the week left on a day from before the plan, and a plain section, say nothing.
        let after = DAY.replace("- [ ] paint the fence", "- [x] paint the fence").replace("free", "freer");
        assert_eq!(changed_in_day("2026-10-20", DAY, &after), []);
        let after = DAY.replace("- [ ] call the bank\n", "- [ ] call the bank\n- [ ] buy stamps\n");
        assert_eq!(changed_in_day("2026-10-20", DAY, &after), [("2026-10-20".to_owned(), "- [ ] call the bank\n- [ ] buy stamps".to_owned())]);
        assert_eq!(changed_in_day("2026-10-20", DAY, DAY), []);
        // A stamp alone, or blank lines at a list's end, change nothing.
        assert_eq!(changed_in_day("2026-10-20", DAY, &DAY.replace("filled 07:00 -->\n## Today\n- [ ] call the bank\n", "filled 07:00 edited 08:00 -->\n## Today\n- [ ] call the bank\n\n")), []);
    }

    #[test]
    fn a_section_a_tool_writes_or_a_new_one_says_nothing_to_the_plan() {
        // A run that failed leaves its pending section empty.
        let pending = DAY.replace("plugin=plan filled 07:00", "plugin=plan pending");
        let failed = pending.replace(" pending", "").replace("- [ ] call the bank\n", "");
        assert_eq!(changed_in_day("2026-10-20", &pending, &failed), []);
        assert_eq!(changed_in_day("2026-10-20", DAY, &pending.replace("- [ ] call the bank\n", "")), []);
        // The day's first save, and a section the day didn't have.
        assert_eq!(changed_in_day("2026-10-20", "", DAY), []);
        assert_eq!(changed_in_day("2026-10-20", "<!-- entry 09:12 -->\nStarted.\n", DAY), []);
        // A section that was plain before shows no plan's list changed.
        assert_eq!(changed_in_day("2026-10-20", &DAY.replace(" plugin=plan", ""), &DAY.replace("call the bank", "call")), []);
    }

    #[test]
    fn a_plans_changed_lists_go_into_the_days_sections() {
        let first = date("2026-10-18");
        let before = skeleton(first);
        let after = with_block(&before, WEEK, "- [ ] paint the fence\n- [ ] mow the lawn").unwrap();
        let after = with_block(&after, "2026-10-22", "- [ ] dentist").unwrap();
        let changed = changed_in_plan(&before, &after);
        assert_eq!(changed, [("week".to_owned(), "- [ ] paint the fence\n- [ ] mow the lawn".to_owned()), ("2026-10-22".to_owned(), "- [ ] dentist".to_owned())]);
        // Tuesday shows neither: the week's list is on the plan only, and Thursday's list is not its own.
        assert_eq!(into_day("2026-10-20", DAY, &changed, "10:30"), None);
        // Thursday shows its own.
        let day = into_day("2026-10-22", DAY, &changed, "10:30").unwrap();
        assert!(day.contains("## This week\n- [ ] paint the fence\n<!-- section today plugin=plan filled 10:30 -->\n## Today\n- [ ] dentist\n<!-- section notes"), "{day}");
        assert!(day.ends_with("<!-- entry 09:12 -->\nStarted.\n"));
        // Nothing to write: the lists are the day's already, or a tool is writing there.
        assert_eq!(into_day("2026-10-22", &day, &changed, "10:31"), None);
        assert_eq!(into_day("2026-10-22", &DAY.replace("filled 07:00 -->\n## Today", "pending -->\n## Today"), &changed, "10:31"), None);
        assert_eq!(changed_in_plan(&after, &after), []);
    }

    #[test]
    fn a_new_plan_starts_from_what_today_shows() {
        let plan = seeded(date("2026-10-18"), "2026-10-20", DAY);
        assert_eq!(block(&plan, WEEK).as_deref(), Some("- [ ] paint the fence"));
        assert_eq!(block(&plan, "2026-10-20").as_deref(), Some("- [ ] call the bank"));
        assert!(is_blank(&block(&plan, "2026-10-21").unwrap()));
        assert_eq!(seeded(date("2026-10-18"), "2026-10-20", ""), skeleton(date("2026-10-18")));
    }

    #[test]
    fn one_line_of_a_list_is_ticked_reworded_or_taken_out() {
        let first = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        let plan = with_block(&skeleton(first), "2026-10-19", "- [ ] Call the plumber\n- [x] Water the ferns\n  - [ ] and the cactus\nA plain line").unwrap();
        let list = |text: &str| block(text, "2026-10-19").unwrap();
        let ticked = with_item(&plan, "2026-10-19", "- [ ] Call the plumber", &ItemChange::Done(true)).unwrap();
        assert_eq!(list(&ticked), "- [x] Call the plumber\n- [x] Water the ferns\n  - [ ] and the cactus\n- [ ] A plain line");
        let unticked = with_item(&plan, "2026-10-19", "- [x] Water the ferns ", &ItemChange::Done(false)).unwrap();
        assert!(list(&unticked).contains("- [ ] Water the ferns\n"));
        // New words keep the line's indent and box.
        let reworded = with_item(&plan, "2026-10-19", "- [ ] and the cactus", &ItemChange::Words("and the fig".into())).unwrap();
        assert!(list(&reworded).contains("\n  - [ ] and the fig\n"));
        // A line written plain is a box in the plan.
        let gone = with_item(&plan, "2026-10-19", "- [ ] A plain line", &ItemChange::Delete).unwrap();
        assert_eq!(list(&gone), "- [ ] Call the plumber\n- [x] Water the ferns\n  - [ ] and the cactus");
        // Only that list changed.
        assert_eq!(block(&gone, WEEK).unwrap(), "- [ ] ");
        // The last line taken out leaves a box to write by.
        let one = with_block(&skeleton(first), WEEK, "- [ ] Book the dentist").unwrap();
        assert_eq!(block(&with_item(&one, WEEK, "- [ ] Book the dentist", &ItemChange::Delete).unwrap(), WEEK).unwrap(), "- [ ] ");
        // Not a line there, two alike, a day of another week: said, and nothing changed.
        assert!(with_item(&plan, "2026-10-19", "- [ ] Call the roofer", &ItemChange::Delete).unwrap_err().contains("copy the line exactly"));
        let twice = with_block(&plan, "2026-10-20", "- [ ] Same\n- [ ] Same").unwrap();
        assert!(with_item(&twice, "2026-10-20", "- [ ] Same", &ItemChange::Delete).unwrap_err().contains("Two lines"));
        assert!(with_item(&plan, "2026-10-27", "- [ ] Call the plumber", &ItemChange::Delete).is_err());
        assert!(with_item(&plan, "2026-10-20", "- [ ]", &ItemChange::Delete).is_err());
    }

    #[test]
    fn a_plan_is_told_list_by_list_with_the_names_to_ask_by() {
        let first = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        assert_eq!((title(first).as_str(), title(NaiveDate::from_ymd_opt(2026, 10, 18).unwrap()).as_str()), ("Dec 27 – Jan 2", "Oct 18 – 24"));
        let plan = with_line(&skeleton(first), "2026-12-28", "- [ ] Call the plumber").unwrap();
        let told = told(&plan, first, "2026-12-28");
        assert!(told.starts_with("The plan of the week Dec 27 – Jan 2 (plans/2026-12-27.md). Today is 2026-12-28.\n\n## The week's own list (week 2026-12-27)\n(nothing yet)\n\n## Sunday, Dec 27 (day 2026-12-27)\n(nothing yet)\n\n## Monday, Dec 28, today (day 2026-12-28)\n- [ ] Call the plumber\n"), "{told}");
        assert!(told.ends_with("## Saturday, Jan 2 (day 2027-01-02)\n(nothing yet)\n"), "{told}");
    }
}

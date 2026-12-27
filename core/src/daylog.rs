//! The day log format: how a day's markdown file is split into entries.
//!
//! Each entry starts with a marker line, an HTML comment that renderers hide:
//!
//! ```text
//! <!-- entry 09:12 -->
//! Reviewed the day log design.
//!
//! <!-- entry 14:30 edited 16:02 via phone -->
//! Wrote the MVP UI epic.
//! ```
//!
//! The grammar of a marker line is
//! `<!-- entry [YYYY-MM-DD ]HH:MM[ edited [YYYY-MM-DD ]HH:MM][ <rest>] -->`,
//! alone on its line, starting in the first column. A time is on the calendar
//! date the file is named after unless it carries its own date (an entry
//! written after midnight when the day starts later, or an edit made on
//! another day). `rest` is room for later metadata and is kept as written. A
//! line that doesn't match exactly is ordinary text.
//!
//! Text before the first entry marker is the preamble: a hand-written file
//! with no markers is all preamble. The preamble may hold sections (the daily
//! template, docs/areas/templates.md), each opened by a section marker:
//!
//! ```text
//! <!-- section markets plugin=stocks color=amber filled 07:02 hidden -->
//! ## Markets
//! S&P 500 6,712 (+0.4%)
//! ```
//!
//! Its grammar, in this field order:
//! `<!-- section <id>[ plugin=<name>][ color=<name>][ filled <stamp>][ edited <stamp>][ pending][ hidden][ <rest>] -->`,
//! where a stamp is `[YYYY-MM-DD ]HH:MM` as in entry markers. Section markers
//! count only before the first entry marker; after it they are ordinary text,
//! so a pasted one can't split an entry. Text before the first section marker
//! is the free preamble, part of no section.
//!
//! Parsing is lossless: `DayLog::to_text` gives back the input byte for byte,
//! whatever it contains.
//!
//! An entry may have replies, its thread (docs/epics/done/threads.md): each opens
//! with a reply marker after the entry's text, in the entry marker's grammar
//! with `reply` for `entry`:
//!
//! ```text
//! <!-- entry 09:12 -->
//! A week of history or a month?
//! <!-- reply 09:40 -->
//! A week is enough for undo.
//! ```
//!
//! The entry's own text runs to its first reply marker, and each reply to the
//! next reply or entry marker. Reply markers count only after the first entry
//! marker; before it they are ordinary text.
//!
//! Markers are recognised on any line, including inside a fenced code block.
//! Tracking fences was rejected: one unclosed fence in an entry would hide
//! every entry after it.

use serde::Serialize;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DayLog {
    /// Text before the first section or entry marker, verbatim (may be empty).
    pub preamble: String,
    pub sections: Vec<Section>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Serialize, PartialEq, Eq, Clone)]
pub struct Section {
    /// The marker line as written, including its line ending.
    pub marker: String,
    #[serde(flatten)]
    pub fields: SectionFields,
    /// Everything up to the next section or entry marker, verbatim: normally
    /// a heading line (the section's title) and the content under it.
    pub body: String,
}

/// What a section marker says, in its field order.
#[derive(Debug, Serialize, PartialEq, Eq, Clone, Default)]
pub struct SectionFields {
    /// `[a-z0-9-]+`; ties the section to the template's section.
    pub id: String,
    /// The tool or skill that fills the section. Written `plugin=<name>` in the
    /// file: the word is from before tools and skills were told apart, and
    /// day files are never rewritten for a rename.
    #[serde(rename = "plugin")]
    pub runs: Option<String>,
    /// The inputs given to that tool or skill, `key=value` words right
    /// after `plugin=<name>`, in the order written (`days=7 lines=12`).
    /// What each means is the tool's business (`tools::inputs`); here they
    /// are only kept. A section that names nothing has none.
    pub inputs: Vec<(String, String)>,
    pub color: Option<String>,
    /// When the tool last finished writing the section: `HH:MM`, or
    /// `YYYY-MM-DD HH:MM` on another calendar date than the file's.
    pub filled: Option<String>,
    /// When the section was last changed in Todayd, the same form.
    pub edited: Option<String>,
    /// The tool's run hasn't ended.
    pub pending: bool,
    /// Folded on this day.
    pub hidden: bool,
    /// Words after the known fields, kept for later metadata.
    pub rest: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Entry {
    /// The marker line as written, including its line ending.
    pub marker: String,
    /// Creation time: `HH:MM` on the date the file is named after, or
    /// `YYYY-MM-DD HH:MM` on another.
    pub created: String,
    /// Last edit: `HH:MM` on the same day, or `YYYY-MM-DD HH:MM` on another.
    pub edited: Option<String>,
    /// Marker words after the times, kept for later metadata (`via phone`).
    pub rest: String,
    /// The entry's own text: everything up to the next entry or reply
    /// marker, verbatim, including the blank lines that separate it from the
    /// next entry.
    pub body: String,
    /// Its thread, in file order.
    pub replies: Vec<Reply>,
}

/// A reply to an entry: the same fields as an entry, without replies of its own.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Reply {
    /// The marker line as written, including its line ending.
    pub marker: String,
    /// Creation time, as for entries.
    pub created: String,
    /// Last edit, as for entries.
    pub edited: Option<String>,
    /// Marker words after the times, as for entries.
    pub rest: String,
    /// Everything up to the next reply or entry marker, verbatim.
    pub body: String,
}

/// The word in the marker of a past day's addendum (epic `done/past-days.md`):
/// one more thread at the end of the day, open to writing on any later day.
pub const ADDENDUM: &str = "addendum";

impl Entry {
    /// Whether this entry's thread is the day's addendum.
    pub fn is_addendum(&self) -> bool {
        self.rest.split(' ').any(|w| w == ADDENDUM)
    }

    /// What a search result shows for it: "Later" for the addendum, as the app does, or its creation time.
    pub fn label(&self) -> &str {
        if self.is_addendum() { "Later" } else { &self.created }
    }

    /// Everything after the marker line, verbatim: the entry's own text and
    /// its replies with their markers.
    pub fn text(&self) -> String {
        let mut text = self.body.clone();
        for reply in &self.replies {
            text.push_str(&reply.marker);
            text.push_str(&reply.body);
        }
        text
    }
}

impl DayLog {
    /// The day's addendum: its last entry marked so (a file merged from two
    /// devices may have two; nothing rewrites it).
    pub fn addendum(&self) -> Option<&Entry> {
        self.entries.iter().rev().find(|e| e.is_addendum())
    }

    pub fn parse(text: &str) -> Self {
        let mut log = DayLog {
            preamble: String::new(),
            sections: Vec::new(),
            entries: Vec::new(),
        };
        for line in text.split_inclusive('\n') {
            if let Some((created, edited, rest)) = parse_marker(line) {
                log.entries.push(Entry {
                    marker: line.to_owned(),
                    created: created.to_owned(),
                    edited: edited.map(str::to_owned),
                    rest: rest.to_owned(),
                    body: String::new(),
                    replies: Vec::new(),
                });
            } else if let Some(entry) = log.entries.last_mut() {
                if let Some((created, edited, rest)) = parse_reply_marker(line) {
                    entry.replies.push(Reply {
                        marker: line.to_owned(),
                        created: created.to_owned(),
                        edited: edited.map(str::to_owned),
                        rest: rest.to_owned(),
                        body: String::new(),
                    });
                } else if let Some(reply) = entry.replies.last_mut() {
                    reply.body.push_str(line);
                } else {
                    entry.body.push_str(line);
                }
            } else if let Some(fields) = parse_section_marker(line) {
                log.sections.push(Section {
                    marker: line.to_owned(),
                    fields,
                    body: String::new(),
                });
            } else if let Some(section) = log.sections.last_mut() {
                section.body.push_str(line);
            } else {
                log.preamble.push_str(line);
            }
        }
        log
    }

    pub fn to_text(&self) -> String {
        let mut text = self.preamble.clone();
        for section in &self.sections {
            text.push_str(&section.marker);
            text.push_str(&section.body);
        }
        for entry in &self.entries {
            text.push_str(&entry.marker);
            text.push_str(&entry.text());
        }
        text
    }

    /// Whether the day has a log: entries, or text in the free preamble (a
    /// hand-written day from before entries existed). A day that is only
    /// sections has none, whatever they hold.
    pub fn has_log(&self) -> bool {
        !self.entries.is_empty()
            || self
                .preamble
                .lines()
                .filter(|line| !about_day(line))
                .any(|line| line.chars().any(|c| !c.is_whitespace() && c != '\u{feff}'))
    }
}

/// The words of a day's subtitle line, `<!-- subtitle Coffee Sorcery -->`,
/// if `line` is one. It opens the file and is no part of the log.
pub fn subtitle_in(line: &str) -> Option<&str> {
    let words = line.trim_start_matches('\u{feff}').strip_prefix("<!-- subtitle ")?.strip_suffix(" -->")?;
    (!words.trim().is_empty()).then_some(words.trim())
}

/// The sentences of a day's summary line, `<!-- summary You shipped it. -->`,
/// if `line` is one: one or two sentences about the day, written by the
/// agent, after the subtitle (the developer's wish, 2026-11-06: shown on
/// hovering a day in the list). Like the subtitle, no part of the log.
pub fn summary_in(line: &str) -> Option<&str> {
    let words = line.trim_start_matches('\u{feff}').strip_prefix("<!-- summary ")?.strip_suffix(" -->")?;
    (!words.trim().is_empty()).then_some(words.trim())
}

/// Whether `line` is one the day carries about itself, its subtitle or
/// summary, rather than part of its log.
pub fn about_day(line: &str) -> bool {
    subtitle_in(line).is_some() || summary_in(line).is_some()
}

/// The most a summary keeps.
const MAX_SUMMARY: usize = 300;

/// `words` as a summary (`summary_in`): on one line, at most `MAX_SUMMARY`
/// bytes (cut at a word), with nothing that could end the marker; `None`
/// if nothing is left.
pub fn summary_text(words: &str) -> Option<String> {
    let one = words.split_whitespace().collect::<Vec<_>>().join(" ").replace("-->", "").replace("<!--", "");
    let mut shown = one.trim().trim_matches(|c: char| c == '"' || c == '*').trim().to_owned();
    if shown.len() > MAX_SUMMARY {
        let mut end = MAX_SUMMARY;
        while !shown.is_char_boundary(end) {
            end -= 1;
        }
        let cut = shown[..end].rfind(' ').unwrap_or(end);
        shown = format!("{}…", shown[..cut].trim_end());
    }
    (!shown.is_empty()).then_some(shown)
}

/// `text` with its summary set to `words` (`summary_text`): in place of the
/// summary line if it has one among its first two lines, else right after
/// its subtitle line, else as a new first line; `None` if `words` leaves
/// nothing. Nothing else changes.
pub fn with_summary(text: &str, words: &str) -> Option<String> {
    let words = summary_text(words)?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let bom = if text.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let body = &text[bom.len()..];
    let line = format!("<!-- summary {words} -->{eol}");
    let mut lines: Vec<&str> = body.split_inclusive('\n').collect();
    let plain = |l: &str| l.trim_end_matches(['\r', '\n']).to_owned();
    let at = lines.iter().take(2).position(|l| summary_in(&plain(l)).is_some());
    let mut out: Vec<String> = lines.drain(..).map(str::to_owned).collect();
    match at {
        Some(i) => out[i] = line,
        None => {
            let after_subtitle = out.first().is_some_and(|l| subtitle_in(&plain(l)).is_some());
            let i = usize::from(after_subtitle);
            if after_subtitle && !out[0].ends_with('\n') {
                out[0].push_str(eol);
            }
            out.insert(i, line);
        }
    }
    Some(format!("{bom}{}", out.concat()))
}

/// `words` as a subtitle (`subtitle_in`): one line, at most 40 characters,
/// with nothing that could end the marker; `None` if nothing is left.
pub fn subtitle_words(words: &str) -> Option<String> {
    let mut shown = words.lines().next().unwrap_or_default().replace("-->", "").replace("<!--", "");
    shown = shown.trim().trim_matches(|c: char| c == '"' || c == '\'' || c == '*' || c == '.').trim().to_owned();
    let shown: String = shown.chars().take(40).collect();
    let shown = shown.trim();
    (!shown.is_empty()).then(|| shown.to_owned())
}

/// `text` with its subtitle set to `words` (`subtitle_words`): in place of
/// the first line if that is a subtitle, else as a new first line; `None`
/// if `words` leaves nothing. Nothing else changes.
pub fn with_subtitle(text: &str, words: &str) -> Option<String> {
    let words = subtitle_words(words)?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let bom = if text.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let body = &text[bom.len()..];
    let line = format!("<!-- subtitle {words} -->");
    let first = body.split_inclusive('\n').next().unwrap_or_default();
    let rest = if subtitle_in(first.trim_end_matches(['\r', '\n'])).is_some() { &body[first.len()..] } else { body };
    Some(format!("{bom}{line}{eol}{rest}"))
}

/// How a tool run ended, as written into the day.
pub enum RunEnd<'a> {
    /// The run's whole output, and the `filled` stamp to set.
    Done { content: &'a str, filled: String },
    /// Failed or stopped: a `pending` section loses its partial text; one
    /// that isn't pending (a refresh) keeps its text.
    Failed,
}

impl Section {
    /// A section as the runner writes it: the marker, `heading` (a line with
    /// its ending, or empty), then `content`, with no blank line after it
    /// (2026-10-24: the bars keep sections apart). Lines end in `eol`.
    pub fn new(fields: SectionFields, heading: &str, content: &str, eol: &str) -> Self {
        Section {
            marker: format!("{}{eol}", section_marker_line(&fields)),
            fields,
            body: format!("{heading}{}", content_lines(content, eol)),
        }
    }

    /// The text under the heading.
    pub fn content(&self) -> &str {
        split_heading(&self.body).1
    }
}

impl DayLog {
    /// Writes the end of a tool run into the first section with `id`: the
    /// body under the heading is replaced (blank lines after it are kept),
    /// `pending` is cleared, and on success `filled` is set and `edited`
    /// removed. False if the day has no such section.
    pub fn finish_section(&mut self, id: &str, end: RunEnd) -> bool {
        let Some(section) = self.sections.iter_mut().find(|s| s.fields.id == id) else {
            return false;
        };
        let eol = if section.marker.ends_with("\r\n") { "\r\n" } else { "\n" };
        let (heading, content) = split_heading(&section.body);
        let new_content = match end {
            RunEnd::Done { content: output, filled } => {
                section.fields.filled = Some(filled);
                section.fields.edited = None;
                content_lines(output, eol)
            }
            RunEnd::Failed if section.fields.pending => String::new(),
            RunEnd::Failed => content.to_owned(),
        };
        let body = format!("{heading}{new_content}{}", trailing_blank_lines(content));
        section.fields.pending = false;
        section.marker = format!("{}{eol}", section_marker_line(&section.fields));
        section.body = body;
        true
    }
}

impl DayLog {
    /// Puts `content` under the heading of the first section with `id`,
    /// as my own text: its marker stays as written, and the blank lines
    /// after the old text are kept (a week's plan, `plans.rs`). False if
    /// there is no such section.
    pub fn set_section_content(&mut self, id: &str, content: &str) -> bool {
        let Some(section) = self.sections.iter_mut().find(|s| s.fields.id == id) else {
            return false;
        };
        let eol = if section.marker.ends_with("\r\n") { "\r\n" } else { "\n" };
        let (heading, old) = split_heading(&section.body);
        section.body = format!("{heading}{}{}", content_lines(content, eol), trailing_blank_lines(old));
        true
    }
}

/// `text` with `\r\n` read as `\n`, trailing line breaks dropped, and each
/// line ended in `eol`. Empty stays empty.
pub fn content_lines(text: &str, eol: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let text = text.trim_end_matches('\n');
    if text.is_empty() {
        return String::new();
    }
    let mut out = text.replace('\n', eol);
    out.push_str(eol);
    out
}

/// The blank lines that end `text` (all of it if it is blank).
fn trailing_blank_lines(text: &str) -> &str {
    let last = text.trim_end().len();
    if last == 0 {
        return text;
    }
    text[last..].find('\n').map_or("", |i| &text[last + i + 1..])
}

/// Splits a section body into its heading line (if the first line is an ATX
/// heading, `#` to `######`) and the rest. A section without a heading takes
/// its id as title.
pub fn split_heading(body: &str) -> (&str, &str) {
    let end = body.find('\n').map_or(body.len(), |i| i + 1);
    let first = body[..end].trim_end();
    let hashes = first.bytes().take_while(|&b| b == b'#').count();
    let is_heading = (1..=6).contains(&hashes) && matches!(first.as_bytes().get(hashes), None | Some(b' ' | b'\t'));
    if is_heading { body.split_at(end) } else { ("", body) }
}

/// A section marker line without its line ending, fields in grammar order.
pub fn section_marker_line(fields: &SectionFields) -> String {
    let mut line = format!("<!-- section {}", fields.id);
    if let Some(name) = &fields.runs {
        line.push_str(&format!(" plugin={name}"));
        for (key, value) in &fields.inputs {
            line.push_str(&format!(" {key}={value}"));
        }
    }
    if let Some(color) = &fields.color {
        line.push_str(&format!(" color={color}"));
    }
    for (key, stamp) in [("filled", &fields.filled), ("edited", &fields.edited)] {
        if let Some(stamp) = stamp {
            line.push_str(&format!(" {key} {stamp}"));
        }
    }
    for (word, set) in [("pending", fields.pending), ("hidden", fields.hidden)] {
        if set {
            line.push(' ');
            line.push_str(word);
        }
    }
    if !fields.rest.is_empty() {
        line.push(' ');
        line.push_str(&fields.rest);
    }
    line.push_str(" -->");
    line
}

/// Parses a section marker line, or `None` if the line is ordinary text.
/// Each optional field is taken only in its place in the grammar; anything
/// after the last one that matches is `rest`.
pub(crate) fn parse_section_marker(line: &str) -> Option<SectionFields> {
    let inner = line
        .trim_end()
        .strip_prefix("<!-- section ")?
        .strip_suffix(" -->")?;
    if inner.contains("--") {
        return None;
    }
    let (id, mut rest) = split_word(inner);
    if !is_name(id) {
        return None;
    }
    let mut fields = SectionFields {
        id: id.to_owned(),
        ..Default::default()
    };
    let (word, after) = split_word(rest);
    if let Some(name) = word.strip_prefix("plugin=").filter(|n| is_name(n)) {
        fields.runs = Some(name.to_owned());
        rest = after;
        // Its inputs: every `key=value` word up to the first that isn't one.
        loop {
            let (word, after) = split_word(rest);
            let Some((key, value)) = input_word(word) else { break };
            fields.inputs.push((key.to_owned(), value.to_owned()));
            rest = after;
        }
    }
    let (word, after) = split_word(rest);
    if let Some(name) = word.strip_prefix("color=").filter(|n| is_name(n)) {
        fields.color = Some(name.to_owned());
        rest = after;
    }
    for (key, slot) in [("filled", &mut fields.filled), ("edited", &mut fields.edited)] {
        let (word, after) = split_word(rest);
        if word == key {
            let (stamp, after_stamp) = stamp(after)?;
            *slot = Some(stamp.to_owned());
            rest = after_stamp;
        }
    }
    for (key, flag) in [("pending", &mut fields.pending), ("hidden", &mut fields.hidden)] {
        let (word, after) = split_word(rest);
        if word == key {
            *flag = true;
            rest = after;
        }
    }
    fields.rest = rest.to_owned();
    Some(fields)
}

/// A word that gives a tool or skill an input, `key=value`: the key
/// `[a-z][a-z0-9_]*` and not one of the marker's own (`plugin`, `color`),
/// the value anything without a space. `None` for any other word.
pub(crate) fn input_word(word: &str) -> Option<(&str, &str)> {
    let (key, value) = word.split_once('=')?;
    let named = key.starts_with(|c: char| c.is_ascii_lowercase()) && key.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'));
    (named && !value.is_empty() && !matches!(key, "plugin" | "color")).then_some((key, value))
}

/// A section id, tool or colour name: `[a-z0-9-]+`.
pub fn is_name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// A marker line without its line ending, e.g. `<!-- entry 14:30 edited 16:02 -->`.
/// `edited` and `rest` are as in `Entry`; empty `rest` adds nothing.
pub fn marker_line(created: &str, edited: Option<&str>, rest: &str) -> String {
    stamped_line("entry", created, edited, rest)
}

/// A reply marker line without its line ending, e.g. `<!-- reply 09:40 -->`;
/// the fields as in `marker_line`.
pub fn reply_marker_line(created: &str, edited: Option<&str>, rest: &str) -> String {
    stamped_line("reply", created, edited, rest)
}

fn stamped_line(kind: &str, created: &str, edited: Option<&str>, rest: &str) -> String {
    let mut line = format!("<!-- {kind} {created}");
    if let Some(edited) = edited {
        line.push_str(" edited ");
        line.push_str(edited);
    }
    if !rest.is_empty() {
        line.push(' ');
        line.push_str(rest);
    }
    line.push_str(" -->");
    line
}

/// The text to add at the end of a day's `text` to append a new entry
/// created at `created` (`HH:MM`), or `None` if `body` is blank. Existing
/// text is never changed, only added to: a line break closes an unfinished
/// last line, and the marker follows on the next line (entries end without
/// blank lines; a comment line may follow a paragraph directly in markdown).
/// Line breaks follow the file's style (CRLF if it has any). Blank lines
/// around `body` are dropped.
///
/// The desktop editor starts entries itself (`startEntry` in
/// src/entries.ts). This is for appends that bypass the editor, such as phone shares
/// and agent posts (`append_entry_by`).
pub fn append_entry(text: &str, created: &str, body: &str) -> Option<String> {
    append_entry_by(text, created, "", body)
}

/// `created` (`HH:MM`, or `YYYY-MM-DD HH:MM`), or the first minute after
/// it no entry of `text` was created at: an entry is known by its minute
/// (its links, a note's New, its "N"s), so two in one minute
/// were taken for one (the developer's finding, 2026-11-11: a screenshot
/// logged in the minute of a question showed the question's notes, and
/// went into Issues and bugs as the question). As it is when the day's
/// last minute is taken too.
pub fn free_stamp(text: &str, created: &str) -> String {
    let taken: Vec<String> = DayLog::parse(text).entries.into_iter().map(|e| e.created).collect();
    let (day, time) = created.rsplit_once(' ').map_or(("", created), |(d, t)| (d, t));
    let Some((h, m)) = time.split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?))) else { return created.to_owned() };
    for minute in h * 60 + m..24 * 60 {
        let time = format!("{:02}:{:02}", minute / 60, minute % 60);
        let stamp = if day.is_empty() { time } else { format!("{day} {time}") };
        if !taken.contains(&stamp) {
            return stamp;
        }
    }
    created.to_owned()
}

/// `append_entry`, with `rest` in the marker: `by a1 "Iris"` for an entry
/// the agent posts. Stamped at the first minute free (`free_stamp`).
pub fn append_entry_by(text: &str, created: &str, rest: &str, body: &str) -> Option<String> {
    let body = body.trim_end().trim_start_matches(['\r', '\n']);
    if body.is_empty() {
        return None;
    }
    let created = &free_stamp(text, created);
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::new();
    if !text.is_empty() && !text.ends_with(eol) {
        out.push_str(eol);
    }
    out.push_str(&marker_line(created, None, rest));
    out.push_str(eol);
    for line in body.lines() {
        out.push_str(line);
        out.push_str(eol);
    }
    Some(out)
}

/// A markdown link's target, if `words` is one link and nothing else
/// (`[words](target)`).
fn sole_link(words: &str) -> Option<&str> {
    let target = words.trim().strip_prefix('[')?.strip_suffix(')')?.rsplit_once("](")?.1;
    (!target.contains("](")).then_some(target)
}

/// The page a link's `target` is to: up to `#` (the section and the
/// passage, `src/passage.ts`).
fn page_of(target: &str) -> &str {
    target.split('#').next().unwrap_or(target)
}

/// A day's `text` with a passage quoted from an article or a note in it
/// (`quote`: the blockquote, and under it on a line of its own the link to
/// the passage, its words the page's title), and the time of the entry it
/// is in. Passages of one page quoted in a row are one entry (the
/// developer, 2026-12-12: two quotes of one essay made two entries, and
/// then, joined with a title under each, "so lazily"): the quotes one under
/// the other and the page named once, on the source line under them, which
/// is the first quote's link and stays as it is:
///
/// ```text
/// > The first passage.
///
/// > The second.
///
/// [Notes on Slow Reading](page#first)
/// ```
///
/// A later quote's own link is not kept. Built first with one for each on
/// the source line, by its number (`· [2](page#second)`): on the page a
/// stray "2" and a second book icon, which the developer circled the same
/// day ("What is this duplicate?"). The line opens the article where the
/// quotes begin, and they are in the order they were read.
///
/// The quote joins the day's last entry when that entry is mine (no words
/// in its marker), starts with a quote, has no reply and links the page.
/// Where the entry ends in its source line (a link to that page and nothing
/// else), the quote goes over the line. Where I wrote
/// under the line since, the quote and its link follow what I wrote, a
/// source line of their own. Otherwise the quote is an entry of its own,
/// stamped `created` (`append_entry`). Nothing in the file is changed: text
/// is added. `None` for a blank `quote`.
pub fn with_quote(text: &str, created: &str, quote: &str) -> Option<(String, String)> {
    let body = quote.trim_end().trim_start_matches(['\r', '\n']);
    if body.is_empty() {
        return None;
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // The quote's own parts: the passage, and the link under it.
    let link = body.lines().last().and_then(sole_link);
    let log = DayLog::parse(text);
    let joined = link.and_then(|target| {
        let page = page_of(target);
        let e = log.entries.last()?;
        let to_page = move |words: &str| sole_link(words).is_some_and(|t| page_of(t) == page);
        let mine = e.rest.is_empty() && e.replies.is_empty() && e.body.trim_start().starts_with('>');
        (mine && (e.body.contains(&format!("]({page})")) || e.body.contains(&format!("]({page}#")))).then_some((e, to_page))
    });
    let Some((entry, to_page)) = joined else {
        let at = free_stamp(text, created);
        return Some((format!("{text}{}", append_entry(text, created, body)?), at));
    };
    let lines = |words: &str| words.lines().map(|l| format!("{l}{eol}")).collect::<String>();
    // The entry is the file's last: its last line with words is the file's.
    let kept = text.trim_end_matches(['\r', '\n', ' ', '\t']);
    let start = kept.rfind('\n').map_or(0, |at| at + 1);
    let (over, source) = kept.split_at(start);
    let passage = body.lines().take(body.lines().count() - 1).collect::<Vec<_>>().join("\n");
    let out = if to_page(source) && !passage.trim().is_empty() {
        format!("{over}{}{eol}{source}{eol}", lines(passage.trim_end()))
    } else {
        format!("{kept}{eol}{eol}{}", lines(body))
    };
    Some((out, entry.created.clone()))
}

/// `text` with a reply to the entry created at `entry` (the last of that
/// minute, if several) stamped `created`, or `None` if there is no such
/// entry or `body` is blank. The reply goes right after the thread's last
/// text; blank lines before the next entry stay where they are, and nothing
/// else changes. Line breaks and `body` as in `append_entry`, its sibling for
/// writers that bypass the editor (the agent, shares).
pub fn append_reply(text: &str, entry: &str, created: &str, body: &str) -> Option<String> {
    let i = DayLog::parse(text).entries.iter().rposition(|e| e.created == entry)?;
    append_reply_to(text, i, created, "", body)
}

/// `append_reply` for the day's `i`th entry, with `rest` in the reply's
/// marker (`by a1`, the agent's replies). `None` if there is no such entry
/// or `body` is blank.
pub fn append_reply_to(text: &str, i: usize, created: &str, rest: &str, body: &str) -> Option<String> {
    let posts = DayLog::parse(text).entries.get(i)?.replies.len();
    insert_reply_after(text, i, posts, created, rest, body)
}

/// `append_reply_to`, but right after one post of the thread: its entry's
/// own text (`post` 0) or its reply `post - 1`, before the replies after
/// it (the agent answering a request with a follow-up already under it).
pub fn insert_reply_after(text: &str, i: usize, post: usize, created: &str, rest: &str, body: &str) -> Option<String> {
    let body = body.trim_end().trim_start_matches(['\r', '\n']);
    if body.is_empty() {
        return None;
    }
    let log = DayLog::parse(text);
    let entry = log.entries.get(i)?;
    if post > entry.replies.len() {
        return None;
    }
    // Where the thread starts: everything before it.
    let before = log.to_text().len() - log.entries[i..].iter().map(|e| e.marker.len() + e.text().len()).sum::<usize>();
    let mut thread = format!("{}{}", entry.marker, entry.body);
    for reply in &entry.replies[..post] {
        thread.push_str(&reply.marker);
        thread.push_str(&reply.body);
    }
    // The end of its last line with text, up to that post.
    let last = thread.trim_end().len();
    let at = before + thread[last..].find(['\r', '\n']).map_or(thread.len(), |n| last + n);
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut reply = String::from(eol);
    reply.push_str(&reply_marker_line(created, None, rest));
    for line in body.lines() {
        reply.push_str(eol);
        reply.push_str(line);
    }
    // A thread at the very end of the file without a final line break gets one.
    if at == text.len() {
        reply.push_str(eol);
    }
    Some(format!("{}{reply}{}", &text[..at], &text[at..]))
}

/// `text` with `word` added to the marker of one post of the day's `i`th
/// entry (its own, `post` 0, or its reply `post - 1`), in place of `instead`
/// if the marker has it; `None` if there is no such post or it has `word`
/// already. Nothing else changes.
pub fn mark_post(text: &str, i: usize, post: usize, word: &str, instead: &str) -> Option<String> {
    let log = DayLog::parse(text);
    let entry = log.entries.get(i)?;
    let marker = if post == 0 { &entry.marker } else { &entry.replies.get(post - 1)?.marker };
    let before = log.to_text().len() - log.entries[i..].iter().map(|e| e.marker.len() + e.text().len()).sum::<usize>();
    let at = before + if post == 0 { 0 } else { entry.marker.len() + entry.body.len() + entry.replies[..post - 1].iter().map(|r| r.marker.len() + r.body.len()).sum::<usize>() };
    debug_assert_eq!(&text[at..at + marker.len()], marker.as_str());
    let line = marker.trim_end_matches(['\r', '\n']);
    let inner = line.strip_prefix("<!-- ")?.strip_suffix(" -->")?;
    let mut words: Vec<&str> = inner.split(' ').collect();
    if words.contains(&word) {
        return None;
    }
    match words.iter().position(|w| *w == instead) {
        Some(n) => words[n] = word,
        None => words.push(word),
    }
    let eol = &marker[line.len()..];
    Some(format!("{}<!-- {} -->{eol}{}", &text[..at], words.join(" "), &text[at + marker.len()..]))
}

/// `text` with `word` in the marker of the day's `i`th entry (`post` 0)
/// or its reply `post - 1` if `on`, or taken out if not; `None` if there is
/// no such post or it is already so. Nothing else changes (`checked`, a
/// post marked done).
pub fn set_post_word(text: &str, i: usize, post: usize, word: &str, on: bool) -> Option<String> {
    let log = DayLog::parse(text);
    let entry = log.entries.get(i)?;
    let marker = if post == 0 { &entry.marker } else { &entry.replies.get(post - 1)?.marker };
    let before = log.to_text().len() - log.entries[i..].iter().map(|e| e.marker.len() + e.text().len()).sum::<usize>();
    let at = before + if post == 0 { 0 } else { entry.marker.len() + entry.body.len() + entry.replies[..post - 1].iter().map(|r| r.marker.len() + r.body.len()).sum::<usize>() };
    let line = marker.trim_end_matches(['\r', '\n']);
    let inner = line.strip_prefix("<!-- ")?.strip_suffix(" -->")?;
    let mut words: Vec<&str> = inner.split(' ').collect();
    if words.contains(&word) == on {
        return None;
    }
    if on {
        words.push(word);
    } else {
        words.retain(|w| *w != word);
    }
    let eol = &marker[line.len()..];
    Some(format!("{}<!-- {} -->{eol}{}", &text[..at], words.join(" "), &text[at + marker.len()..]))
}

/// `text` with the text of the day's `i`th entry (`post` 0) or its reply
/// `post - 1` replaced by `body`, the blank lines after it kept, and
/// nothing else changed; `None` if there is no such post or it says so
/// already. For a post the pod keeps up to date in place: a workflow's
/// checklist (the agent-workflows epic, WF-4).
pub fn with_post_body(text: &str, i: usize, post: usize, body: &str) -> Option<String> {
    let mut log = DayLog::parse(text);
    let entry = log.entries.get_mut(i)?;
    let old = if post == 0 { &mut entry.body } else { &mut entry.replies.get_mut(post - 1)?.body };
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let content = old.trim_end_matches(['\r', '\n']);
    let tail = old[content.len()..].to_owned();
    let new: String = body.trim_end().lines().collect::<Vec<_>>().join(eol);
    if new == content {
        return None;
    }
    *old = format!("{new}{}", if tail.is_empty() { eol.to_owned() } else { tail });
    Some(log.to_text())
}

/// `text` with its addendum's own text set to `body`, stamped `edited` at
/// `now`, or a new addendum at its end by `by` created at `now`; `None` if
/// it says so already. `by` is the words after `addendum` in a new one's
/// marker (`by a1 "Iris"`); one that is there keeps its own.
pub fn with_addendum(text: &str, body: &str, now: &str, by: Option<&str>) -> Option<String> {
    let log = DayLog::parse(text);
    let Some(i) = log.entries.iter().rposition(|e| e.is_addendum()) else {
        let rest = match by {
            Some(by) => format!("{ADDENDUM} {by}"),
            None => ADDENDUM.to_owned(),
        };
        return append_entry_by(text, now, &rest, body).map(|added| format!("{text}{added}"));
    };
    let changed = with_post_body(text, i, 0, body)?;
    let mut log = DayLog::parse(&changed);
    let entry = &mut log.entries[i];
    let eol = if entry.marker.ends_with("\r\n") { "\r\n" } else { "\n" };
    entry.marker = format!("{}{eol}", marker_line(&entry.created, Some(now), &entry.rest));
    Some(log.to_text())
}

/// `text` without its addendum's thread; `None` if it has none.
pub fn without_addendum(text: &str) -> Option<String> {
    let mut log = DayLog::parse(text);
    let i = log.entries.iter().rposition(|e| e.is_addendum())?;
    log.entries.remove(i);
    Some(log.to_text())
}

/// Whether `line` is an entry marker line.
pub fn is_marker(line: &str) -> bool {
    parse_marker(line).is_some()
}

/// An entry or reply marker line's (created, edited, rest), or `None` if
/// the line is neither.
pub fn marker_fields(line: &str) -> Option<(&str, Option<&str>, &str)> {
    parse_marker(line).or_else(|| parse_reply_marker(line))
}

/// Splits a marker line into (created, edited, rest), or `None` if the line
/// is ordinary text.
fn parse_marker(line: &str) -> Option<(&str, Option<&str>, &str)> {
    parse_stamped(line, "<!-- entry ")
}

/// `parse_marker` for a reply marker line.
fn parse_reply_marker(line: &str) -> Option<(&str, Option<&str>, &str)> {
    parse_stamped(line, "<!-- reply ")
}

fn parse_stamped<'a>(line: &'a str, prefix: &str) -> Option<(&'a str, Option<&'a str>, &'a str)> {
    let inner = line.trim_end().strip_prefix(prefix)?.strip_suffix(" -->")?;
    // "--" would end or break the comment early in renderers.
    if inner.contains("--") {
        return None;
    }
    let (created, mut rest) = stamp(inner)?;
    let mut edited = None;
    if let ("edited", after) = split_word(rest) {
        let (stamp, after_stamp) = stamp(after)?;
        edited = Some(stamp);
        rest = after_stamp;
    }
    Some((created, edited, rest))
}

/// Splits `[YYYY-MM-DD ]HH:MM` off the start of `s`: the stamp, and what
/// follows the space after it.
fn stamp(s: &str) -> Option<(&str, &str)> {
    let (first, after_first) = split_word(s);
    if is_time(first) {
        return Some((first, after_first));
    }
    let (second, after_second) = split_word(after_first);
    if !is_date(first) || !is_time(second) {
        return None;
    }
    // The date and time, with the single space between them.
    Some((&s[..first.len() + 1 + second.len()], after_second))
}

/// The first space-separated word and what follows the space after it.
fn split_word(s: &str) -> (&str, &str) {
    s.split_once(' ').unwrap_or((s, ""))
}

fn is_time(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && matches!((b[0], b[1]), (b'0'..=b'1', b'0'..=b'9') | (b'2', b'0'..=b'3'))
        && matches!((b[3], b[4]), (b'0'..=b'5', b'0'..=b'9'))
}

pub(crate) fn is_date(s: &str) -> bool {
    crate::journal::parse_date(s).is_ok()
}

#[cfg(test)]
mod subtitle_tests {
    use super::*;

    #[test]
    fn a_post_is_marked_done_and_not_in_its_marker() {
        let day = "<!-- entry 09:00 -->\nissues\n<!-- reply 09:05 by a1 \"Iris\" -->\nA.\n<!-- reply 09:06 -->\nB.\n";
        let done = set_post_word(day, 0, 2, "checked", true).unwrap();
        assert_eq!(done, day.replace("<!-- reply 09:06 -->", "<!-- reply 09:06 checked -->"));
        assert!(set_post_word(&done, 0, 2, "checked", true).is_none());
        assert_eq!(set_post_word(&done, 0, 2, "checked", false).unwrap(), day);
        assert_eq!(set_post_word(day, 0, 0, "checked", true).unwrap(), day.replace("<!-- entry 09:00 -->", "<!-- entry 09:00 checked -->"));
        assert_eq!(set_post_word(day, 0, 1, "checked", true).unwrap(), day.replace("by a1 \"Iris\" -->", "by a1 \"Iris\" checked -->"));
        assert!(set_post_word(day, 0, 3, "checked", true).is_none());
    }

    #[test]
    fn a_subtitle_goes_first_in_place_of_the_old_one() {
        let day = "<!-- entry 09:00 -->\nhi\n";
        let set = with_subtitle(day, "Coffee Sorcery").unwrap();
        assert_eq!(set, format!("<!-- subtitle Coffee Sorcery -->\n{day}"));
        assert_eq!(with_subtitle(&set, "\"Quiet Rain.\"\nmore").unwrap(), format!("<!-- subtitle Quiet Rain -->\n{day}"));
        assert_eq!(subtitle(&DayLog::parse(&with_subtitle(&set, "Late -->Lights").unwrap())), "Late Lights");
        assert!(with_subtitle(day, "  ").is_none());
        assert_eq!(with_subtitle("\u{feff}x\r\n", "Two Words").unwrap(), "\u{feff}<!-- subtitle Two Words -->\r\nx\r\n");
    }

    #[test]
    fn a_summary_goes_after_the_subtitle_in_place_of_the_old_one() {
        let day = "<!-- entry 09:00 -->\nhi\n";
        let titled = with_subtitle(day, "Coffee Sorcery").unwrap();
        let set = with_summary(&titled, "You shipped the fix,\nthen slept.").unwrap();
        assert_eq!(set, format!("<!-- subtitle Coffee Sorcery -->\n<!-- summary You shipped the fix, then slept. -->\n{day}"));
        assert_eq!(with_summary(&set, "A quiet day -->").unwrap(), format!("<!-- subtitle Coffee Sorcery -->\n<!-- summary A quiet day -->\n{day}"));
        // A new subtitle keeps the summary; a summary alone goes first.
        assert_eq!(with_subtitle(&set, "Quiet Rain").unwrap(), set.replace("Coffee Sorcery", "Quiet Rain"));
        assert_eq!(with_summary(day, "Hi.").unwrap(), format!("<!-- summary Hi. -->\n{day}"));
        assert_eq!(with_summary("\u{feff}<!-- subtitle A B -->\r\nx\r\n", "Hi.").unwrap(), "\u{feff}<!-- subtitle A B -->\r\n<!-- summary Hi. -->\r\nx\r\n");
        assert!(with_summary(day, " \n ").is_none());
        // Neither is part of the log.
        let log = DayLog::parse(&with_summary(&with_subtitle("", "A B").unwrap(), "Hi.").unwrap());
        assert!(!log.has_log());
        // A long one is cut at a word.
        let long = summary_text(&"word ".repeat(100)).unwrap();
        assert!(long.len() <= 300 + "…".len() && long.ends_with("word…"));
    }

    fn subtitle(log: &DayLog) -> String {
        log.preamble.lines().next().and_then(subtitle_in).unwrap_or_default().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_addendum_is_started_in_a_name_then_its_text_changed_keeping_the_replies() {
        const DAY: &str = "<!-- entry 09:00 -->\nthat day\n";
        let started = with_addendum(DAY, "Looking back", "2026-11-05 08:00", Some("by a1 \"Iris\"")).unwrap();
        assert_eq!(started, "<!-- entry 09:00 -->\nthat day\n<!-- entry 2026-11-05 08:00 addendum by a1 \"Iris\" -->\nLooking back\n");
        let replied = format!("{started}<!-- reply 2026-11-05 08:10 -->\nmine\n");
        let changed = with_addendum(&replied, "Looking back, again", "2026-11-05 09:00", Some("by a1 \"Iris\"")).unwrap();
        assert_eq!(changed, "<!-- entry 09:00 -->\nthat day\n<!-- entry 2026-11-05 08:00 edited 2026-11-05 09:00 addendum by a1 \"Iris\" -->\nLooking back, again\n<!-- reply 2026-11-05 08:10 -->\nmine\n");
        assert!(with_addendum(&changed, "Looking back, again", "2026-11-05 10:00", None).is_none());
        assert!(DayLog::parse(&changed).addendum().is_some());
        // Deleting takes the whole thread.
        assert_eq!(without_addendum(&changed).unwrap(), DAY);
        assert!(without_addendum(DAY).is_none());
    }

    const LOG: &str = "\
<!-- entry 09:12 -->
Reviewed the day log design.

<!-- entry 14:30 edited 16:02 via phone -->
Wrote the MVP UI epic.
- fixed the scope

<!-- entry 18:45 edited 2026-10-20 08:00 -->
Last one, no final newline";

    #[test]
    fn the_addendum_is_the_last_entry_marked_so() {
        let text = "<!-- entry 09:00 -->\nthat day\n<!-- entry 2026-11-12 10:00 addendum -->\nlater\n<!-- reply 2026-11-13 08:00 -->\nmore\n";
        let log = DayLog::parse(text);
        assert_eq!(log.to_text(), text);
        let addendum = log.addendum().unwrap();
        assert_eq!((addendum.created.as_str(), addendum.label(), addendum.replies.len()), ("2026-11-12 10:00", "Later", 1));
        assert_eq!(log.entries[0].label(), "09:00");
        assert!(DayLog::parse("<!-- entry 09:00 not-an-addendum -->\nx\n").addendum().is_none());
    }

    #[test]
    fn a_posts_text_is_replaced_in_place() {
        let text = "<!-- entry 09:00 -->\nsplit it\n<!-- reply 09:01 by a1 workflow -->\nPlan\n- [ ] 1. Retitle\n\n<!-- entry 10:00 -->\nlater\n";
        let after = with_post_body(text, 0, 1, "Plan\n- [x] 1. Retitle\nDone.").unwrap();
        assert_eq!(after, "<!-- entry 09:00 -->\nsplit it\n<!-- reply 09:01 by a1 workflow -->\nPlan\n- [x] 1. Retitle\nDone.\n\n<!-- entry 10:00 -->\nlater\n");
        assert!(with_post_body(&after, 0, 1, "Plan\n- [x] 1. Retitle\nDone.").is_none());
        assert!(with_post_body(text, 0, 2, "x").is_none());
        // The last post, at the file's end without a line break.
        assert_eq!(with_post_body("<!-- entry 09:00 -->\na", 0, 0, "b").unwrap(), "<!-- entry 09:00 -->\nb\n");
    }

    #[test]
    fn splits_entries_and_their_times() {
        let log = DayLog::parse(LOG);
        assert_eq!(log.preamble, "");
        let times: Vec<_> = log
            .entries
            .iter()
            .map(|e| (e.created.as_str(), e.edited.as_deref(), e.rest.as_str()))
            .collect();
        assert_eq!(
            times,
            [
                ("09:12", None, ""),
                ("14:30", Some("16:02"), "via phone"),
                ("18:45", Some("2026-10-20 08:00"), ""),
            ]
        );
        assert_eq!(log.entries[0].body, "Reviewed the day log design.\n\n");
        assert_eq!(log.entries[1].body, "Wrote the MVP UI epic.\n- fixed the scope\n\n");
        assert_eq!(log.entries[2].body, "Last one, no final newline");
    }

    #[test]
    fn parsing_is_lossless() {
        for text in [
            "",
            "\n",
            LOG,
            &LOG.replace('\n', "\r\n"),
            "\u{feff}# Hand-written\n\nno markers at all\n",
            "Preamble\n<!-- entry 09:12 -->   \nbody\n<!-- entry 09:13 -->",
            "<!-- entry 09:12 -->\n<!-- entry 09:13 -->\n\n\n",
        ] {
            assert_eq!(DayLog::parse(text).to_text(), text, "{text:?}");
        }
    }

    #[test]
    fn a_file_without_markers_is_all_preamble() {
        let text = "# Monday\n\nPlanned the week.\n### 09:12\n";
        let log = DayLog::parse(text);
        assert_eq!(log.preamble, text);
        assert!(log.entries.is_empty());
    }

    #[test]
    fn near_misses_are_ordinary_text() {
        for line in [
            " <!-- entry 09:12 -->",
            "<!--entry 09:12-->",
            "<!-- entry 9:12 -->",
            "<!-- entry 24:00 -->",
            "<!-- entry 09:60 -->",
            "<!-- Entry 09:12 -->",
            "<!-- entry 09:12 --> text",
            "<!-- entry 09:12 a -- b -->",
            "<!-- entry 09:12 edited -->",
            "<!-- entry 09:12 edited 2026-02-30 08:00 -->",
            "<!-- entry 09:12 edited 2026-10-20 -->",
            "<!-- entry 09:12 edited later -->",
            "<!-- entry 2026-10-18 -->",
            "<!-- entry 2026-10-18 later -->",
            "<!-- entry 2026-13-18 01:30 -->",
            "<!-- my own comment -->",
        ] {
            assert_eq!(parse_marker(line), None, "{line:?}");
        }
        assert_eq!(parse_marker("<!-- entry 00:00 -->\r\n"), Some(("00:00", None, "")));
        assert_eq!(
            parse_marker("<!-- entry 2026-10-18 01:30 edited 02:00 via phone -->"),
            Some(("2026-10-18 01:30", Some("02:00"), "via phone"))
        );
    }

    #[test]
    fn appending_only_adds_text_at_the_end() {
        let marker = "<!-- entry 09:30 -->";
        for (text, sep) in [
            ("", ""),
            ("\n", ""),
            ("no final newline", "\n"),
            ("one newline\n", ""),
            ("blank line\n\n", ""),
        ] {
            let added = append_entry(text, "09:30", "Hello\nworld").unwrap();
            assert_eq!(added, format!("{sep}{marker}\nHello\nworld\n"), "{text:?}");
        }

        // CRLF files get CRLF, whatever the typed text used.
        let crlf = "<!-- entry 09:12 -->\r\nfirst\r\n";
        let added = append_entry(crlf, "09:30", "a\nb").unwrap();
        assert_eq!(added, format!("{marker}\r\na\r\nb\r\n"));

        // The result parses as one more entry after the existing text.
        let before = DayLog::parse(LOG);
        let after = DayLog::parse(&(LOG.to_owned() + &append_entry(LOG, "19:00", "  x  \n\n").unwrap()));
        assert_eq!(after.entries.len(), before.entries.len() + 1);
        let last = after.entries.last().unwrap();
        assert_eq!((last.created.as_str(), last.body.as_str()), ("19:00", "  x\n"));
        // The agent's, with its name in the marker.
        assert_eq!(append_entry_by("<!-- entry 09:12 -->\nfirst\n", "09:30", "by a1 \"Iris\"", "Hi.").unwrap(), "<!-- entry 09:30 by a1 \"Iris\" -->\nHi.\n");
        // A minute taken: the next free one.
        let day = "<!-- entry 08:34 -->\n// what's OpenCode\n<!-- reply 08:35 by a1 \"Salai\" -->\nA coding agent.\n<!-- entry 08:35 -->\nx\n";
        assert_eq!(append_entry_by(day, "08:34", "", "Hi.").unwrap(), "<!-- entry 08:36 -->\nHi.\n");
        assert_eq!(free_stamp(day, "08:33"), "08:33");
        // A reply's minute doesn't count; a day's full stamp is kept whole.
        assert_eq!(free_stamp("<!-- entry 08:30 -->\na\n<!-- reply 08:34 -->\nb\n", "08:34"), "08:34");
        assert_eq!(free_stamp("<!-- entry 2026-11-12 00:10 -->\na\n", "2026-11-12 00:10"), "2026-11-12 00:11");
        assert_eq!(free_stamp("<!-- entry 23:59 -->\na\n", "23:59"), "23:59");
    }

    #[test]
    fn a_reply_goes_after_its_threads_last_text() {
        let text = "# Day\n<!-- entry 09:00 -->\nq\n<!-- reply 09:10 -->\na\n\n<!-- entry 10:00 -->\nnext";
        assert_eq!(
            append_reply(text, "09:00", "11:00", "more\nlines\n\n").unwrap(),
            "# Day\n<!-- entry 09:00 -->\nq\n<!-- reply 09:10 -->\na\n<!-- reply 11:00 -->\nmore\nlines\n\n<!-- entry 10:00 -->\nnext"
        );
        // The last entry, without a final line break; CRLF kept.
        assert_eq!(append_reply(text, "10:00", "11:00", "x").unwrap(), format!("{text}\n<!-- reply 11:00 -->\nx\n"));
        let crlf = "<!-- entry 09:00 -->\r\nq\r\n";
        assert_eq!(append_reply(crlf, "09:00", "09:30", "a\nb").unwrap(), "<!-- entry 09:00 -->\r\nq\r\n<!-- reply 09:30 -->\r\na\r\nb\r\n");
        // It parses back as a reply of that entry, the rest as it was.
        let after = DayLog::parse(&append_reply(text, "09:00", "11:00", "more").unwrap());
        assert_eq!(after.entries[0].replies.iter().map(|r| r.created.as_str()).collect::<Vec<_>>(), ["09:10", "11:00"]);
        assert_eq!(after.entries[1].body, "next");
        // Spaces ending the thread's last line stay on it.
        assert_eq!(append_reply("<!-- entry 09:00 -->\nq  \n \n", "09:00", "09:30", "x").unwrap(), "<!-- entry 09:00 -->\nq  \n<!-- reply 09:30 -->\nx\n \n");
        // No such entry, or nothing to say.
        assert_eq!(append_reply(text, "09:30", "11:00", "x"), None);
        assert_eq!(append_reply(text, "09:00", "11:00", " \n"), None);
    }

    #[test]
    fn a_blank_entry_is_not_appended() {
        for body in ["", " ", "\n\n", " \r\n\t"] {
            assert_eq!(append_entry(LOG, "09:30", body), None, "{body:?}");
        }
    }

    #[test]
    fn written_markers_parse_back() {
        for (created, edited, rest) in [
            ("09:12", None, ""),
            ("14:30", Some("16:02"), ""),
            ("14:30", Some("2026-10-20 08:00"), "via phone"),
            ("07:00", None, "via phone"),
            ("2026-10-18 01:30", None, ""),
            ("2026-10-18 01:30", Some("2026-10-19 09:00"), "via phone"),
        ] {
            let line = marker_line(created, edited, rest);
            assert_eq!(parse_marker(&line), Some((created, edited, rest)), "{line}");
        }
    }
    const THREAD: &str = "\
<!-- entry 09:12 -->
Should the pod keep a week of history or a month?
<!-- reply 09:40 -->
A week is enough for undo; storage keeps the rest.
<!-- reply 11:05 edited 11:20 via phone -->
Checked the disk: a month costs 40 MB.

<!-- entry 10:30 -->
Lunch with the team.
";

    #[test]
    fn replies_belong_to_the_entry_above() {
        let log = DayLog::parse(THREAD);
        assert_eq!(log.entries.len(), 2);
        let first = &log.entries[0];
        assert_eq!(first.body, "Should the pod keep a week of history or a month?\n");
        let replies: Vec<_> = first
            .replies
            .iter()
            .map(|r| (r.created.as_str(), r.edited.as_deref(), r.rest.as_str(), r.body.as_str()))
            .collect();
        assert_eq!(
            replies,
            [
                ("09:40", None, "", "A week is enough for undo; storage keeps the rest.\n"),
                ("11:05", Some("11:20"), "via phone", "Checked the disk: a month costs 40 MB.\n\n"),
            ]
        );
        assert!(log.entries[1].replies.is_empty());
        assert_eq!(first.text(), &THREAD[first.marker.len()..THREAD.find("<!-- entry 10:30").unwrap()]);
    }

    #[test]
    fn a_reply_marker_before_the_first_entry_is_ordinary_text() {
        let text = "<!-- section a -->\n<!-- reply 09:40 -->\nhi\n<!-- reply 09:41 -->\n<!-- entry 10:00 -->\nyes\n";
        let log = DayLog::parse(text);
        assert_eq!(log.sections[0].body, "<!-- reply 09:40 -->\nhi\n<!-- reply 09:41 -->\n");
        assert!(log.entries[0].replies.is_empty());
        assert_eq!(DayLog::parse("<!-- reply 09:40 -->\n").preamble, "<!-- reply 09:40 -->\n");
    }

    #[test]
    fn parsing_threads_is_lossless() {
        for text in [
            THREAD,
            &THREAD.replace('\n', "\r\n"),
            "<!-- entry 09:12 -->\n<!-- reply 09:13 -->",
            "<!-- entry 09:12 -->\n<!-- reply 09:13 -->\n<!-- reply 09:13 -->\n\n<!-- entry 09:14 -->\n",
            "x\n<!-- reply 09:13 -->\n<!-- entry 09:12 -->\ntext<!-- reply 09:13 -->\n",
        ] {
            assert_eq!(DayLog::parse(text).to_text(), text, "{text:?}");
        }
    }

    #[test]
    fn reply_markers_follow_the_entry_grammar() {
        for line in [
            " <!-- reply 09:12 -->",
            "<!-- reply 9:12 -->",
            "<!-- Reply 09:12 -->",
            "<!-- reply 09:12 edited -->",
            "<!-- reply 09:12 a -- b -->",
            "<!-- replies 09:12 -->",
            "<!-- reply -->",
        ] {
            assert_eq!(parse_reply_marker(line), None, "{line:?}");
        }
        for (created, edited, rest) in [
            ("09:40", None, ""),
            ("11:05", Some("11:20"), "via phone"),
            ("2026-10-18 01:30", Some("2026-10-19 09:00"), "by agent"),
        ] {
            let line = reply_marker_line(created, edited, rest);
            assert!(line.starts_with("<!-- reply "), "{line}");
            assert_eq!(parse_reply_marker(&line), Some((created, edited, rest)), "{line}");
            assert_eq!(parse_marker(&line), None, "{line}");
        }
    }

    const DAY: &str = "\
Rainy Monday.
<!-- section weekly plugin=plan filled 07:02 edited 09:15 -->
## Weekly todo
- [ ] call the bank
### Stretch
- [ ] tidy attachments
<!-- section markets plugin=stocks color=amber filled 07:02 hidden -->
## Markets
S&P 500 6,712
<!-- section notes -->
## Notes for today
<!-- entry 09:12 -->
Started on Q1.
<!-- section late -->
pasted after the first entry
";

    #[test]
    fn splits_free_preamble_sections_and_entries() {
        let log = DayLog::parse(DAY);
        assert_eq!(log.preamble, "Rainy Monday.\n");
        let ids: Vec<_> = log.sections.iter().map(|s| s.fields.id.as_str()).collect();
        assert_eq!(ids, ["weekly", "markets", "notes"]);
        assert_eq!(
            log.sections[0].fields,
            SectionFields {
                id: "weekly".into(),
                runs: Some("plan".into()),
                filled: Some("07:02".into()),
                edited: Some("09:15".into()),
                ..Default::default()
            }
        );
        // A subheading doesn't end a section.
        assert_eq!(
            log.sections[0].body,
            "## Weekly todo\n- [ ] call the bank\n### Stretch\n- [ ] tidy attachments\n"
        );
        let markets = &log.sections[1].fields;
        assert_eq!(markets.color.as_deref(), Some("amber"));
        assert!(markets.hidden && !markets.pending);
        assert_eq!(log.sections[2].body, "## Notes for today\n");
        // A section marker after the first entry is ordinary text.
        assert_eq!(log.entries.len(), 1);
        assert_eq!(
            log.entries[0].body,
            "Started on Q1.\n<!-- section late -->\npasted after the first entry\n"
        );
    }

    #[test]
    fn parsing_with_sections_is_lossless() {
        for text in [
            DAY,
            &DAY.replace('\n', "\r\n"),
            "<!-- section a -->",
            "<!-- section a -->\n<!-- section a -->\n",
            "<!-- section a -->\nno heading\n<!-- section b pending -->\n",
            "free\n\n<!-- section a -->   \n## A\n",
        ] {
            assert_eq!(DayLog::parse(text).to_text(), text, "{text:?}");
        }
    }

    #[test]
    fn duplicate_section_ids_are_kept() {
        let log = DayLog::parse("<!-- section a -->\none\n<!-- section a -->\ntwo\n");
        let bodies: Vec<_> = log.sections.iter().map(|s| s.body.as_str()).collect();
        assert_eq!(bodies, ["one\n", "two\n"]);
    }

    #[test]
    fn section_fields_and_rest() {
        let fields = |line: &str| parse_section_marker(line).unwrap();
        let f = fields("<!-- section today plugin=calendar filled 2026-10-21 00:30 pending -->");
        assert_eq!(f.runs.as_deref(), Some("calendar"));
        assert_eq!(f.filled.as_deref(), Some("2026-10-21 00:30"));
        assert!(f.pending && !f.hidden);
        assert_eq!(f.rest, "");
        // Fields out of grammar order are left in `rest`, kept as written.
        let f = fields("<!-- section a hidden plugin=x via pod -->");
        assert!(f.hidden);
        assert_eq!((f.runs, f.rest.as_str()), (None, "plugin=x via pod"));
        let f = fields("<!-- section a color=Amber -->");
        assert_eq!((f.color, f.rest.as_str()), (None, "color=Amber"));
    }

    #[test]
    fn section_near_misses_are_ordinary_text() {
        for line in [
            "<!-- section -->",
            "<!-- section  -->",
            "<!-- section Weekly -->",
            "<!-- section a_b -->",
            "<!-- section a--b -->",
            " <!-- section a -->",
            "<!-- section a --> text",
            "<!-- Section a -->",
            "<!-- section a filled -->",
            "<!-- section a filled 7:02 -->",
            "<!-- section a edited later -->",
        ] {
            assert_eq!(parse_section_marker(line), None, "{line:?}");
        }
    }

    #[test]
    fn written_section_markers_parse_back() {
        for fields in [
            SectionFields { id: "a".into(), ..Default::default() },
            SectionFields {
                id: "markets".into(),
                runs: Some("stocks".into()),
                inputs: vec![("symbols".into(), "^N225,^KS11".into()), ("lines".into(), "5".into())],
                color: Some("amber".into()),
                filled: Some("2026-10-21 00:30".into()),
                edited: Some("09:30".into()),
                pending: true,
                hidden: true,
                rest: "via pod".into(),
            },
            SectionFields { id: "b".into(), hidden: true, ..Default::default() },
        ] {
            let line = section_marker_line(&fields);
            assert_eq!(parse_section_marker(&line), Some(fields), "{line}");
        }
    }

    #[test]
    fn a_day_of_only_sections_has_no_log() {
        let only_sections = "<!-- section a -->\n## A\n- [x] ticked\n";
        assert!(!DayLog::parse(only_sections).has_log());
        assert!(!DayLog::parse("").has_log());
        assert!(!DayLog::parse("\u{feff}\n \n").has_log());
        assert!(DayLog::parse(&format!("{only_sections}<!-- entry 09:12 -->\nhi\n")).has_log());
        // Hand-written days from before entries existed are all preamble.
        assert!(DayLog::parse("# Monday\nPlanned the week.\n").has_log());
        assert!(DayLog::parse(&format!("note\n{only_sections}")).has_log());
    }

    #[test]
    fn headings_are_atx_headings_on_the_first_line() {
        assert_eq!(split_heading("# A\nbody\n"), ("# A\n", "body\n"));
        assert_eq!(split_heading("###### Six"), ("###### Six", ""));
        assert_eq!(split_heading("#\n"), ("#\n", ""));
        assert_eq!(split_heading("####### Seven\n"), ("", "####### Seven\n"));
        assert_eq!(split_heading("#tag\n"), ("", "#tag\n"));
        assert_eq!(split_heading("\n# Later\n"), ("", "\n# Later\n"));
        assert_eq!(split_heading(""), ("", ""));
    }

    #[test]
    fn a_new_section_is_marker_heading_content_and_a_blank_line() {
        let fields = SectionFields {
            id: "markets".into(),
            runs: Some("stocks".into()),
            pending: true,
            ..Default::default()
        };
        let section = Section::new(fields.clone(), "## Markets\n", "S&P 500\r\nDow\n\n", "\n");
        assert_eq!(section.marker, "<!-- section markets plugin=stocks pending -->\n");
        assert_eq!(section.body, "## Markets\nS&P 500\nDow\n");
        assert_eq!(section.content(), "S&P 500\nDow\n");
        assert_eq!(Section::new(fields, "", "", "\r\n").body, "");
    }

    #[test]
    fn finishing_a_run_replaces_only_that_sections_content() {
        let text = "Top.\n\
            <!-- section markets plugin=stocks pending -->\n## Markets\nS&P\n\n\
            <!-- section markets plugin=stocks -->\n## Copy\nkept\n\
            <!-- entry 09:00 -->\nhi\n";
        let mut log = DayLog::parse(text);
        let filled = "07:02".to_owned();
        assert!(log.finish_section("markets", RunEnd::Done { content: "S&P 6,712\nDow 44,100", filled }));
        assert_eq!(
            log.to_text(),
            "Top.\n\
             <!-- section markets plugin=stocks filled 07:02 -->\n## Markets\nS&P 6,712\nDow 44,100\n\n\
             <!-- section markets plugin=stocks -->\n## Copy\nkept\n\
             <!-- entry 09:00 -->\nhi\n"
        );
        assert!(!log.finish_section("nope", RunEnd::Failed));
    }

    #[test]
    fn a_refresh_clears_edited_and_keeps_line_endings() {
        let text = "<!-- section todo plugin=plan filled 07:00 edited 09:30 hidden -->\r\n# Todo\r\n- [ ] a\r\n";
        let mut log = DayLog::parse(text);
        log.finish_section("todo", RunEnd::Done { content: "- [ ] a\n- [ ] b\n", filled: "10:00".into() });
        assert_eq!(
            log.to_text(),
            "<!-- section todo plugin=plan filled 10:00 hidden -->\r\n# Todo\r\n- [ ] a\r\n- [ ] b\r\n"
        );
    }

    #[test]
    fn a_failed_run_clears_a_pending_section_and_leaves_a_refreshed_one() {
        let pending = "<!-- section cal plugin=calendar pending -->\n## Today\npartial\n\n<!-- entry 09:00 -->\n";
        let mut log = DayLog::parse(pending);
        log.finish_section("cal", RunEnd::Failed);
        assert_eq!(log.to_text(), "<!-- section cal plugin=calendar -->\n## Today\n\n<!-- entry 09:00 -->\n");

        let filled = "<!-- section cal plugin=calendar filled 07:00 -->\n## Today\nmeeting\n";
        let mut log = DayLog::parse(filled);
        log.finish_section("cal", RunEnd::Failed);
        assert_eq!(log.to_text(), filled);

        // A marker on the file's last line, with no heading or line ending.
        let mut log = DayLog::parse("<!-- section bare plugin=demo-stream pending -->");
        log.finish_section("bare", RunEnd::Done { content: "words", filled: "07:00".into() });
        assert_eq!(log.to_text(), "<!-- section bare plugin=demo-stream filled 07:00 -->\nwords\n");
    }

    #[test]
    fn trailing_blank_lines_end_at_a_line_break() {
        assert_eq!(trailing_blank_lines("old\n\n  \n"), "\n  \n");
        assert_eq!(trailing_blank_lines("old\n"), "");
        assert_eq!(trailing_blank_lines("old"), "");
        assert_eq!(trailing_blank_lines("\n\n"), "\n\n");
        assert_eq!(trailing_blank_lines(""), "");
    }

    #[test]
    fn a_marker_keeps_the_inputs_given_to_its_tool() {
        let fields = |line: &str| parse_section_marker(line).unwrap();
        let pairs = |f: &SectionFields| f.inputs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ");
        let line = "<!-- section week plugin=calendar days=7 lines=12 color=green filled 07:02 -->";
        let f = fields(line);
        assert_eq!((f.runs.as_deref(), pairs(&f).as_str(), f.color.as_deref(), f.filled.as_deref(), f.rest.as_str()), (Some("calendar"), "days=7 lines=12", Some("green"), Some("07:02"), ""));
        assert_eq!(section_marker_line(&f), line);
        // Values are kept as written: a list, a caret.
        let asia = "<!-- section asia plugin=stocks symbols=^N225,^KS11 -->";
        assert_eq!(pairs(&fields(asia)), "symbols=^N225,^KS11");
        assert_eq!(section_marker_line(&fields(asia)), asia);
        // Only right after the name: later, a word like one is the rest's, kept as written.
        let late = fields("<!-- section a plugin=stocks color=red days=7 -->");
        assert_eq!((pairs(&late).as_str(), late.color.as_deref(), late.rest.as_str()), ("", Some("red"), "days=7"));
        // A section that names nothing has no inputs.
        let plain = fields("<!-- section a days=7 color=red -->");
        assert_eq!((plain.inputs.len(), plain.color.as_deref(), plain.rest.as_str()), (0, None, "days=7 color=red"));
        assert_eq!(input_word("days=7"), Some(("days", "7")));
        for not in ["color=red", "plugin=x", "Days=7", "days=", "=7", "7days=1", "pending", "a-b=1"] {
            assert_eq!(input_word(not), None, "{not}");
        }
    }
}

#[cfg(test)]
mod quote_tests {
    use super::*;

    const PAGE: &str = "https://writer.example/writes.html";

    fn quote(words: &str) -> String {
        let first = words.lines().next().unwrap().replace(' ', "%20");
        format!("> {words}\n\n[Notes on Slow Reading]({PAGE}#:~:text={first})\n\n")
    }

    #[test]
    fn a_first_quote_is_an_entry_of_its_own() {
        let day = "<!-- entry 09:00 -->\nMorning.\n";
        let (with, at) = with_quote(day, "11:46", &quote("One.")).unwrap();
        assert_eq!(with, format!("{day}<!-- entry 11:46 -->\n> One.\n\n[Notes on Slow Reading]({PAGE}#:~:text=One.)\n"));
        assert_eq!(at, "11:46");
        assert!(with_quote(day, "11:46", " \n").is_none());
    }

    #[test]
    fn the_next_quotes_of_the_article_go_over_its_one_source_line() {
        let (one, _) = with_quote("", "11:46", &quote("One.")).unwrap();
        let (two, at) = with_quote(&one, "11:47", &quote("Two words.\n>\n> More.")).unwrap();
        assert_eq!(two, format!("<!-- entry 11:46 -->\n> One.\n\n> Two words.\n>\n> More.\n\n[Notes on Slow Reading]({PAGE}#:~:text=One.)\n"));
        assert_eq!(at, "11:46");
        // A section's link is the same page's; the line under the quotes stays the first's.
        let section = format!("> Three.\n\n[Notes on Slow Reading › Why]({PAGE}#why:~:text=Three.)\n");
        let (three, _) = with_quote(&two, "11:51", &section).unwrap();
        assert!(three.ends_with(&format!("> More.\n\n> Three.\n\n[Notes on Slow Reading]({PAGE}#:~:text=One.)\n")), "{three}");
        assert_eq!(DayLog::parse(&three).entries.len(), 1);
        // The file's line breaks are kept, and blank lines at its end aren't doubled.
        let crlf = format!("{}\r\n", one.replace('\n', "\r\n"));
        let (joined, _) = with_quote(&crlf, "11:47", &quote("Two.")).unwrap();
        assert_eq!(joined, format!("<!-- entry 11:46 -->\r\n> One.\r\n\r\n> Two.\r\n\r\n[Notes on Slow Reading]({PAGE}#:~:text=One.)\r\n"));
    }

    #[test]
    fn a_quote_after_words_of_mine_follows_them_with_a_source_line_of_its_own() {
        let (one, _) = with_quote("", "11:46", &quote("One.")).unwrap();
        let noted = format!("{one}\nMy thought.");
        let (two, _) = with_quote(&noted, "11:50", &quote("Two.")).unwrap();
        assert_eq!(two, format!("{noted}\n\n> Two.\n\n[Notes on Slow Reading]({PAGE}#:~:text=Two.)\n"));
        // And the one after it goes over that line.
        let (three, _) = with_quote(&two, "11:52", &quote("Three.")).unwrap();
        assert_eq!(three, format!("{noted}\n\n> Two.\n\n> Three.\n\n[Notes on Slow Reading]({PAGE}#:~:text=Two.)\n"));
        assert_eq!(DayLog::parse(&three).entries.len(), 1);
    }

    #[test]
    fn a_quote_is_an_entry_of_its_own_after_anything_else() {
        let (one, _) = with_quote("", "11:46", &quote("One.")).unwrap();
        let entries = |day: &str| DayLog::parse(&with_quote(day, "11:50", &quote("Two.")).unwrap().0).entries.len();
        // Another article's quote, an entry since, a reply under the quote, an entry not mine, one that only links the page.
        let other = "> Else.\n\n[Another](https://writer.example/writes.html.bak#:~:text=Else.)\n";
        assert_eq!(DayLog::parse(&with_quote(&one, "11:50", other).unwrap().0).entries.len(), 2);
        assert_eq!(entries(&format!("{one}<!-- entry 11:48 -->\nLunch.\n")), 3);
        assert_eq!(entries(&format!("{one}<!-- reply 11:48 -->\n// what does he mean\n")), 2);
        assert_eq!(entries(&one.replace("<!-- entry 11:46 -->", "<!-- entry 11:46 by a1 \"Ada\" -->")), 2);
        assert_eq!(entries(&format!("<!-- entry 11:40 -->\nRead [Notes on Slow Reading]({PAGE}) today.\n")), 2);
        // In the minute of the entry before it: the next one free.
        let (two, at) = with_quote(&format!("{one}<!-- entry 11:48 -->\nLunch.\n"), "11:48", &quote("Two.")).unwrap();
        assert_eq!((at.as_str(), two.contains("<!-- entry 11:49 -->")), ("11:49", true));
    }
}

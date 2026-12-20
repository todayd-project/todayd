//! A change to a document as operations on its parts (the developer,
//! 2026-11-19: a merge or an edit of a long note took 30 to 40 s, most of
//! it the model writing out lines it didn't change; measured from the pod's
//! `usage.jsonl`, `docs/areas/notes.md`, Changes as operations).
//!
//! The model is shown the document with a number before each part
//! (`numbered`), answers with operations on those numbers (`parse`), and
//! code makes the document they give (`apply`). A part nobody names stays
//! byte for byte as it was, so nothing is copied and nothing copied wrong.
//!
//! A part is a heading, a paragraph, a list item with the lines that
//! continue it, a table's row, or a fenced code block. Blank lines are
//! between parts and belong to none. The numbers are never in the file.
//!
//! The answer's form:
//!
//! ```text
//! <replace id="12">
//! the part's new text
//! </replace>
//! <insert after="12">
//! new text, after part 12 (0: at the top)
//! </insert>
//! <delete id="12"/>
//! <move id="12" after="7"/>
//! <none/>
//! ```
//!
//! `to="30"` on a replace, a delete or a move makes it a run of parts, 12
//! to 30 with the blank lines between them: a section moves as one.
//!
//! There is no way to answer with the whole document (the developer,
//! 2026-11-19): asked to reorganize a note, the model took that way and
//! wrote 25,000 characters, 92% of them lines it only moved. The model
//! says what changes and writes the new words; the rest is code's.

/// One operation of an answer. Numbers are the parts' as `numbered` gave
/// them, from 1; `after` 0 is the document's top. `from` to `to` is a run
/// of parts with the blank lines between them (one part: the same number).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Replace { from: usize, to: usize, text: String },
    Insert { after: usize, text: String },
    Delete { from: usize, to: usize },
    Move { from: usize, to: usize, after: usize },
}

/// What operations did to a document, counted in its parts: said back to
/// me, so a change can be held against what I asked ("without dropping
/// anything": a deletion shows here).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Made {
    pub replaced: usize,
    pub inserted: usize,
    pub deleted: usize,
    pub moved: usize,
}

impl Made {
    /// "88 parts moved, 9 replaced, 2 put in, none deleted".
    pub fn words(&self) -> String {
        let said = |n: usize| if n == 0 { "none".to_owned() } else { n.to_string() };
        format!("{} {} moved, {} replaced, {} put in, {} deleted", said(self.moved), if self.moved == 1 { "part" } else { "parts" }, said(self.replaced), said(self.inserted), said(self.deleted))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Heading,
    Item,
    Row,
    Code,
    Text,
}

/// A part: its lines `from..to` of the document, and what it is.
struct Part {
    from: usize,
    to: usize,
    kind: Kind,
}

fn fence(line: &str) -> Option<&'static str> {
    let line = line.trim_start();
    ["```", "~~~"].into_iter().find(|f| line.starts_with(f))
}

fn is_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with([' ', '\t'])
}

fn is_item(line: &str) -> bool {
    let line = line.trim_start();
    if ["- ", "* ", "+ "].iter().any(|m| line.starts_with(m)) || ["-", "*", "+"].contains(&line.trim_end()) {
        return true;
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    (1..=9).contains(&digits) && (line[digits..].starts_with(". ") || line[digits..].starts_with(") "))
}

fn is_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// Whether `line` starts a part of its own, whatever is above it.
fn starts_part(line: &str) -> bool {
    is_heading(line) || is_item(line) || is_row(line) || fence(line).is_some()
}

fn parts(lines: &[&str]) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        let from = i;
        let kind = if let Some(mark) = fence(line) {
            // To its closing fence, or the document's end.
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(mark) {
                i += 1;
            }
            i = (i + 1).min(lines.len());
            Kind::Code
        } else if is_heading(line) || is_row(line) {
            i += 1;
            if is_row(line) { Kind::Row } else { Kind::Heading }
        } else {
            // An item or a paragraph, with the lines that go on with it.
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() && !starts_part(lines[i]) {
                i += 1;
            }
            if is_item(line) { Kind::Item } else { Kind::Text }
        };
        parts.push(Part { from, to: i, kind });
    }
    parts
}

/// `doc` with `[n] ` before each part's first line: what the model reads.
pub fn numbered(doc: &str) -> String {
    let lines: Vec<&str> = doc.split('\n').collect();
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
    for (n, part) in parts(&lines).iter().enumerate() {
        out[part.from] = format!("[{}] {}", n + 1, lines[part.from]);
    }
    out.join("\n")
}

/// How many parts `doc` has.
pub fn count(doc: &str) -> usize {
    parts(&doc.split('\n').collect::<Vec<_>>()).len()
}

/// The number in `name="…"` of a tag's attributes; `None` when it has no such attribute.
fn attr(attrs: &str, name: &str, tag: &str) -> Result<Option<usize>, String> {
    let key = format!(" {name}=\"");
    let Some(at) = attrs.find(&key) else { return Ok(None) };
    let rest = &attrs[at + key.len()..];
    let value = rest.split('"').next().unwrap_or_default().trim().trim_start_matches('[').trim_end_matches(']');
    value.parse().map(Some).map_err(|_| format!("<{tag} {name}=\"{value}\"> isn't a part's number"))
}

/// The operations in a model's `answer`. Words outside the tags are left
/// out; an answer with no tag at all, or a tag left open, is refused.
pub fn parse(answer: &str) -> Result<Vec<Op>, String> {
    const TAGS: [&str; 5] = ["replace", "insert", "delete", "move", "none"];
    let mut ops = Vec::new();
    let mut none = false;
    let mut rest = answer;
    loop {
        // The next tag that opens, whichever comes first.
        let next = TAGS
            .iter()
            .filter_map(|tag| {
                let open = format!("<{tag}");
                let mut from = 0;
                while let Some(at) = rest[from..].find(&open).map(|at| at + from) {
                    let after = rest[at + open.len()..].chars().next();
                    if matches!(after, Some(' ' | '>' | '/' | '\n')) {
                        return Some((at, *tag));
                    }
                    from = at + open.len();
                }
                None
            })
            .min();
        let Some((at, tag)) = next else { break };
        let after = &rest[at + 1 + tag.len()..];
        let close = after.find('>').ok_or_else(|| format!("<{tag} is left open"))?;
        let attrs = after[..close].trim_end_matches('/');
        let mut body_end = close + 1;
        let mut body = "";
        if matches!(tag, "replace" | "insert") {
            if after[..close].ends_with('/') {
                return Err(format!("<{tag}/> has no text"));
            }
            let end = format!("</{tag}>");
            let inner = &after[close + 1..];
            let stop = inner.find(&end).ok_or_else(|| format!("<{tag}> has no {end}: the answer was cut short"))?;
            body = inner[..stop].trim_matches(['\n', '\r']);
            body_end = close + 1 + stop + end.len();
        }
        let need = |name: &str| attr(attrs, name, tag)?.ok_or_else(|| format!("<{tag}> has no {name}=\"…\""));
        // A run of parts: `id` to `to`.
        let run = || -> Result<(usize, usize), String> {
            let from = need("id")?;
            Ok((from, attr(attrs, "to", tag)?.unwrap_or(from)))
        };
        match tag {
            "replace" => {
                let (from, to) = run()?;
                ops.push(Op::Replace { from, to, text: body.to_owned() });
            }
            "insert" => ops.push(Op::Insert { after: need("after")?, text: body.to_owned() }),
            "delete" => {
                let (from, to) = run()?;
                ops.push(Op::Delete { from, to });
            }
            "move" => {
                let (from, to) = run()?;
                ops.push(Op::Move { from, to, after: need("after")? });
            }
            _ => none = true,
        }
        rest = &after[body_end..];
    }
    if ops.is_empty() && !none {
        return Err("the answer has none of <replace>, <insert>, <delete>, <move> or <none/>".into());
    }
    Ok(ops)
}

/// A part's number the model wrote before its text all the same, taken off.
fn without_number(line: &str) -> &str {
    let Some(rest) = line.trim_start().strip_prefix('[') else { return line };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    match rest[digits..].strip_prefix("] ") {
        Some(text) if digits > 0 => text,
        _ => line,
    }
}

/// An operation's text as lines, without blank ones around it.
fn text_lines(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let from = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(lines.len());
    let to = lines.iter().rposition(|l| !l.trim().is_empty()).map_or(from, |at| at + 1);
    lines[from..to].iter().map(|l| without_number(l).to_owned()).collect()
}

/// What goes after a part, in the order asked: new text, or a run moved there.
enum Placed {
    Text(Vec<String>),
    Run(usize),
}

/// What becomes of a part.
#[derive(Clone)]
enum Is {
    Kept,
    Replaced(Vec<String>),
    Gone,
    /// Out of its place, and written where its run goes.
    Moved,
}

/// The document being written: its lines, and what its last text was.
struct Out {
    lines: Vec<String>,
    /// What the last line with text is part of; none at the top.
    last: Option<Kind>,
    /// The last text was put in, not the document's own: what follows it
    /// may need a blank line.
    put_in: bool,
    /// A part was just taken out above a blank line: the next blank line goes with it.
    took_out: bool,
}

impl Out {
    /// Two parts that stand on following lines: items of a list, rows of a table.
    fn tight(a: Kind, b: Kind) -> bool {
        a == b && matches!(a, Kind::Item | Kind::Row)
    }

    /// The document's own line, as it was.
    fn own(&mut self, line: &str, kind: Option<Kind>) {
        match kind {
            None if self.took_out => {}
            None => self.lines.push(line.to_owned()),
            Some(kind) => {
                if self.put_in && self.lines.last().is_some_and(|l| !l.trim().is_empty()) && self.last.is_some_and(|last| !Self::tight(last, kind)) {
                    self.lines.push(String::new());
                }
                self.lines.push(line.to_owned());
                self.last = Some(kind);
            }
        }
        self.put_in = false;
        self.took_out = false;
    }

    /// Text put in after what is there: a blank line before it unless both are items or rows.
    fn put(&mut self, text: &[String]) {
        let refs: Vec<&str> = text.iter().map(String::as_str).collect();
        let kinds = parts(&refs);
        let (Some(first), Some(last)) = (kinds.first(), kinds.last()) else { return };
        if self.lines.last().is_some_and(|l| !l.trim().is_empty()) && self.last.is_some_and(|before| !Self::tight(before, first.kind)) {
            self.lines.push(String::new());
        }
        self.lines.extend(text.iter().cloned());
        self.last = Some(last.kind);
        self.put_in = true;
        self.took_out = false;
    }

    /// A part left out here: the blank line under it goes when one is above.
    fn take_out(&mut self) {
        self.took_out = self.lines.last().is_none_or(|l| l.trim().is_empty());
    }
}

/// A document's parts with what the operations make of each.
struct Plan<'a> {
    lines: Vec<&'a str>,
    parts: Vec<Part>,
    /// By the part's number; 0 is nothing.
    is: Vec<Is>,
    /// The runs that move: their first and last part.
    runs: Vec<(usize, usize)>,
    /// What follows each part (0: the top).
    after: Vec<Vec<Placed>>,
}

impl Plan<'_> {
    fn part(&self, id: usize) -> &Part {
        &self.parts[id - 1]
    }

    /// What was placed after part `at`, in the order asked.
    fn place(&self, out: &mut Out, at: usize) {
        for placed in &self.after[at] {
            match placed {
                Placed::Text(text) => out.put(text),
                Placed::Run(run) => self.run(out, *run),
            }
        }
    }

    /// A run moved here: its parts with the blank lines between them, and
    /// after each what was placed after it, which goes where it goes.
    fn run(&self, out: &mut Out, run: usize) {
        let (from, to) = self.runs[run];
        let mut chunk: Vec<String> = Vec::new();
        for id in from..=to {
            if !chunk.is_empty() {
                chunk.extend(self.lines[self.part(id - 1).to..self.part(id).from].iter().map(|l| (*l).to_owned()));
            }
            chunk.extend(self.lines[self.part(id).from..self.part(id).to].iter().map(|l| (*l).to_owned()));
            if id == to || !self.after[id].is_empty() {
                out.put(&chunk);
                chunk.clear();
                self.place(out, id);
            }
        }
    }
}

/// `doc` with `ops` made and what they did, or why they can't be made: a
/// number no part has, two changes to one part, a run moved into itself,
/// moves that go in a circle. Every part no operation names is as it was,
/// with the blank lines around it. What is placed after a part that moves
/// goes with it.
pub fn apply(doc: &str, ops: &[Op]) -> Result<(String, Made), String> {
    let lines: Vec<&str> = doc.split('\n').collect();
    let parts = parts(&lines);
    let n = parts.len();
    let mut plan = Plan { is: vec![Is::Kept; n + 1], runs: Vec::new(), after: (0..=n).map(|_| Vec::new()).collect(), lines, parts };
    let mut made = Made::default();
    let known = |id: usize, zero: bool| match id <= n && (zero || id > 0) {
        true => Ok(()),
        false => Err(format!("there is no part {id}: the document's parts are 1 to {n}")),
    };
    // A run's parts, each changed once.
    let mut changed = vec![false; n + 1];
    let mut run = |from: usize, to: usize| -> Result<std::ops::RangeInclusive<usize>, String> {
        known(from, false)?;
        known(to, false)?;
        if from > to {
            return Err(format!("parts {from} to {to}: a run goes from the smaller number to the larger"));
        }
        for id in from..=to {
            if std::mem::replace(&mut changed[id], true) {
                return Err(format!("part {id} has two changes: give it one of replace, delete or move"));
            }
        }
        Ok(from..=to)
    };
    for op in ops {
        match op {
            Op::Replace { from, to, text } => {
                let run = run(*from, *to)?;
                let mut new = text_lines(text);
                // An item under another keeps its indent when the model left it out.
                let indent: String = plan.lines[plan.part(*from).from].chars().take_while(|c| c.is_whitespace()).collect();
                if !indent.is_empty() && new.first().is_some_and(|l| !l.starts_with(char::is_whitespace)) {
                    new = new.into_iter().map(|l| if l.is_empty() { l } else { format!("{indent}{l}") }).collect();
                }
                // The new text stands in the run's first part; the rest of the run goes.
                for id in run {
                    plan.is[id] = Is::Gone;
                }
                match new.is_empty() {
                    true => made.deleted += to - from + 1,
                    false => {
                        plan.is[*from] = Is::Replaced(new);
                        made.replaced += to - from + 1;
                    }
                }
            }
            Op::Insert { after, text } => {
                known(*after, true)?;
                let text = text_lines(text);
                if !text.is_empty() {
                    plan.after[*after].push(Placed::Text(text));
                    made.inserted += 1;
                }
            }
            Op::Delete { from, to } => {
                for id in run(*from, *to)? {
                    plan.is[id] = Is::Gone;
                }
                made.deleted += to - from + 1;
            }
            Op::Move { from, to, after } => {
                known(*after, true)?;
                if (*from..=*to).contains(after) {
                    return Err(format!("parts {from} to {to} can't move after part {after}, one of them"));
                }
                for id in run(*from, *to)? {
                    plan.is[id] = Is::Moved;
                }
                plan.after[*after].push(Placed::Run(plan.runs.len()));
                plan.runs.push((*from, *to));
                made.moved += to - from + 1;
            }
        }
    }
    // A run placed after a part that moves is written with that part; two
    // that wait on each other would be written nowhere.
    let anchors: Vec<usize> = (0..plan.runs.len()).map(|r| (0..=n).find(|at| plan.after[*at].iter().any(|p| matches!(p, Placed::Run(run) if *run == r))).unwrap_or(0)).collect();
    for start in 0..plan.runs.len() {
        let (mut at, mut steps) = (anchors[start], 0);
        while at != 0 && matches!(plan.is[at], Is::Moved) {
            let within = plan.runs.iter().position(|(from, to)| (*from..=*to).contains(&at)).expect("a moved part is in a run");
            at = anchors[within];
            steps += 1;
            if steps > plan.runs.len() {
                return Err("the moves go in a circle: each part moves after one that moves after it. Place one of them after a part that stays".into());
            }
        }
    }
    let mut out = Out { lines: Vec::new(), last: None, put_in: false, took_out: false };
    plan.place(&mut out, 0);
    let mut i = 0;
    let mut next = 0;
    while i < plan.lines.len() {
        if next < n && plan.parts[next].from == i {
            let (id, part) = (next + 1, &plan.parts[next]);
            match &plan.is[id] {
                Is::Kept => {
                    for line in &plan.lines[part.from..part.to] {
                        out.own(line, Some(part.kind));
                    }
                }
                Is::Replaced(new) => {
                    // In the part's place, the lines around it as they were.
                    out.lines.extend(new.iter().cloned());
                    out.last = Some(part.kind);
                    out.put_in = false;
                    out.took_out = false;
                }
                Is::Gone | Is::Moved => out.take_out(),
            }
            // What follows a part that moves is written where it goes.
            if !matches!(plan.is[id], Is::Moved) {
                plan.place(&mut out, id);
            }
            i = part.to;
            next += 1;
        } else {
            out.own(plan.lines[i], None);
            i += 1;
        }
    }
    // Parts taken out at the end leave no blank line the document didn't end with.
    if made.deleted + made.moved > 0 && !doc.ends_with("\n\n") {
        while out.lines.len() > 1 && out.lines[out.lines.len() - 1].is_empty() && out.lines[out.lines.len() - 2].is_empty() {
            out.lines.pop();
        }
        if !doc.ends_with('\n') && out.lines.last().is_some_and(String::is_empty) && out.lines.len() > 1 {
            out.lines.pop();
        }
    }
    Ok((out.lines.join("\n"), made))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "Opening words\nthat go on.\n\n## Prices\n\n| Model | In |\n| --- | --- |\n| Neon | $3 |\n| Opus | $4 |\n\n## Notes\n\n- one\n  goes on\n  - under one\n- two\n\n```\n# not a heading\n\n- nor an item\n```\n\nLast words.";

    fn edited(doc: &str, answer: &str) -> String {
        apply(doc, &parse(answer).unwrap()).unwrap().0
    }

    #[test]
    fn a_document_is_numbered_by_its_parts() {
        assert_eq!(
            numbered(DOC),
            "[1] Opening words\nthat go on.\n\n[2] ## Prices\n\n[3] | Model | In |\n[4] | --- | --- |\n[5] | Neon | $3 |\n[6] | Opus | $4 |\n\n[7] ## Notes\n\n[8] - one\n  goes on\n[9]   - under one\n[10] - two\n\n[11] ```\n# not a heading\n\n- nor an item\n```\n\n[12] Last words."
        );
        assert_eq!(count(DOC), 12);
        assert_eq!(numbered(""), "");
    }

    #[test]
    fn no_operation_leaves_the_document_byte_for_byte() {
        assert_eq!(edited(DOC, "<none/>"), DOC);
        let odd = "\n\n- a\n\n\n\n- b  \n\n";
        assert_eq!(edited(odd, "Nothing to change.\n<none />"), odd);
    }

    #[test]
    fn a_row_is_replaced_and_the_rest_stays() {
        let out = edited(DOC, "<replace id=\"5\">\n| Neon | $2.50 |\n</replace>");
        assert_eq!(out, DOC.replace("| Neon | $3 |", "| Neon | $2.50 |"));
    }

    #[test]
    fn rows_and_items_go_in_on_the_next_line_and_other_parts_after_a_blank_one() {
        let out = edited(DOC, "<insert after=\"6\">\n| Haiku | $1 |\n</insert>\n<insert after=\"10\">\n- three\n</insert>");
        assert!(out.contains("| Opus | $4 |\n| Haiku | $1 |\n\n## Notes"), "{out}");
        assert!(out.contains("- two\n- three\n\n```"), "{out}");
        // A heading with its points after a list; a paragraph at the top.
        let out = edited(DOC, "<insert after=\"10\">\n## More\n\n- a point\n</insert><insert after=\"0\">First of all.</insert>");
        assert!(out.starts_with("First of all.\n\nOpening words\nthat go on.\n\n## Prices"), "{out}");
        assert!(out.contains("- two\n\n## More\n\n- a point\n\n```"), "{out}");
        // Two inserts after one part, in the order given.
        let out = edited("- a\n- d", "<insert after=\"1\">- b</insert><insert after=\"1\">- c</insert>");
        assert_eq!(out, "- a\n- b\n- c\n- d");
        // A paragraph after a paragraph doesn't join it.
        assert_eq!(edited("One.\nTwo.", "<insert after=\"1\">Three.</insert>"), "One.\nTwo.\n\nThree.");
    }

    #[test]
    fn a_part_taken_out_takes_one_blank_line_with_it() {
        let out = edited(DOC, "<delete id=\"7\"/><delete id=\"12\"/>");
        assert!(out.contains("| Opus | $4 |\n\n- one"), "{out}");
        assert!(out.ends_with("- nor an item\n```"), "{out}");
        assert_eq!(edited("- a\n- b\n- c", "<delete id=\"2\"></delete>"), "- a\n- c");
        assert_eq!(edited("One.\n\nTwo.\n", "<delete id=\"1\"/>"), "Two.\n");
        // A replacement with no text is a deletion.
        assert_eq!(edited("- a\n- b", "<replace id=\"1\">\n</replace>"), "- b");
    }

    #[test]
    fn a_part_moves_with_its_lines() {
        assert_eq!(edited("- a\n  more\n- b\n- c", "<move id=\"1\" after=\"3\"/>"), "- b\n- c\n- a\n  more");
        assert_eq!(edited("## A\n\nText a.\n\n## B\n\nText b.", "<move id=\"4\" after=\"0\"/>"), "Text b.\n\n## A\n\nText a.\n\n## B");
    }

    #[test]
    fn a_replaced_item_keeps_its_indent_and_loses_a_number_written_back() {
        let out = edited(DOC, "<replace id=\"9\">\n[9] - under one, reworded\nand on\n</replace>");
        assert!(out.contains("  goes on\n  - under one, reworded\n  and on\n- two"), "{out}");
        // A link at a line's start isn't a number.
        assert_eq!(edited("- a", "<replace id=\"1\">[1] [12](x.md) and [a](b)</replace>"), "[12](x.md) and [a](b)");
    }

    #[test]
    fn what_cannot_be_applied_says_why() {
        let why = |answer: &str| parse(answer).and_then(|ops| apply(DOC, &ops)).unwrap_err();
        assert!(why("<delete id=\"13\"/>").contains("no part 13"));
        assert!(why("<delete id=\"0\"/>").contains("no part 0"));
        assert!(why("<replace id=\"3\">x</replace><delete id=\"3\"/>").contains("two changes"));
        assert!(why("<move id=\"3\" after=\"3\"/>").contains("one of them"));
        assert!(why("<rewrite>\n## All of it\n</rewrite>").contains("none of"));
        assert!(why("<move id=\"3\" to=\"6\" after=\"4\"/>").contains("one of them"));
        assert!(why("<delete id=\"6\" to=\"3\"/>").contains("smaller number"));
        assert!(why("<delete id=\"3\" to=\"6\"/><replace id=\"5\">x</replace>").contains("part 5 has two changes"));
        assert!(why("<move id=\"3\" after=\"8\"/><move id=\"8\" after=\"3\"/>").contains("in a circle"));
        assert!(why("## Prices\n\nThe whole document again.").contains("none of"));
        assert!(why("<replace id=\"3\">\n| cut").contains("cut short"));
        assert!(why("<replace id=\"three\">x</replace>").contains("isn't a part's number"));
        assert!(why("<insert>x</insert>").contains("no after"));
        // Nothing is half made: the document is only ever the whole of an answer's changes.
        assert!(why("<replace id=\"3\">x</replace><delete id=\"99\"/>").contains("no part 99"));
    }

    #[test]
    fn a_run_of_parts_moves_is_replaced_or_goes_as_one() {
        // A section, heading and all, to the top: its blank lines with it.
        let out = edited(DOC, "<move id=\"7\" to=\"10\" after=\"0\"/>");
        assert!(out.starts_with("## Notes\n\n- one\n  goes on\n  - under one\n- two\n\nOpening words\nthat go on.\n\n## Prices\n\n| Model | In |"), "{out}");
        assert!(out.contains("| Opus | $4 |\n\n```\n# not a heading"), "{out}");
        // A table's rows replaced by one text; a list deleted.
        let out = edited(DOC, "<replace id=\"5\" to=\"6\">\n| Neon | $2.50 |\n| Opus | $4 |\n| Haiku | $1 |\n</replace><delete id=\"8\" to=\"10\"/>");
        assert!(out.contains("| --- | --- |\n| Neon | $2.50 |\n| Opus | $4 |\n| Haiku | $1 |\n\n## Notes\n\n```"), "{out}");
        // Sections swapped: two runs, each after a part that stays or the top.
        assert_eq!(edited("## A\n\na\n\n## B\n\nb\n\n## C\n\nc", "<move id=\"5\" to=\"6\" after=\"0\"/><move id=\"1\" to=\"2\" after=\"4\"/>"), "## C\n\nc\n\n## B\n\nb\n\n## A\n\na");
    }

    #[test]
    fn what_is_placed_after_a_part_that_moves_goes_with_it() {
        // A new row after a row of a table that moves; a run after a run.
        let doc = "## A\n\n| x |\n| - |\n| 1 |\n\n## B\n\nb";
        let out = edited(doc, "<move id=\"1\" to=\"4\" after=\"6\"/><insert after=\"4\">| 2 |</insert>");
        assert_eq!(out, "## B\n\nb\n\n## A\n\n| x |\n| - |\n| 1 |\n| 2 |");
        assert_eq!(edited("- a\n- b\n- c\n- d", "<move id=\"1\" after=\"4\"/><move id=\"2\" after=\"1\"/>"), "- c\n- d\n- a\n- b");
        // Text placed inside a run that moves splits it there, and no more.
        assert_eq!(edited("- a\n- b\n- c", "<move id=\"1\" to=\"2\" after=\"3\"/><insert after=\"1\">- new</insert>"), "- c\n- a\n- new\n- b");
    }

    #[test]
    fn what_the_operations_did_is_counted_in_parts() {
        let (_, made) = apply(DOC, &parse("<move id=\"7\" to=\"10\" after=\"0\"/><replace id=\"5\">| Neon | $2 |</replace><insert after=\"6\">| H | $1 |</insert><delete id=\"12\"/>").unwrap()).unwrap();
        assert_eq!(made, Made { replaced: 1, inserted: 1, deleted: 1, moved: 4 });
        assert_eq!(made.words(), "4 parts moved, 1 replaced, 1 put in, 1 deleted");
        assert_eq!(apply(DOC, &parse("<none/>").unwrap()).unwrap().1.words(), "none parts moved, none replaced, none put in, none deleted");
    }

    #[test]
    fn words_that_look_like_a_tag_are_not_one() {
        // `<insertion>` in a remark, and a tag's name inside a part's text.
        let out = edited("- a", "The <insertion> below.\n<replace id=\"1\">- a <moved> b</replace>");
        assert_eq!(out, "- a <moved> b");
    }
}

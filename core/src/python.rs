//! `run_python`, as much of it as is the same wherever the program runs:
//! on a pod (`pod/src/agent/tools/python.rs`) and, for a local journal's
//! agent, on this computer in a sandbox (`mcp/src/python.rs`). Its limits,
//! what its result says to the model, and which files it left in `output/`
//! are charts to keep. Starting the program, and what holds it, is each
//! side's own.

use std::{io::Read, path::Path, time::Duration};

/// The most code a call may carry.
pub const MAX_CODE: usize = 20_000;
/// How long a program may run before it is killed.
pub const TIME_LIMIT: Duration = Duration::from_secs(30);
/// The most of its output and of its errors given to the model, each.
pub const MAX_OUTPUT: usize = 16_000;
/// The largest file a program with no file I added may write, in bytes.
pub const PLAIN_WRITTEN: u64 = 8 << 20;
/// The most charts kept from one run, and the largest, in bytes.
pub const MAX_CHARTS: usize = 4;
pub const MAX_CHART: u64 = 2 << 20;

/// The program of a call, or why it isn't run.
pub fn check_code(code: &str) -> Result<(), String> {
    if code.trim().is_empty() {
        return Err("Give the program to run".into());
    }
    if code.len() > MAX_CODE {
        return Err(format!("A program of at most {MAX_CODE} bytes, please: put only the data you need in it"));
    }
    Ok(())
}

/// How a program ran.
#[derive(Debug)]
pub struct Ran {
    /// Its exit code; `None` if it was killed or ended by a signal.
    pub code: Option<i32>,
    pub timed_out: bool,
    pub out: String,
    pub err: String,
}

impl Ran {
    pub fn for_model(&self, limit: Duration) -> String {
        let ended = match (self.timed_out, self.code) {
            (true, _) => format!("It was stopped after {} seconds, unfinished.", limit.as_secs()),
            (false, Some(0)) => "It ran to the end.".into(),
            (false, Some(code)) => format!("It failed, with exit code {code}."),
            (false, None) => "It was ended by a signal.".into(),
        };
        let mut text = format!("{ended}\n<output>\n{}</output>\n", self.out);
        if !self.err.is_empty() {
            text.push_str(&format!("<errors>\n{}</errors>\n", self.err));
        }
        text
    }
}

/// Reads a pipe to its end, keeping at most `MAX_OUTPUT` bytes and saying
/// when it cut the rest.
pub fn read_cut(mut pipe: impl Read) -> String {
    let mut kept = Vec::new();
    let mut buf = [0u8; 8192];
    let mut cut = false;
    while let Ok(n) = pipe.read(&mut buf) {
        if n == 0 {
            break;
        }
        let room = MAX_OUTPUT.saturating_sub(kept.len());
        kept.extend_from_slice(&buf[..n.min(room)]);
        cut |= n > room;
    }
    let mut text = String::from_utf8_lossy(&kept).into_owned();
    if cut {
        text.push_str("\n(the rest is left out)\n");
    }
    text
}

/// `read_cut` on a thread of its own, so a program that prints much on
/// both pipes doesn't stall.
pub fn reader(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || pipe.map(read_cut).unwrap_or_default())
}

/// A chart a program left in `output/`: its file's name, and the name to
/// keep it under, its kind and its bytes, or why it isn't one.
#[derive(Debug)]
pub struct Chart {
    pub name: String,
    pub image: Result<(String, &'static str, Vec<u8>), String>,
}

/// The charts in `output/`, by name: the files named `.svg` or `.png`.
pub fn take_charts(output: &Path) -> Vec<Chart> {
    let mut names: Vec<String> = std::fs::read_dir(output)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("svg") || ext.eq_ignore_ascii_case("png")))
        .collect();
    names.sort();
    names
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let image = if i >= MAX_CHARTS { Err(format!("only {MAX_CHARTS} charts are kept from a run")) } else { read_chart(&output.join(&name), &name) };
            Chart { name, image }
        })
        .collect()
}

fn read_chart(path: &Path, name: &str) -> Result<(String, &'static str, Vec<u8>), String> {
    // The program's to write, ours to read: a link isn't followed, of either
    // kind, so no file from outside `output/` is read as a chart.
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("it isn't a file".into());
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err("it isn't a file of its own".into());
    }
    if meta.len() > MAX_CHART {
        return Err(format!("a chart of at most {} MB, please", MAX_CHART >> 20));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = crate::attachments::image_extension(&bytes).filter(|ext| matches!(*ext, "svg" | "png")).ok_or("it isn't an SVG or a PNG by its content")?;
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(40).collect();
    let stem = stem.trim_matches('-');
    Ok((if stem.is_empty() { "chart".into() } else { stem.to_owned() }, ext, bytes))
}

/// Keeps each chart taken from `output/` with `save` (given the name to
/// keep it under, its kind and its bytes; it answers the path a link has):
/// a line for the model on each, the one to show it when it was kept.
/// Without `save` nothing is kept, and each line says so.
pub fn keep_charts(charts: Vec<Chart>, mut save: Option<&mut dyn FnMut(&str, &str, &[u8]) -> Result<String, String>>) -> String {
    let mut said = String::new();
    for chart in charts {
        let name = &chart.name;
        let line = match (chart.image, &mut save) {
            (Err(why), _) => format!("output/{name} isn't kept: {why}."),
            (Ok(_), None) => format!("output/{name} isn't kept: a chart can't be added from here."),
            (Ok((stem, ext, bytes)), Some(save)) => match save(&stem, ext, &bytes) {
                // `<!-- shown -->` draws the picture itself, not only its name (src/images.ts).
                Ok(path) => format!("output/{name} is kept: put this line in your answer where the chart goes, as it is: ![{stem}]({path}) <!-- shown -->"),
                Err(e) => format!("output/{name} couldn't be kept: {e}."),
            },
        };
        said.push_str(&line);
        said.push('\n');
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg>";

    #[test]
    fn a_program_is_checked_before_it_runs() {
        assert_eq!(check_code("print(2 + 2)"), Ok(()));
        assert!(check_code("  \n").is_err());
        assert!(check_code(&"x".repeat(MAX_CODE + 1)).unwrap_err().contains("at most 20000 bytes"));
    }

    #[test]
    fn a_result_says_how_the_program_ended() {
        let ran = |code, timed_out, err: &str| Ran { code, timed_out, out: "5\n".into(), err: err.into() }.for_model(TIME_LIMIT);
        assert_eq!(ran(Some(0), false, ""), "It ran to the end.\n<output>\n5\n</output>\n");
        assert_eq!(ran(Some(1), false, "ZeroDivisionError\n"), "It failed, with exit code 1.\n<output>\n5\n</output>\n<errors>\nZeroDivisionError\n</errors>\n");
        assert!(ran(None, true, "").starts_with("It was stopped after 30 seconds, unfinished."));
        assert!(ran(None, false, "").starts_with("It was ended by a signal."));
    }

    #[test]
    fn output_past_the_cut_is_left_out_and_said_so() {
        assert_eq!(read_cut(&b"42\n"[..]), "42\n");
        let long = read_cut(&vec![b'x'; MAX_OUTPUT + 5000][..]);
        assert_eq!(long.len(), MAX_OUTPUT + "\n(the rest is left out)\n".len());
        assert!(long.ends_with("x\n(the rest is left out)\n"));
    }

    #[test]
    fn only_images_of_its_own_in_output_are_charts() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("output");
        std::fs::create_dir(&output).unwrap();
        std::fs::write(output.join("rain by month.svg"), SVG).unwrap();
        std::fs::write(output.join("notes.txt"), "not a chart").unwrap();
        std::fs::write(output.join("words.png"), "only words").unwrap();
        std::fs::write(output.join("huge.svg"), format!("{SVG}{}", " ".repeat(MAX_CHART as usize))).unwrap();
        std::fs::create_dir(output.join("folder.svg")).unwrap();
        // A file outside `output/`, reached by a link of either kind.
        let outside = dir.path().join("outside.svg");
        std::fs::write(&outside, SVG).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, output.join("linked.svg")).unwrap();
            std::fs::hard_link(&outside, output.join("same.svg")).unwrap();
        }
        let why = |name: &str| read_chart(&output.join(name), name).map(|(stem, ext, bytes)| (stem, ext, bytes.len()));
        assert_eq!(why("rain by month.svg"), Ok(("rain-by-month".to_owned(), "svg", SVG.len())));
        assert_eq!(why("words.png"), Err("it isn't an SVG or a PNG by its content".to_owned()));
        assert_eq!(why("huge.svg"), Err("a chart of at most 2 MB, please".to_owned()));
        assert_eq!(why("folder.svg"), Err("it isn't a file".to_owned()));
        #[cfg(unix)]
        assert_eq!((why("linked.svg"), why("same.svg")), (Err("it isn't a file".to_owned()), Err("it isn't a file of its own".to_owned())));

        // The lines for the model: kept with the line that shows it, or why not; a file not named as an image isn't looked at.
        for more in ["huge.svg", "folder.svg", "linked.svg", "same.svg"] {
            let _ = std::fs::remove_file(output.join(more)).or_else(|_| std::fs::remove_dir(output.join(more)));
        }
        let charts = take_charts(&output);
        assert_eq!(charts.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["rain by month.svg", "words.png"]);
        let mut saved = Vec::new();
        let said = keep_charts(charts, Some(&mut |stem: &str, ext: &str, _: &[u8]| {
            saved.push(format!("{stem}.{ext}"));
            Ok(format!("attachments/2026-03-04/{stem}.{ext}"))
        }));
        assert_eq!(saved, ["rain-by-month.svg"]);
        assert_eq!(said, "output/rain by month.svg is kept: put this line in your answer where the chart goes, as it is: ![rain-by-month](attachments/2026-03-04/rain-by-month.svg) <!-- shown -->\noutput/words.png isn't kept: it isn't an SVG or a PNG by its content.\n");
        assert_eq!(keep_charts(take_charts(&output), None), "output/rain by month.svg isn't kept: a chart can't be added from here.\noutput/words.png isn't kept: it isn't an SVG or a PNG by its content.\n");
    }

    #[test]
    fn only_four_charts_are_kept_from_a_run() {
        let dir = tempfile::tempdir().unwrap();
        for n in 1..=5 {
            std::fs::write(dir.path().join(format!("c{n}.svg")), SVG).unwrap();
        }
        let charts = take_charts(dir.path());
        assert_eq!(charts.iter().filter(|c| c.image.is_ok()).count(), MAX_CHARTS);
        assert_eq!(charts[4].image.as_ref().unwrap_err(), "only 4 charts are kept from a run");
    }
}

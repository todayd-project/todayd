//! The reader's judge measured against a corpus of real pages (epic
//! `reader.md`, READ-1): pages saved once from the web links of a journal,
//! each labelled by hand `reader`, `browser` or `either` (it reads
//! acceptably both ways: right whatever the judge says).
//!
//!     cargo run --release -p todayd-pod --example reader_corpus -- <folder>
//!
//! The folder (kept outside the repository: its pages show what I read)
//! has `corpus.tsv` (a number, where the link was, its address),
//! `pages/<number>.html`, and `labels.tsv` (a number, its label, a note).
//! Printed: a line a page with what the judge went by, then what it got
//! wrong each way. With `--write <folder>`, each page's markdown too.

use std::{collections::BTreeMap, fs, path::PathBuf};

use reqwest::Url;
use todayd_core::articles;
use todayd_pod::agent::reader::{self, Verdict};

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = PathBuf::from(args.next().expect("the corpus's folder"));
    let write = (args.next().as_deref() == Some("--write")).then(|| PathBuf::from(args.next().expect("a folder to write to")));
    let labels: BTreeMap<String, String> = fs::read_to_string(folder.join("labels.tsv")).unwrap_or_default().lines().filter_map(|l| l.split('\t').collect::<Vec<_>>().get(..2).map(|p| (p[0].to_owned(), p[1].to_owned()))).collect();
    let (mut right, mut wrongly_reader, mut wrongly_browser, mut unlabelled) = (0, Vec::new(), Vec::new(), 0);
    for line in fs::read_to_string(folder.join("corpus.tsv")).expect("corpus.tsv").lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let [number, kind, address] = parts[..] else { continue };
        let Ok(at) = Url::parse(address) else { continue };
        let (verdict, why, page) = if articles::never(address) {
            ("browser", "never, by its address".to_owned(), None)
        } else {
            match fs::read(folder.join("pages").join(format!("{number}.html"))).map_err(|e| e.to_string()).and_then(|html| if html.starts_with(b"%PDF") { Err("a PDF".to_owned()) } else { reader::extract(&String::from_utf8_lossy(&html), &at) }) {
                Err(why) => ("browser", why, None),
                Ok(page) => match reader::judge(&page) {
                    Verdict::Reader => ("reader", String::new(), Some(page)),
                    Verdict::Browser(why) => ("browser", why.to_owned(), Some(page)),
                },
            }
        };
        let host = at.host_str().unwrap_or_default().trim_start_matches("www.");
        let numbers = page.as_ref().map(|p| format!("{:>5} {:>5} {:>3} {:>3} {}{}", p.words, p.prose, p.paragraphs, p.pictures, if p.labelled { 'L' } else { '-' }, if p.paid { 'P' } else { '-' })).unwrap_or_else(|| format!("{:>22}", ""));
        let title: String = page.as_ref().map(|p| p.title.chars().take(48).collect()).unwrap_or_default();
        let label = labels.get(number).map(String::as_str).unwrap_or("?");
        let mark = match (label, verdict) {
            ("?", _) => {
                unlabelled += 1;
                ' '
            }
            (l, v) if l == v || l == "either" => {
                right += 1;
                ' '
            }
            (_, "reader") => {
                wrongly_reader.push(number.to_owned());
                '!'
            }
            _ => {
                wrongly_browser.push(number.to_owned());
                '!'
            }
        };
        println!("{mark} {number} {kind:<6} {verdict:<7} {label:<7} {numbers} {host:<26.26} {title}{}", if why.is_empty() { String::new() } else { format!("  [{why}]") });
        if let (Some(dir), Some(page)) = (&write, &page) {
            let _ = fs::create_dir_all(dir);
            let _ = fs::write(dir.join(format!("{number}.md")), format!("title: {}\nauthor: {}\nsite: {}\npublished: {:?}\n\n{}\n", page.title, page.author, page.site, page.published, page.markdown));
        }
    }
    println!("\nright {right}, read here wrongly {} {wrongly_reader:?}, sent to the browser wrongly {} {wrongly_browser:?}, not labelled {unlabelled}", wrongly_reader.len(), wrongly_browser.len());
}

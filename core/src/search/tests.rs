use std::{fs, path::Path};

use super::*;

const TODAY: &str = "2026-10-27";

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    dir: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("journal");
    let dir = tmp.path().join("cache").join("search");
    fs::create_dir_all(&root).unwrap();
    Fixture { root: root.canonicalize().unwrap(), dir, _tmp: tmp }
}

fn write(root: &Path, date: &str, text: &str) {
    fs::write(root.join(format!("{date}.md")), text).unwrap();
}

/// The results with every word of `query`.
fn found(index: &SearchIndex, query: &str) -> Vec<(String, Kind, String, u64)> {
    let hits = index.search(&Query::parse(&format!("{query} ")), TODAY, 20).unwrap();
    hits.into_iter().filter(|h| !h.partial).map(|h| (h.date, h.kind, h.label, h.ordinal)).collect()
}

const DAY: &str = "\
<!-- section markets plugin=stocks color=amber filled 07:02 -->
## Markets
S&P 500 6,712 (+0.4%)
<!-- section notes -->
## Notes
Call the plumber.
<!-- entry 09:12 -->
Dentist moved to Friday.

<!-- entry 14:30 edited 16:02 via phone -->
회의에서 search 이야기를 했다.
";

#[test]
fn finds_entries_and_sections_but_not_markers() {
    let f = fixture();
    write(&f.root, "2026-10-26", DAY);
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    assert!(!index.ready());
    assert_eq!(index.catch_up().unwrap(), 1);
    assert!(index.ready());

    assert_eq!(found(&index, "dentist"), [("2026-10-26".into(), Kind::Entry, "09:12".into(), 0)]);
    assert_eq!(found(&index, "Plumber"), [("2026-10-26".into(), Kind::Section, "notes".into(), 1)]);
    assert_eq!(found(&index, "markets"), [("2026-10-26".into(), Kind::Section, "markets".into(), 0)]);
    assert_eq!(found(&index, "회의 search"), [("2026-10-26".into(), Kind::Entry, "14:30".into(), 1)]);
    // Every word must match.
    assert!(found(&index, "dentist plumber").is_empty());
    // The markers' words aren't the day's text.
    for word in ["entry", "section", "plugin", "stocks", "amber", "phone", "edited"] {
        assert!(found(&index, word).is_empty(), "{word}");
    }
    assert!(found(&index, "").is_empty());
}

#[test]
fn a_hand_written_day_is_its_preamble() {
    let f = fixture();
    write(&f.root, "2019-03-14", "# Pi day\n\nBaked a pie.\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    assert_eq!(found(&index, "pie"), [("2019-03-14".into(), Kind::Preamble, String::new(), 0)]);
}

#[test]
fn only_day_files_are_indexed() {
    let f = fixture();
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\nreal\n");
    fs::write(f.root.join("notes.md"), "elsewhere\n").unwrap();
    fs::write(f.root.join("2026-02-30.md"), "elsewhere\n").unwrap();
    fs::create_dir(f.root.join("2026-10-25.md")).unwrap();
    fs::create_dir_all(f.root.join("sub")).unwrap();
    fs::write(f.root.join("sub/2026-10-24.md"), "elsewhere\n").unwrap();
    fs::write(f.root.join("outside.md"), "elsewhere\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(f.root.join("outside.md"), f.root.join("2026-10-23.md")).unwrap();
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    assert_eq!(index.catch_up().unwrap(), 1);
    assert_eq!(found(&index, "real").len(), 1);
    assert!(found(&index, "elsewhere").is_empty());
}

#[test]
fn a_changed_day_is_found_at_the_next_search() {
    let f = fixture();
    write(&f.root, TODAY, "<!-- entry 09:00 -->\nfirst draft\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();

    write(&f.root, TODAY, "<!-- entry 09:00 -->\nsecond thoughts\n\n<!-- entry 10:00 -->\nmore thoughts\n");
    index.update_day(TODAY).unwrap();
    // No commit: the search makes it.
    assert!(found(&index, "draft").is_empty());
    assert_eq!(found(&index, "thoughts").len(), 2);

    fs::remove_file(f.root.join(format!("{TODAY}.md"))).unwrap();
    index.update_day(TODAY).unwrap();
    assert!(found(&index, "thoughts").is_empty());
    assert!(index.update_day("not-a-date").is_err());
}

#[test]
fn launch_catches_up_with_days_changed_while_closed() {
    let f = fixture();
    write(&f.root, "2026-10-24", "<!-- entry 09:00 -->\nkept\n");
    write(&f.root, "2026-10-25", "<!-- entry 09:00 -->\nedited later\n");
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\ndeleted later\n");
    {
        let index = SearchIndex::open(&f.dir, &f.root).unwrap();
        assert_eq!(index.catch_up().unwrap(), 3);
    }
    // Reopened with nothing changed: nothing to do.
    {
        let index = SearchIndex::open(&f.dir, &f.root).unwrap();
        assert_eq!(index.catch_up().unwrap(), 0);
        assert_eq!(found(&index, "kept").len(), 1);
        // An edit in another editor while the app runs, caught up before a
        // search, and only that day.
        write(&f.root, "2026-10-24", "<!-- entry 09:00 -->\nkept, and edited elsewhere\n");
        assert_eq!(index.catch_up().unwrap(), 1);
        assert_eq!(index.catch_up().unwrap(), 0);
        assert_eq!(found(&index, "elsewhere").len(), 1);
        // One reindexed by hand is known to be up to date.
        write(&f.root, "2026-10-24", "<!-- entry 09:00 -->\nkept\n");
        index.update_day("2026-10-24").unwrap();
        assert_eq!(index.catch_up().unwrap(), 0);
    }
    write(&f.root, "2026-10-25", "<!-- entry 09:00 -->\nrewritten elsewhere\n");
    fs::remove_file(f.root.join("2026-10-26.md")).unwrap();
    write(&f.root, "2026-10-27", "<!-- entry 09:00 -->\nsynced from the other computer\n");

    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    assert_eq!(index.catch_up().unwrap(), 3);
    assert_eq!(found(&index, "kept").len(), 1);
    assert!(found(&index, "later").is_empty());
    assert_eq!(found(&index, "rewritten").len(), 1);
    assert_eq!(found(&index, "synced").len(), 1);
}

#[test]
fn a_damaged_or_old_index_is_made_anew_and_the_journal_left_alone() {
    let f = fixture();
    write(&f.root, "2026-10-26", DAY);
    SearchIndex::open(&f.dir, &f.root).unwrap().catch_up().unwrap();
    let journal_before = fs::read(f.root.join("2026-10-26.md")).unwrap();

    // Another version's index.
    let meta = f.dir.join("meta.json");
    let text = fs::read_to_string(&meta).unwrap().replace(VERSION, "todayd-search 0");
    fs::write(&meta, text).unwrap();
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    assert!(found(&index, "dentist").is_empty());
    assert_eq!(index.catch_up().unwrap(), 1);
    assert_eq!(found(&index, "dentist").len(), 1);
    drop(index);

    // A damaged one.
    fs::write(&meta, "{ not json").unwrap();
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    assert_eq!(index.catch_up().unwrap(), 1);
    drop(index);

    // A deleted one.
    fs::remove_dir_all(&f.dir).unwrap();
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    assert_eq!(index.catch_up().unwrap(), 1);

    assert_eq!(fs::read(f.root.join("2026-10-26.md")).unwrap(), journal_before);
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 1);
}

#[test]
fn an_index_in_use_is_left_alone() {
    let f = fixture();
    write(&f.root, "2026-10-26", DAY);
    let first = SearchIndex::open(&f.dir, &f.root).unwrap();
    first.catch_up().unwrap();
    let Err(e) = SearchIndex::open(&f.dir, &f.root) else { panic!("opened twice") };
    assert_eq!(e.kind, "busy");
    assert_eq!(found(&first, "dentist").len(), 1);
}

#[test]
fn the_index_is_never_kept_in_the_journal() {
    let f = fixture();
    let Err(e) = SearchIndex::open(&f.root.join(".todayd/search"), &f.root) else { panic!("opened") };
    assert_eq!(e.kind, "invalid");
    assert!(!f.root.join(".todayd").exists());
}

#[test]
fn recent_days_weigh_more_but_a_much_better_match_wins() {
    let f = fixture();
    write(&f.root, "2026-10-20", "<!-- entry 09:00 -->\ndentist again\n");
    write(&f.root, "2025-10-20", "<!-- entry 09:00 -->\ndentist once\n");
    write(&f.root, "2020-01-01", "<!-- entry 09:00 -->\ndentist dentist dentist dentist\n");
    write(&f.root, "2020-01-02", "<!-- entry 09:00 -->\nroadtrip\n");
    write(
        &f.root,
        "2026-10-26",
        &format!("<!-- entry 09:00 -->\nroadtrip {}\n", "filler words of a long pasted article ".repeat(30)),
    );
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let dates = |q| found(&index, q).into_iter().map(|h| h.0).collect::<Vec<_>>();
    assert_eq!(dates("dentist")[..2], ["2026-10-20", "2025-10-20"]);
    assert_eq!(dates("roadtrip"), ["2020-01-02", "2026-10-26"]);
}

#[test]
fn ties_go_to_the_later_day_and_place() {
    let f = fixture();
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\nsame words\n\n<!-- entry 10:00 -->\nsame words\n");
    write(&f.root, "2026-10-27", "<!-- entry 09:00 -->\nsame words\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let hits = index.search(&Query::parse("same "), "2026-12-31", 20).unwrap();
    let order: Vec<_> = hits.iter().map(|h| (h.date.as_str(), h.label.as_str())).collect();
    assert_eq!(order, [("2026-10-27", "09:00"), ("2026-10-26", "10:00"), ("2026-10-26", "09:00")]);
}

#[test]
fn recency_halves_toward_its_floor() {
    assert_eq!(recency(0), 1.0);
    assert_eq!(recency(-3), 1.0);
    assert!((recency(HALF_LIFE_DAYS as i64) - (OLDEST_WEIGHT + (1.0 - OLDEST_WEIGHT) / 2.0)).abs() < 1e-9);
    assert!(recency(10_000) - OLDEST_WEIGHT < 1e-6);
}

/// The hints for `typed`, six at most, with no search made before.
fn hints(index: &SearchIndex, typed: &str) -> Vec<String> {
    index.hints(typed, &[], TODAY, 6).unwrap()
}

#[test]
fn hints_are_my_words_that_start_as_typed() {
    let f = fixture();
    write(&f.root, "2026-10-25", "<!-- entry 09:00 -->\nDentist at nine\n<!-- entry 10:00 -->\nthe dentist called, Café Dental\n");
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\na dent in the car, then the dental plan\n<!-- entry 10:00 -->\ndent fixed\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    // The most used first; a word written once after those.
    assert_eq!(hints(&index, "De"), ["dent", "dental", "dentist"]);
    assert_eq!(index.hints("den", &[], TODAY, 1).unwrap(), ["dent"]);
    // Never the word typed itself; accents folded as the index folds.
    assert_eq!(hints(&index, "dent"), ["dental", "dentist"]);
    assert_eq!(hints(&index, "CAF"), ["cafe"]);
    // One letter, nothing alike, more than a word: none.
    assert!(hints(&index, "d").is_empty());
    assert!(hints(&index, "zz").is_empty());
    assert!(hints(&index, "den,").is_empty());
    assert!(hints(&index, "x-den").is_empty());
    // A small word no search looks for is no hint.
    assert_eq!(hints(&index, "th"), ["then"]);
}

#[test]
fn hints_leave_out_what_i_did_not_write() {
    let f = fixture();
    let day = "\
<!-- section markets plugin=stocks filled 07:02 -->
## Markets
Portfolio up, portable gains
<!-- section notes -->
## Notes
Port the script, portrait for the wall.
<!-- entry 09:00 -->
The porch needs paint https://example.com/portal/porcelain and [the porter](https://example.org/portfolio-page)
`portmap --all` and the id po7f3a9c21d4 in 2024
```
portage emerge
```
<!-- reply 09:05 by milo -->
Porcupines and portmanteaus are unrelated to your porch.
<!-- reply 09:10 -->
Fine, the porch then.
";
    write(&f.root, "2026-10-26", day);
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    // Mine: the entry, my reply, my section, a link's words. Not the agent's reply, a tool's section, an address, code or an id.
    assert_eq!(hints(&index, "po"), ["porch", "port", "porter", "portrait"]);
    assert!(hints(&index, "20").is_empty());
    // All of it is still searched.
    assert_eq!(found(&index, "porcupines").len(), 1);
    assert_eq!(found(&index, "portfolio").len(), 2);
}

#[test]
fn a_hint_used_lately_comes_before_one_used_more_long_ago() {
    let f = fixture();
    let mut old = String::new();
    for hour in 10..14 {
        old.push_str(&format!("<!-- entry {hour}:00 -->\nthe marathon plan\n"));
    }
    write(&f.root, "2024-01-10", &old);
    write(&f.root, "2026-10-25", "<!-- entry 09:00 -->\nmarmalade on toast\n<!-- entry 10:00 -->\nmore marmalade\n<!-- entry 11:00 -->\nmarmalade again, and a marmelade typo\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    // Three entries this week outweigh four of years ago (each 0.3 by then).
    assert_eq!(hints(&index, "mar"), ["marmalade", "marathon", "marmelade"]);
}

#[test]
fn a_word_in_more_than_a_fifth_of_the_entries_is_no_hint() {
    let f = fixture();
    let mut day = String::new();
    for i in 0..100 {
        let word = if i < 30 { "standup" } else if i < 45 { "stapler" } else { "lunch" };
        day.push_str(&format!("<!-- entry {:02}:{:02} -->\n{word} done\n", 8 + i / 60, i % 60));
    }
    write(&f.root, "2026-10-26", &day);
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    assert_eq!(hints(&index, "sta"), ["stapler"]);
    assert_eq!(found(&index, "standup").len(), 20);
}

#[test]
fn hints_go_with_the_words_already_in_the_box() {
    let f = fixture();
    let day = "\
<!-- entry 09:00 -->
dentist sent the invoice
<!-- entry 10:00 -->
paid the dentist invoice, insurance covers half
<!-- entry 11:00 -->
indexing the photos
<!-- entry 12:00 -->
indexing again, then more indexing
<!-- entry 13:00 -->
indexing done
<!-- entry 14:00 -->
interview on Monday, bring the invoice
";
    write(&f.root, "2026-10-26", day);
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    // Alone, by use.
    assert_eq!(hints(&index, "in"), ["indexing", "invoice", "insurance", "interview"]);
    // After "dentist": the words of its entries first, then one searched before, then the rest.
    let searched = ["interview monday".to_owned()];
    assert_eq!(index.hints("dentist in", &searched, TODAY, 6).unwrap(), ["invoice", "insurance", "interview", "indexing"]);
    assert_eq!(hints(&index, "Dentist in"), ["invoice", "insurance", "indexing", "interview"]);
    // After a space, before any letter: only what goes with the box's words, none of them again.
    assert_eq!(hints(&index, "dentist "), ["invoice", "covers", "half", "insurance", "paid", "sent"]);
    assert_eq!(hints(&index, "dentist invoice "), ["covers", "half", "insurance", "paid", "sent"]);
    assert_eq!(hints(&index, "dentist i"), ["invoice", "insurance"]);
    // The earlier words found nowhere: the word being typed alone.
    assert_eq!(hints(&index, "plumber in"), ["indexing", "invoice", "insurance", "interview"]);
    assert!(hints(&index, "plumber ").is_empty());
    assert!(hints(&index, " ").is_empty());
}

#[test]
fn korean_hints_are_whole_words_without_particles() {
    let f = fixture();
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\n회의에서 search 이야기를 했다\n<!-- entry 10:00 -->\n회의록 정리, 회의는 길었다\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    assert_eq!(hints(&index, "회"), ["회의", "회의록"]);
    assert_eq!(hints(&index, "회의"), ["회의록"]);
    assert_eq!(hints(&index, "이야"), ["이야기"]);
    // 회의 is in two entries; the others were written once.
    assert_eq!(hints(&index, "search "), ["회의", "이야기", "했다"]);
}

#[test]
fn a_changed_day_changes_the_hints() {
    let f = fixture();
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\nplumber booked\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    assert_eq!(hints(&index, "pl"), ["plumber"]);
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\nplasterer booked\n");
    index.update_day("2026-10-26").unwrap();
    assert_eq!(hints(&index, "pl"), ["plasterer"]);
}

/// On a large journal (8 MB of text): run
/// by hand, `cargo test -p todayd-core hints_are_quick -- --ignored --nocapture`.
#[test]
#[ignore = "builds an 8 MB journal"]
fn hints_are_quick_on_a_large_journal() {
    let f = fixture();
    // Made-up words, some 60,000 of them: a few common, most rare.
    let syllables = ["ka", "lo", "mi", "ne", "tu", "ra", "so", "vi", "pe", "da", "fu", "gi", "ho", "je", "bu", "zy"];
    let word = |n: usize| (0..4).map(|k| syllables[(n >> (4 * k)) % 16]).collect::<String>();
    let mut seed = 7usize;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        // The square of an even draw: a low number comes up far more often.
        let r = (seed >> 33) % 8000;
        r * r / 1000
    };
    let mut bytes = 0;
    let mut day = NaiveDate::from_ymd_opt(2016, 1, 1).unwrap();
    while bytes < 8_000_000 {
        let mut text = String::new();
        for entry in 0..12 {
            text.push_str(&format!("<!-- entry {:02}:00 -->\n", 8 + entry));
            for _ in 0..40 {
                text.push_str(&word(next()));
                text.push(' ');
            }
            text.push('\n');
        }
        bytes += text.len();
        write(&f.root, &day.to_string(), &text);
        day = day.succ_opt().unwrap();
    }
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let today = day.to_string();
    // A common word and a rare one.
    let (first, second) = (word(1), word(900));
    for typed in ["ka".to_owned(), "kalo".to_owned(), format!("{first} "), format!("{first} k"), format!("{second} "), format!("{first} {second} ")] {
        let started = Instant::now();
        let found = index.hints(&typed, &[], &today, 6).unwrap();
        let took = started.elapsed();
        println!("{typed:?}: {} hints in {took:?}", found.len());
        assert!(!found.is_empty(), "{typed:?} has no hints");
        assert!(took < Duration::from_millis(150), "{typed:?} took {took:?}");
    }
}

#[test]
fn the_word_being_typed_matches_as_a_prefix_below_the_whole_word() {
    let f = fixture();
    write(&f.root, "2026-10-25", "<!-- entry 09:00 -->\ndentist at nine\n");
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\na dent in the car\n");
    write(&f.root, "2026-10-27", "<!-- entry 09:00 -->\ndental floss\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let dates = |q: &str| index.search(&Query::parse(q), TODAY, 20).unwrap().into_iter().map(|h| h.date).collect::<Vec<_>>();
    assert_eq!(dates("dent")[0], "2026-10-26");
    assert_eq!(dates("dent").len(), 3);
    assert_eq!(dates("dent "), ["2026-10-26"]);
    assert_eq!(dates("dentist ni"), ["2026-10-25"]);
    assert!(dates("dentxq").is_empty());
    assert!(dates("zzz").is_empty());
}

#[test]
fn a_small_typo_still_finds_it_below_the_exact_word() {
    let f = fixture();
    write(&f.root, "2026-10-25", "<!-- entry 09:00 -->\ndentist at nine\n");
    // A typo in the text, on a later day and a rarer word: still below.
    write(&f.root, "2026-10-27", "<!-- entry 09:00 -->\ndentsit at ten\n");
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\ndesk at noon\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let dates = |q: &str| index.search(&Query::parse(q), TODAY, 20).unwrap().into_iter().map(|h| h.date).collect::<Vec<_>>();
    assert_eq!(dates("dentist "), ["2026-10-25", "2026-10-27"]);
    assert_eq!(dates("dentsit "), ["2026-10-27", "2026-10-25"]);
    assert_eq!(dates("dentits at ni"), ["2026-10-25"]);
    // Short words aren't guessed at.
    assert!(dates("dusk ").is_empty());
}

#[test]
fn korean_words_are_found_across_their_endings() {
    let f = fixture();
    write(&f.root, "2026-10-24", "<!-- entry 09:00 -->\n주간 회의에서 search 이야기를 했다.\n");
    write(&f.root, "2026-10-25", "<!-- entry 09:00 -->\n회의를 미뤘다, standup은 그대로\n");
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\n치과 예약. 책을 읽었다\n");
    write(&f.root, "2026-10-27", "<!-- entry 09:00 -->\n회사 일\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let dates = |q: &str| {
        let hits = index.search(&Query::parse(q), TODAY, 20).unwrap();
        let mut d = hits.into_iter().filter(|h| !h.partial).map(|h| h.date).collect::<Vec<_>>();
        d.sort();
        d
    };
    assert_eq!(dates("회의 "), ["2026-10-24", "2026-10-25"]);
    assert_eq!(dates("회의에서 "), ["2026-10-24", "2026-10-25"]);
    assert_eq!(dates("회의를 search"), ["2026-10-24"]);
    assert_eq!(dates("standup 회의"), ["2026-10-25"]);
    assert_eq!(dates("치과에서 "), ["2026-10-26"]);
    assert_eq!(dates("책 "), ["2026-10-26"]);
    assert_eq!(dates("회"), ["2026-10-24", "2026-10-25", "2026-10-27"]);
}

#[test]
fn a_time_said_limits_the_results_to_its_days() {
    let f = fixture();
    write(&f.root, "2026-03-10", "<!-- entry 09:00 -->\ndentist in march\n");
    write(&f.root, "2026-10-20", "<!-- entry 09:00 -->\ndentist again\n\n<!-- entry 10:00 -->\nplumber\n");
    write(&f.root, "2026-10-21", "<!-- section notes -->\n## Notes\nnothing much\n<!-- entry 08:00 -->\ncoffee\n");
    write(&f.root, "2026-10-27", "<!-- entry 09:00 -->\ndentist today\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let today = "2026-10-28";
    let hits = |q: &str| {
        let query = Query::with_dates(q, today.parse().unwrap(), chrono::Weekday::Mon);
        index.search(&query, today, 20).unwrap().into_iter().map(|h| format!("{} {}", h.date, h.label)).collect::<Vec<_>>()
    };
    assert_eq!(hits("dentist last march"), ["2026-03-10 09:00"]);
    assert_eq!(hits("dentist last week"), ["2026-10-20 09:00"]);
    assert_eq!(hits("dentist yesterday"), ["2026-10-27 09:00"]);
    assert!(hits("dentist 2025").is_empty());
    // A time alone: its entries and sections, newest first.
    assert_eq!(hits("last week"), ["2026-10-21 08:00", "2026-10-21 notes", "2026-10-20 10:00", "2026-10-20 09:00"]);
    assert_eq!(hits("지난주"), hits("last week"));
}

#[test]
fn entries_with_most_of_the_words_follow_those_with_all() {
    let f = fixture();
    write(&f.root, "2026-10-20", "<!-- entry 09:00 -->\nmeeting with the dentist\n");
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\ndentist meeting moved\n");
    write(&f.root, "2026-10-27", "<!-- entry 09:00 -->\nthe dentist\n\n<!-- entry 10:00 -->\nplumber\n");
    // As in any journal, "the" is in most entries, so it weighs little.
    for day in 10..18 {
        write(&f.root, &format!("2026-10-{day}"), "<!-- entry 09:00 -->\nthe rest of the day\n");
    }
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let hits = |q: &str| {
        let hits = index.search(&Query::parse(q), TODAY, 20).unwrap();
        hits.into_iter().map(|h| format!("{}{}", h.date, if h.partial { " partial" } else { "" })).collect::<Vec<_>>()
    };
    // "with" and "the" aren't searched for beside other words (ASK-3), so both meetings have every word, the newer first; then one of two (half).
    assert_eq!(hits("meeting with the dentist "), ["2026-10-26", "2026-10-20", "2026-10-27 partial"]);
    // Every word first, though older; then two of three, not one.
    assert_eq!(hits("meeting moved dentist tomorrow "), ["2026-10-26 partial", "2026-10-20 partial"]);
    assert_eq!(hits("dentist plumber "), ["2026-10-27 partial", "2026-10-27 partial", "2026-10-26 partial", "2026-10-20 partial"]);
    // One word: no partial results.
    assert_eq!(hits("plumber "), ["2026-10-27"]);
    assert!(hits("zebra quokka ").is_empty());
}

#[test]
fn other_forms_of_a_word_and_its_accents_are_found() {
    let f = fixture();
    write(&f.root, "2026-10-25", "<!-- entry 09:00 -->\ntwo books on cities\n");
    write(&f.root, "2026-10-26", "<!-- entry 09:00 -->\nthe book about a city\n");
    write(&f.root, "2026-10-27", "<!-- entry 09:00 -->\nCafé naïve\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let dates = |q: &str| found(&index, q).into_iter().map(|h| h.0).collect::<Vec<_>>();
    // The word as written first, then its other forms.
    assert_eq!(dates("book"), ["2026-10-26", "2026-10-25"]);
    assert_eq!(dates("books"), ["2026-10-25", "2026-10-26"]);
    assert_eq!(dates("city book"), ["2026-10-26", "2026-10-25"]);
    assert_eq!(dates("cafe naive"), ["2026-10-27"]);
    assert_eq!(dates("CAFÉ"), ["2026-10-27"]);
}

#[test]
fn a_reply_is_found_with_its_entry_and_its_marker_is_not() {
    let f = fixture();
    write(&f.root, "2026-10-26", "<!-- entry 09:12 -->\nA week or a month?\n<!-- reply 09:40 -->\nA month costs 40 MB.\n<!-- entry 10:30 -->\nLunch.\n");
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    assert_eq!(found(&index, "costs"), [("2026-10-26".into(), Kind::Entry, "09:12".into(), 0)]);
    assert!(found(&index, "reply").is_empty());
    // Its snippet is the reply's words, the match marked, and the editor finds it on its line.
    let hits = index.search(&Query::parse("costs "), TODAY, 20).unwrap();
    let shown = found::show(&f.root, &hits, &Query::parse("costs "), TODAY);
    let snippet: String = shown[0].snippet.iter().map(|p| p.text.as_str()).collect();
    assert!(snippet.contains("A month costs 40 MB."), "{snippet}");
    assert!(shown[0].snippet.iter().any(|p| p.hit && p.text == "costs"));
    let text = fs::read_to_string(f.root.join("2026-10-26.md")).unwrap();
    assert_eq!(locate(&text, Kind::Entry, 0, &Query::parse("costs ")).unwrap().matches[0].line, 4);
    // The entry after a thread is still where search says it is.
    let at = locate(&fs::read_to_string(f.root.join("2026-10-26.md")).unwrap(), Kind::Entry, 1, &Query::parse("lunch "));
    assert_eq!(at.map(|l| l.line), Some(5));
}

/// Epic links (LINK-3): a log a note's document links is found by the
/// note's title, words its own text never says; when the note's file
/// changes, the day is read again though its own file didn't. A log only
/// proposed in the note's New is no link, so not found by it.
#[test]
fn a_log_a_note_links_is_found_by_the_notes_title_and_not_one_only_proposed() {
    let f = fixture();
    write(&f.root, "2026-10-20", "<!-- entry 09:00 -->\nTwo Alex Kims at rival startups, and how to tell them apart\n<!-- entry 10:00 -->\nSoba near the station\n");
    fs::create_dir_all(f.root.join("notes")).unwrap();
    let note = f.root.join("notes/pantry.md");
    fs::write(&note, "---\ntitle: pantry\nstatus: active\n---\n\nNothing yet.\n").unwrap();
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    index.catch_up().unwrap();
    let entries = |query: &str| found(&index, query).into_iter().map(|(_, _, label, _)| label).collect::<Vec<_>>();
    assert!(entries("pantry").is_empty());
    assert_eq!(entries("alex"), ["09:00"]);
    // Only proposed in its New, with the agent's line: not found by the note's name, nor by the line.
    fs::write(&note, "---\ntitle: pantry\nstatus: active\n---\n\n## New\n\n- [Two Alex Kims](../2026-10-20.md#09:00): adds how it dedupes people across sources\n\nNothing yet.\n").unwrap();
    index.catch_up().unwrap();
    assert!(entries("pantry").is_empty() && entries("dedupes").is_empty());
    // Linked in its document: found by the note's name.
    fs::write(&note, "---\ntitle: pantry\nstatus: active\n---\n\n- People are told apart by employer ([Two Alex Kims](../2026-10-20.md#09:00)).\n").unwrap();
    // The note, and the day it now links.
    assert_eq!(index.catch_up().unwrap(), 2);
    assert_eq!(entries("pantry"), ["09:00"]);
    assert_eq!(entries("pantry alex"), ["09:00"]);
    assert_eq!(index.links().of("2026-10-20.md#09:00").len(), 1);
    // Nothing changed: nothing read again. Opened again: the same.
    assert_eq!(index.catch_up().unwrap(), 0);
    drop(index);
    let index = SearchIndex::open(&f.dir, &f.root).unwrap();
    assert_eq!(index.catch_up().unwrap(), 0);
    // Unlinked: by its own words alone again.
    fs::write(&note, "---\ntitle: pantry\nstatus: active\n---\n\n- People are told apart by employer.\n").unwrap();
    assert_eq!(index.catch_up().unwrap(), 2);
    let entries = |query: &str| found(&index, query).into_iter().map(|(_, _, label, _)| label).collect::<Vec<_>>();
    assert!(entries("pantry").is_empty());
    assert_eq!(entries("alex"), ["09:00"]);
    // An index made without them never has them.
    fs::write(&note, "---\ntitle: pantry\nstatus: active\n---\n\n[Two Alex Kims](../2026-10-20.md#09:00)\n").unwrap();
    let plain = SearchIndex::open(&f.root.parent().unwrap().join("cache/plain"), &f.root).unwrap().without_links();
    plain.catch_up().unwrap();
    assert!(found(&plain, "pantry").is_empty());
}

/// `quality`: the notes' logs as questions with known answers.
#[test]
fn quality_asks_for_each_linked_log_by_its_notes_title() {
    use super::{links::Links, quality::measure};
    let f = fixture();
    write(&f.root, "2026-10-20", "<!-- entry 09:00 -->\nTwo Alex Kims at rival startups\n<!-- entry 10:00 -->\npantry keeps a timeline under each page\n");
    fs::create_dir_all(f.root.join("notes")).unwrap();
    fs::write(f.root.join("notes/pantry.md"), "---\nstatus: active\n---\n\n- [Two Alex Kims](../2026-10-20.md#09:00)\n- [Timeline](../2026-10-20.md#10:00)\n").unwrap();
    let links = Links::read(&f.root);
    let plain = SearchIndex::open(&f.dir, &f.root).unwrap().without_links();
    plain.catch_up().unwrap();
    // By its own words: the title finds the log that says it, not the other.
    let title = measure(&plain, &links, TODAY, 20).unwrap();
    assert_eq!(title.asked.iter().map(|a| (a.log.as_str(), a.rank)).collect::<Vec<_>>(), [("2026-10-20.md#09:00", None), ("2026-10-20.md#10:00", Some(1))]);
    assert_eq!((title.within(5), title.mean_reciprocal_rank()), (1, 0.5));
    // With the notes' words, the title finds both.
    let linked = SearchIndex::open(&f.root.parent().unwrap().join("cache/linked"), &f.root).unwrap();
    linked.catch_up().unwrap();
    assert_eq!(measure(&linked, &links, TODAY, 20).unwrap().within(5), 2);
}

//! What is read of the days: one day's log whole, and a search by words
//! over the days and the notes, as the app's search finds them; mixed with
//! a search by meaning when the app runs its model for a local journal
//! (`Meaning`), as a pod's agent's search is.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

use todayd_core::{
    journal::{self, Journal},
    memory,
    search::{
        self, Found, Kind, Piece, Query, SearchIndex, When,
        embed::{self, Embedder},
        meaning::{self, MeaningHit, NoteHit, Vectors},
        more,
    },
    settings,
};

/// Tries at opening the index, a tenth of a second apart: another session's
/// server may be searching (an index has one writer).
const OPEN_TRIES: usize = 30;

/// The most facts a search gives, as the pod's agent's search does.
const FACTS_MOST: usize = 6;
/// The most rows of my weeks' plans a search gives.
const PLAN_MOST: usize = 6;

/// The results found by meaning alone a search gives, at most, of the days
/// and of the notes each: the agent reads them and judges, as on a pod.
const MAX_RELATED: usize = 5;

/// What marks a result found by meaning alone, in a pod's agent's words.
const RELATED: &str = " (related: found by meaning, with none of the words)";

/// Search by meaning for a local journal: the model the app runs on this
/// computer while a run is under way, and the folder of the vectors the
/// app keeps for the journal (`--meaning` and `--vectors`). The vectors are
/// only read here: the app alone writes them.
pub struct Meaning {
    embedder: Arc<dyn Embedder>,
    vectors: PathBuf,
    /// What waits on the model: the server itself reads a line and writes a line.
    runtime: tokio::runtime::Runtime,
}

impl Meaning {
    pub fn new(embedder: Arc<dyn Embedder>, vectors: PathBuf) -> std::io::Result<Self> {
        Ok(Self { embedder, vectors, runtime: tokio::runtime::Builder::new_current_thread().enable_all().build()? })
    }

    /// The app's model at `url`, which is on this computer or isn't used:
    /// what is searched for is sent nowhere else.
    pub fn at(url: &str, vectors: PathBuf) -> Option<Self> {
        if !embed::on_this_computer(url) {
            eprintln!("todayd-mcp: --meaning takes an address on this computer, as http://127.0.0.1:41873; searching by words only");
            return None;
        }
        let profile = meaning::profile(meaning::DEFAULT_MODEL).ok()?;
        Self::new(Arc::new(embed::Server::local(url, profile)), vectors).ok()
    }

    /// The days' parts and the notes' sections most like `words`.
    fn find(&self, root: &Path, words: &str, today: &str, when: Option<&When>, limit: usize) -> Result<(Vec<MeaningHit>, Vec<NoteHit>), String> {
        let query = self.runtime.block_on(self.embedder.embed_query(words)).map_err(|e| e.to_string())?;
        let vectors = Vectors::open(&self.vectors, root, self.embedder.profile()).map_err(|e| e.message)?;
        Ok((vectors.search(&query, today, when, limit).map_err(|e| e.message)?, vectors.search_notes(&query, limit)))
    }
}

/// The day `date`'s file as it is written: its sections, and its entries
/// and their replies under their marker lines.
pub fn day(journal: &Journal, date: &str) -> Result<String, String> {
    let note = journal.read_day(date).map_err(|e| e.message)?;
    if note.content.trim().is_empty() {
        return Ok(format!("{date} has nothing written."));
    }
    Ok(note.content.replace("\r\n", "\n"))
}

/// The entries and sections of the days, and the sections of the notes,
/// that have the words of `query`, at most `limit` of each; a time said in
/// it (`last week`) is the days to look in. The index is this server's
/// own, under `cache`: the app keeps its own open while it runs.
///
/// With `meaning`, those about the same thing in other words are found too
/// and the two lists mixed (`meaning::mix`), one found by meaning alone
/// marked related. Without it, or when the model doesn't answer, the search
/// is by words only and its last line says so: it never fails for that.
pub fn search(journal: &Journal, cache: &Path, meaning: Option<&Meaning>, query: &str, limit: usize) -> Result<String, String> {
    let root = journal.root();
    let settings = settings::read(root);
    let today = journal::today(settings.day_start);
    let parsed = Query::with_dates(query, journal::parse_date(&today).map_err(|e| e.message)?, settings.week_start);
    if parsed.is_empty() {
        return Err("`query` has no words to search for.".into());
    }
    // What is embedded: the words, without a time said among them.
    let words = parsed.when.as_ref().map_or_else(|| query.to_owned(), |when| Query::without(query, when));
    let (meant, by_words) = match meaning {
        _ if words.trim().is_empty() => (None, ""),
        None => (None, "(By words only.)"),
        Some(meaning) => match meaning.find(root, words.trim(), &today, parsed.when.as_ref(), limit) {
            Ok(meant) => (Some(meant), ""),
            Err(e) => {
                eprintln!("todayd-mcp: search by meaning failed, words only: {e}");
                (None, "(By words only: search by meaning didn't answer.)")
            }
        },
    };
    let (days, notes) = {
        // Open for this search only, so a server left running in another
        // session doesn't keep the next one out.
        let index = open(&index_dir(cache, root), root)?.with_link_index(journal);
        index.catch_up().map_err(|e| e.message)?;
        let hits = index.search(&parsed, &today, limit).map_err(|e| e.message)?;
        let notes = index.notes(&parsed, limit).map_err(|e| e.message)?;
        match &meant {
            Some((meant_days, meant_notes)) => {
                let days = meaning::show_mixed(root, &meaning::mix(&hits, meant_days, limit, MAX_RELATED), &parsed, &today);
                // A time said is the days': the notes stay by words then.
                let notes = if parsed.when.is_none() { more::with_meaning(root, notes, meant_notes, &parsed, limit, MAX_RELATED) } else { notes };
                (days, notes)
            }
            None => (search::show(root, &hits, &parsed, &today), notes),
        }
    };
    // The facts I had the agent memorize (`remember`), found by any of the words, as the pod's agent's search finds them:
    // past the size a run is given Facts whole at (`memory::FACTS_GIVEN`), this is how one is looked up.
    let facts = search::more::facts(root, &parsed, true, FACTS_MOST.min(limit));
    let said = |text: &str| if by_words.is_empty() { text.to_owned() } else { format!("{text}\n{by_words}") };
    // The rows of my weeks' plans, where no day's own page has them (`more::plans`).
    let planned = search::more::plans(root, &parsed, &today, PLAN_MOST.min(limit));
    if days.is_empty() && notes.is_empty() && facts.is_empty() && planned.is_empty() {
        return Ok(said("Nothing found."));
    }
    let mut out = String::new();
    if !days.is_empty() {
        out.push_str("In the days (read one with `read_day`):\n");
        for found in &days {
            let how = if found.related { RELATED } else if found.partial { " (some of the words)" } else { "" };
            out.push_str(&format!("- {}, {}{how}: {}\n", found.date, part(found), line(&found.snippet)));
        }
    }
    if !notes.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("In the notes (read one with `read_note`):\n");
        for found in &notes {
            let under = if found.heading.is_empty() { String::new() } else { format!(", under {}", found.heading) };
            out.push_str(&format!("- {}{}{}{}: {}\n", found.title, under, if found.archived { " (archived)" } else { "" }, if found.related { RELATED } else { "" }, line(&found.snippet)));
        }
    }
    if !planned.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("In my weeks' plans (read a week's with `read_week_plan`):\n");
        for found in &planned {
            out.push_str(&format!("- {}{}: {}\n", found.label, if found.done { " (done)" } else { "" }, found.line.trim()));
        }
    }
    if !facts.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("In the facts I had memorized ({}; each line as `remember` takes it to change or forget it):\n", memory::link(memory::FACTS)));
        for fact in &facts {
            // Without its source link, as a run's prompt gives Facts.
            out.push_str(&format!("{}\n", memory::without_sources(&fact.bullet).trim_end()));
        }
    }
    Ok(said(out.trim_end()) + "\n")
}

/// Which part of its day a result is.
fn part(found: &Found) -> String {
    match found.kind {
        Kind::Entry => format!("entry {}", found.title),
        Kind::Section => format!("section {}", found.title),
        _ => "the top of the day".into(),
    }
}

/// A snippet on one line.
fn line(snippet: &[Piece]) -> String {
    let text: String = snippet.iter().map(|piece| piece.text.as_str()).collect();
    text.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / ")
}

fn open(dir: &Path, root: &Path) -> Result<SearchIndex, String> {
    for _ in 1..OPEN_TRIES {
        match SearchIndex::open(dir, root) {
            Err(e) if e.kind == "busy" => thread::sleep(Duration::from_millis(100)),
            other => return other.map_err(|e| e.message),
        }
    }
    SearchIndex::open(dir, root).map_err(|e| e.message)
}

/// The folder of the index of the journal at `root`: one per journal,
/// named by its path.
fn index_dir(cache: &Path, root: &Path) -> PathBuf {
    let key: String = root.to_string_lossy().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    cache.join("search").join(key)
}

/// A fake model for the tests, as the pod's have it: texts sharing words
/// get alike vectors, and it fails while `down`.
#[cfg(test)]
pub(crate) mod fake {
    use std::sync::atomic::{AtomicBool, Ordering};

    use todayd_core::search::{
        embed::Embedder,
        meaning::{DEFAULT_MODEL, Profile, Vectors, profile},
    };

    use super::*;

    #[derive(Default)]
    pub struct Fake {
        pub down: AtomicBool,
    }

    /// Words the fake model takes as the same meaning, as a real one would.
    const SAME: &[(&str, &str)] = &[("veterinarian", "vet"), ("dog", "otis"), ("강아지", "otis"), ("병원", "vet")];

    fn words_vector(text: &str, dims: usize) -> Vec<f32> {
        let mut v = vec![0f32; dims];
        for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1) {
            let word = word.to_lowercase();
            let word = SAME.iter().find(|(w, _)| *w == word).map_or(word.as_str(), |(_, same)| same);
            let h = word.bytes().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64));
            v[(h % dims as u64) as usize] += 1.0;
        }
        v
    }

    #[async_trait::async_trait]
    impl Embedder for Fake {
        fn profile(&self) -> &'static Profile {
            profile(DEFAULT_MODEL).unwrap()
        }

        async fn embed(&self, texts: &[String]) -> std::io::Result<Vec<Vec<f32>>> {
            if self.down.load(Ordering::SeqCst) {
                return Err(std::io::Error::other("connection refused"));
            }
            // The prefixes are the same in every text: they would only dilute.
            let bare = |t: &str| t.strip_prefix(self.profile().document_prefix).or_else(|| t.strip_prefix(self.profile().query_prefix)).unwrap_or(t).to_owned();
            Ok(texts.iter().map(|t| words_vector(&bare(t), self.profile().dims)).collect())
        }
    }

    /// Embeds the journal at `root` into `vectors` with `fake`, as the app
    /// does for a local journal; how many days and notes it embedded.
    pub fn index(fake: &Fake, root: &Path, vectors: &Path) -> usize {
        let kept = Arc::new(Vectors::open(vectors, root, fake.profile()).unwrap());
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(embed::catch_up(fake, &kept)).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::atomic::Ordering};

    const LOG: &str = "# Sunday\n\n<!-- entry 09:10 -->\nStandup notes.\n\n<!-- entry 14:32 -->\nThe migration is running.\n<!-- reply 14:40 -->\nHalf way.\n";

    fn journal() -> (tempfile::TempDir, Journal, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("journal");
        fs::create_dir_all(root.join("notes")).unwrap();
        fs::write(root.join("2026-11-15.md"), LOG).unwrap();
        fs::write(root.join("2026-11-16.md"), "<!-- entry 08:00 -->\nPlanted the tomatoes.\n").unwrap();
        fs::write(root.join("notes/Garden.md"), "---\nstatus: active\n---\n> What grows where.\n\n## Beds\nTomatoes in the first bed.\n").unwrap();
        let journal = Journal::open(&root).unwrap();
        let cache = dir.path().join("cache");
        (dir, journal, cache)
    }

    #[test]
    fn a_day_is_read_whole_as_written() {
        let (_dir, journal, _cache) = journal();
        assert_eq!(day(&journal, "2026-11-15").unwrap(), LOG);
        assert_eq!(day(&journal, "2026-11-14").unwrap(), "2026-11-14 has nothing written.");
        assert!(day(&journal, "yesterday").is_err());
    }

    #[test]
    fn a_search_finds_entries_and_note_sections_by_their_words() {
        let (_dir, journal, cache) = journal();
        let found = search(&journal, &cache, None, "tomatoes", 10).unwrap();
        assert!(found.contains("- 2026-11-16, entry 08:00: Planted the tomatoes."), "{found}");
        assert!(found.contains("- Garden, under Beds: "), "{found}");
        assert!(!found.contains("migration"), "{found}");

        // A reply's words find its entry; only the days have them.
        let found = search(&journal, &cache, None, "half way", 10).unwrap();
        assert!(found.starts_with("In the days") && found.contains("- 2026-11-15, entry 14:32: "), "{found}");
        assert!(!found.contains("In the notes"), "{found}");

        assert_eq!(search(&journal, &cache, None, "submarine", 10).unwrap(), "Nothing found.\n(By words only.)");
        assert!(search(&journal, &cache, None, "  ", 10).is_err());
    }

    #[test]
    fn a_search_finds_the_facts_i_had_memorized() {
        let (_dir, journal, cache) = journal();
        fs::create_dir(journal.root().join("memory")).unwrap();
        fs::write(journal.root().join("memory/Facts.md"), "- The locker code is 4411 ([from](../2026-11-15.md#09:10))\n- The router's page is at 192.0.2.1\n").unwrap();
        let found = search(&journal, &cache, None, "locker code", 10).unwrap();
        assert_eq!(found, "In the facts I had memorized ([Facts](memory/Facts.md); each line as `remember` takes it to change or forget it):\n- The locker code is 4411\n(By words only.)\n");
        // After what the days have.
        fs::write(journal.root().join("2026-11-17.md"), "<!-- entry 10:00 -->\nReset the router.\n").unwrap();
        let found = search(&journal, &cache, None, "router", 10).unwrap();
        assert!(found.starts_with("In the days") && found.ends_with("\n\nIn the facts I had memorized ([Facts](memory/Facts.md); each line as `remember` takes it to change or forget it):\n- The router's page is at 192.0.2.1\n(By words only.)\n"), "{found}");
    }

    #[test]
    fn a_search_finds_what_was_written_since_the_last_one() {
        let (_dir, journal, cache) = journal();
        assert_eq!(search(&journal, &cache, None, "harvest", 10).unwrap(), "Nothing found.\n(By words only.)");
        fs::write(journal.root().join("2026-11-17.md"), "<!-- entry 10:00 -->\nFirst harvest.\n").unwrap();
        assert!(search(&journal, &cache, None, "harvest", 10).unwrap().contains("- 2026-11-17, entry 10:00: First harvest."));
        // The index is outside the journal.
        assert!(cache.join("search").is_dir());
        assert!(!journal.root().join("search").exists());
    }

    /// A made-up local journal, indexed as the app does it: an entry and a
    /// note's section are found by what they are about, in other words and
    /// in the other language, and say they were found that way.
    #[test]
    fn a_search_finds_by_meaning_what_has_none_of_the_words() {
        let (dir, journal, cache) = journal();
        let root = journal.root();
        fs::write(root.join("2026-11-18.md"), "<!-- entry 08:00 -->\notis stayed at the vet again\n<!-- reply 08:05 by a1 \"Iris\" -->\nI hope he feels better soon\n\n<!-- entry 09:00 -->\ncoffee and code in the morning\n").unwrap();
        fs::write(root.join("notes/Pets.md"), "---\nstatus: active\n---\n> Who lives here.\n\n## Health\nOtis sees the vet twice a year.\n").unwrap();
        let vectors = dir.path().join("vectors");
        let fake = Arc::new(fake::Fake::default());
        assert_eq!(fake::index(&fake, root, &vectors), 5);
        let meaning = Meaning::new(fake.clone(), vectors.clone()).unwrap();

        let found = search(&journal, &cache, Some(&meaning), "dog veterinarian", 10).unwrap();
        assert!(found.contains("- 2026-11-18, entry 08:00 (related: found by meaning, with none of the words): otis stayed at the vet again"), "{found}");
        assert!(found.contains("- Pets, under Health (related: found by meaning, with none of the words): "), "{found}");
        assert!(!found.contains("coffee") && !found.contains("By words only"), "{found}");
        // In the other language.
        let found = search(&journal, &cache, Some(&meaning), "강아지 병원", 10).unwrap();
        assert!(found.contains("- 2026-11-18, entry 08:00 (related: "), "{found}");
        // Found by its words too: mixed in, and not marked.
        let found = search(&journal, &cache, Some(&meaning), "otis vet", 10).unwrap();
        assert!(found.contains("- 2026-11-18, entry 08:00: "), "{found}");
        assert!(!found.contains("By words only"), "{found}");
        // What nothing is like is still nothing.
        assert_eq!(search(&journal, &cache, Some(&meaning), "submarine", 10).unwrap(), "Nothing found.");
        // The vectors are the app's to write: a search leaves the folder as it was, outside the journal.
        assert!(!root.join("vectors").exists());

        // A day written since is found once the app has embedded it.
        fs::write(root.join("2026-11-19.md"), "<!-- entry 07:30 -->\nthe vet called about otis\n").unwrap();
        assert!(!search(&journal, &cache, Some(&meaning), "dog veterinarian", 10).unwrap().contains("2026-11-19"));
        assert_eq!(fake::index(&fake, root, &vectors), 1);
        assert!(search(&journal, &cache, Some(&meaning), "dog veterinarian", 10).unwrap().contains("- 2026-11-19, entry 07:30 (related: "));
    }

    /// Without the app's model, or with one that doesn't answer, the search
    /// is by words, says so, and doesn't fail.
    #[test]
    fn a_search_is_by_words_and_says_so_when_the_model_is_not_there() {
        let (dir, journal, cache) = journal();
        let root = journal.root();
        fs::write(root.join("2026-11-18.md"), "<!-- entry 08:00 -->\notis stayed at the vet again\n").unwrap();
        let vectors = dir.path().join("vectors");
        let fake = Arc::new(fake::Fake::default());
        fake::index(&fake, root, &vectors);

        // Not given: `todayd-mcp` by itself, or the app with the switch off.
        let found = search(&journal, &cache, None, "vet", 10).unwrap();
        assert!(found.contains("- 2026-11-18, entry 08:00: ") && found.ends_with("\n(By words only.)\n"), "{found}");
        assert_eq!(search(&journal, &cache, None, "dog veterinarian", 10).unwrap(), "Nothing found.\n(By words only.)");

        // Given, and the model fails.
        fake.down.store(true, Ordering::SeqCst);
        let meaning = Meaning::new(fake.clone(), vectors.clone()).unwrap();
        let found = search(&journal, &cache, Some(&meaning), "vet", 10).unwrap();
        assert!(found.contains("- 2026-11-18, entry 08:00: ") && found.ends_with("\n(By words only: search by meaning didn't answer.)\n"), "{found}");

        // Given an address where nothing listens: the app stopped its model.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let meaning = Meaning::at(&format!("http://{closed}"), vectors.clone()).unwrap();
        let began = std::time::Instant::now();
        assert_eq!(search(&journal, &cache, Some(&meaning), "dog veterinarian", 10).unwrap(), "Nothing found.\n(By words only: search by meaning didn't answer.)");
        assert!(began.elapsed() < Duration::from_secs(5), "a model that isn't there isn't waited for");

        // Only a time said: nothing to embed, and nothing to say about it.
        assert!(!search(&journal, &cache, Some(&meaning), "2026-11-18", 10).unwrap().contains("By words only"));

        // An address that isn't this computer's is never asked.
        assert!(Meaning::at("http://models.example:8080", vectors.clone()).is_none());
        assert!(Meaning::at("https://127.0.0.1:8080", vectors).is_none());
    }
}

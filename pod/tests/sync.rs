//! Two computers and a real pod, over HTTP on localhost: the core's sync
//! client against the pod's routes (docs/epics/done/pod-sync.md, SYNC-3 to
//! SYNC-7).

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use tempfile::TempDir;
use todayd_core::{
    merge, settings,
    sync::{
        self,
        client::Client,
        state::{self, State},
    },
};
use todayd_pod::{devices, journals, server};

struct PodFixture {
    _journals: TempDir,
    /// The pod's one journal: its folder and id.
    journal: PathBuf,
    id: String,
    data: TempDir,
    address: String,
}

async fn start_pod() -> PodFixture {
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let entry = journals::add(journals.path(), data.path(), None, "Journal").unwrap();
    let journal = journals.path().join(&entry.folder);
    let pod = Arc::new(server::Pod::new(journals.path().to_owned(), data.path().to_owned()).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    pod.run_in_background(server::Background { watch: true, thin: false, storage: None, agent: false, subtitles: false, memories: false, summaries: false, routing: false, proposing: false });
    tokio::spawn(axum::serve(listener, server::router(pod)).into_future());
    PodFixture { _journals: journals, journal, id: entry.id, data, address }
}

impl PodFixture {
    /// The journal's `.todayd.json` with these settings too: what a device
    /// writes keeps the journal's id.
    fn settings(&self, rest: &str) -> String {
        let rest = if rest.is_empty() { String::new() } else { format!(", {rest}") };
        format!("{{\"id\": \"{}\", \"name\": \"Journal\"{rest}}}", self.id)
    }
}

/// A computer: its journal, its sync state, and folders for backups and
/// the bases it keeps.
struct Computer {
    journal: TempDir,
    backups: TempDir,
    bases: TempDir,
    client: Client,
    state: State,
}

impl Computer {
    fn new(pod: &PodFixture, name: &str) -> Self {
        let token = devices::add(pod.data.path(), name).unwrap();
        let client = Client::new(&pod.address, &token).unwrap().for_journal(&pod.id);
        let dir = || TempDir::new().unwrap();
        Self { journal: dir(), backups: dir(), bases: dir(), client, state: State::default() }
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.journal.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.journal.path().join(path)).unwrap()
    }

    fn has(&self, path: &str) -> bool {
        self.journal.path().join(path).exists()
    }

    fn delete(&self, path: &str) {
        fs::remove_file(self.journal.path().join(path)).unwrap();
    }

    async fn sync(&mut self) -> sync::state::Summary {
        let summary = sync::run(self.journal.path(), &self.client, &mut self.state, self.backups.path(), self.bases.path()).await;
        assert_eq!(summary.error, None);
        assert_eq!(self.state.reached.as_ref(), Some(&summary.time), "a sync that reached the pod is noted");
        summary
    }

    /// The contents of the bases it keeps.
    fn bases(&self) -> Vec<String> {
        let mut bases: Vec<String> =
            fs::read_dir(self.bases.path()).unwrap().map(|e| fs::read_to_string(e.unwrap().path()).unwrap()).collect();
        bases.sort();
        bases
    }
}

/// Empties the pod's history, as a thinning long after these versions
/// would (the current versions' content is in the journal folder).
fn forget_history(pod: &PodFixture) {
    let history = journals::data_dir(pod.data.path(), &pod.id).join("history");
    fs::remove_dir_all(&history).unwrap();
}

#[tokio::test]
async fn a_second_computer_gets_everything_and_changes_go_both_ways() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    assert_eq!(desk.client.device().await.unwrap(), "desk");
    // The desk starts as a copy of the pod's journal: its settings.
    assert_eq!(desk.sync().await.received, [".todayd.json"]);

    desk.write("2026-10-23.md", "yesterday\n");
    desk.write("2026-10-24.md", "today\n");
    desk.write(".todayd.json", &pod.settings("\"template\": \"demo\""));
    desk.write(".todayd/templates/demo.md", "## Plan\n");
    desk.write("attachments/2026-10-24/my photo.png", "png bytes");
    desk.write("notes.md", "not synced");
    desk.write(".2026-10-24.md.todayd-tmp", "a temp file");

    let first = desk.sync().await;
    assert_eq!(first.sent.len(), 5, "{first:?}");
    let first_laptop = laptop.sync().await;
    assert_eq!(first_laptop.received.len(), 5);
    assert_eq!(laptop.read(".todayd.json"), pod.settings("\"template\": \"demo\""));
    assert_eq!(laptop.read("attachments/2026-10-24/my photo.png"), "png bytes");
    assert_eq!(laptop.read(".todayd/templates/demo.md"), "## Plan\n");
    assert!(!laptop.journal.path().join("notes.md").exists());
    assert!(!laptop.journal.path().join(".2026-10-24.md.todayd-tmp").exists());

    // Nothing changed: nothing moves.
    let quiet = desk.sync().await;
    assert!(quiet.sent.is_empty() && quiet.received.is_empty(), "{quiet:?}");

    // A change on the laptop reaches the desk.
    laptop.write("2026-10-24.md", "today\nfrom the laptop\n");
    assert_eq!(laptop.sync().await.sent, ["2026-10-24.md"]);
    assert_eq!(desk.sync().await.received, ["2026-10-24.md"]);
    assert_eq!(desk.read("2026-10-24.md"), "today\nfrom the laptop\n");
}

#[tokio::test]
async fn a_day_changed_on_both_is_merged() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n");
    desk.sync().await;
    laptop.sync().await;

    desk.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n<!-- entry 10:00 -->\ndesk\n");
    laptop.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n<!-- entry 09:30 -->\nlaptop\n");
    desk.sync().await;
    let summary = laptop.sync().await;
    assert_eq!(summary.merged, ["2026-10-24.md"]);
    assert!(summary.overwritten.is_empty() && summary.backup.is_none());
    let merged = "<!-- entry 09:00 -->\nstart\n<!-- entry 09:30 -->\nlaptop\n<!-- entry 10:00 -->\ndesk\n";
    assert_eq!(laptop.read("2026-10-24.md"), merged);
    // In step: nothing more to send, and the desk gets the merge.
    assert!(laptop.sync().await.sent.is_empty());
    desk.sync().await;
    assert_eq!(desk.read("2026-10-24.md"), merged);
    assert!(!desk.has(merge::CONFLICTS));
}

#[tokio::test]
async fn replies_to_one_entry_from_two_computers_are_both_kept() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n\n<!-- entry 10:00 -->\nnext\n");
    desk.sync().await;
    laptop.sync().await;

    desk.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n<!-- reply 09:40 -->\ndesk\n\n<!-- entry 10:00 -->\nnext\n");
    laptop.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n<!-- reply 09:20 -->\nlaptop\n\n<!-- entry 10:00 -->\nnext\n");
    desk.sync().await;
    assert_eq!(laptop.sync().await.merged, ["2026-10-24.md"]);
    let merged = "<!-- entry 09:00 -->\nstart\n<!-- reply 09:20 -->\nlaptop\n<!-- reply 09:40 -->\ndesk\n\n<!-- entry 10:00 -->\nnext\n";
    assert_eq!(laptop.read("2026-10-24.md"), merged);
    desk.sync().await;
    assert_eq!(desk.read("2026-10-24.md"), merged);
    assert!(!desk.has(merge::CONFLICTS));
}

#[tokio::test]
async fn lines_both_changed_wait_as_a_conflict() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n");
    desk.sync().await;
    laptop.sync().await;

    desk.write("2026-10-24.md", "<!-- entry 09:00 edited 10:00 -->\nstart, desk\n");
    laptop.write("2026-10-24.md", "<!-- entry 09:00 edited 10:01 -->\nstart, laptop\n");
    desk.sync().await;
    assert_eq!(laptop.sync().await.merged, ["2026-10-24.md"]);
    // The desk's line, there first, stays; the laptop's waits.
    assert_eq!(laptop.read("2026-10-24.md"), "<!-- entry 09:00 edited 10:01 -->\nstart, desk\n");
    let summary = desk.sync().await;
    assert_eq!(desk.read("2026-10-24.md"), "<!-- entry 09:00 edited 10:01 -->\nstart, desk\n");
    let [path] = summary.received.iter().filter(|p| p.starts_with(merge::CONFLICTS)).collect::<Vec<_>>()[..] else {
        panic!("one conflicts file: {summary:?}");
    };
    let conflicts: merge::Conflicts = serde_json::from_str(&desk.read(path)).unwrap();
    assert_eq!((conflicts.file.as_str(), conflicts.device.as_str()), ("2026-10-24.md", "laptop"));
    assert_eq!(
        conflicts.conflicts,
        [merge::Conflict {
            block: "<!-- entry 09:00 edited 10:01 -->".into(),
            base: "start\n".into(),
            kept: "start, desk\n".into(),
            other: "start, laptop\n".into()
        }]
    );
}

#[tokio::test]
async fn a_file_that_cant_merge_takes_the_pods_copy_and_keeps_a_backup() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.sync().await;
    laptop.sync().await;

    desk.write(".todayd.json", &pod.settings("\"template\": \"desk\""));
    laptop.write(".todayd.json", &pod.settings("\"template\": \"laptop\""));
    desk.sync().await;
    let summary = laptop.sync().await;
    assert_eq!(summary.overwritten, [".todayd.json"]);
    assert_eq!(laptop.read(".todayd.json"), pod.settings("\"template\": \"desk\""));
    let backup = Path::new(summary.backup.as_deref().unwrap()).join(".todayd.json");
    assert!(backup.starts_with(laptop.backups.path()));
    assert_eq!(fs::read_to_string(backup).unwrap(), pod.settings("\"template\": \"laptop\""));
}

#[tokio::test]
async fn the_first_sync_of_two_full_journals() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write("2026-10-22.md", "desk only\n");
    desk.write("2026-10-24.md", "<!-- section todo -->\n## Todo\n<!-- entry 08:00 -->\ndesk today\n");
    laptop.write("2026-10-23.md", "laptop only\n");
    laptop.write("2026-10-24.md", "<!-- section todo -->\n## Todo\n<!-- entry 08:10 -->\nlaptop today\n");
    desk.sync().await;
    let summary = laptop.sync().await;
    assert_eq!(summary.sent, ["2026-10-23.md"]);
    assert_eq!(summary.received, [".todayd.json", "2026-10-22.md"]);
    // Today, made on both: its sections once, both entries.
    assert_eq!(summary.merged, ["2026-10-24.md"]);
    let today = "<!-- section todo -->\n## Todo\n<!-- entry 08:00 -->\ndesk today\n<!-- entry 08:10 -->\nlaptop today\n";
    assert_eq!(laptop.read("2026-10-24.md"), today);
    desk.sync().await;
    assert_eq!(desk.read("2026-10-23.md"), "laptop only\n");
    assert_eq!(desk.read("2026-10-24.md"), today);
}

#[tokio::test]
async fn a_wrong_token_or_address_is_reported() {
    let pod = start_pod().await;
    let client = Client::new(&pod.address, "tdp_wrong").unwrap();
    assert_eq!(client.device().await.unwrap_err().kind, "unauthorized");
    let nowhere = Client::new("http://127.0.0.1:9", "tdp_x").unwrap();
    assert_eq!(nowhere.device().await.unwrap_err().kind, "offline");
}

#[tokio::test]
async fn a_sync_after_the_computers_access_was_removed_says_so() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    desk.write("2026-10-24.md", "today\n");
    desk.sync().await;
    assert!(devices::remove(pod.data.path(), "desk").unwrap());
    desk.write("2026-10-24.md", "today, changed\n");
    let summary = sync::run(desk.journal.path(), &desk.client, &mut desk.state, desk.backups.path(), desk.bases.path()).await;
    assert!(summary.refused);
    assert!(summary.error.is_some());
    assert_eq!(desk.read("2026-10-24.md"), "today, changed\n");
}

#[tokio::test]
async fn a_deletion_reaches_the_other_computer_and_the_pod_keeps_it() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write("2026-10-23.md", "yesterday\n");
    desk.write("2026-10-24.md", "today\n");
    desk.write("attachments/2026-10-23/a.png", "png");
    desk.sync().await;
    laptop.sync().await;

    desk.delete("2026-10-23.md");
    desk.delete("attachments/2026-10-23/a.png");
    let summary = desk.sync().await;
    assert_eq!(summary.removed_on_pod, ["2026-10-23.md", "attachments/2026-10-23/a.png"]);
    assert!(!pod.journal.as_path().join("2026-10-23.md").exists());
    let summary = laptop.sync().await;
    assert_eq!(summary.removed, ["2026-10-23.md", "attachments/2026-10-23/a.png"]);
    assert!(!laptop.has("2026-10-23.md"));
    // The emptied attachments folder goes too.
    assert!(!laptop.has("attachments/2026-10-23"));
    assert!(laptop.has("2026-10-24.md"));
    // Nothing moves after that, on either side.
    for computer in [&mut desk, &mut laptop] {
        let quiet = computer.sync().await;
        assert!(quiet.sent.is_empty() && quiet.received.is_empty() && quiet.removed.is_empty() && quiet.removed_on_pod.is_empty(), "{quiet:?}");
    }
    let history = journals::data_dir(pod.data.path(), &pod.id).join("history").join(sync::sha256_hex(b"yesterday\n"));
    assert_eq!(fs::read_to_string(history).unwrap(), "yesterday\n");
}

#[tokio::test]
async fn a_change_on_one_computer_outlives_a_deletion_on_the_other() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write("2026-10-23.md", "yesterday\n");
    desk.write("2026-10-24.md", "today\n");
    desk.sync().await;
    laptop.sync().await;

    desk.delete("2026-10-23.md");
    laptop.write("2026-10-23.md", "yesterday\nand more\n");
    desk.sync().await;
    // The laptop's change goes back to the pod, and from there to the desk.
    assert_eq!(laptop.sync().await.sent, ["2026-10-23.md"]);
    assert_eq!(desk.sync().await.received, ["2026-10-23.md"]);
    assert_eq!(desk.read("2026-10-23.md"), "yesterday\nand more\n");
}

#[tokio::test]
async fn an_emptied_journal_folder_deletes_nothing_on_the_pod() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    desk.write("2026-10-24.md", "today\n");
    desk.sync().await;
    desk.delete("2026-10-24.md");
    desk.delete(".todayd.json");
    let summary = desk.sync().await;
    assert!(summary.removed_on_pod.is_empty());
    assert_eq!(summary.held.len(), 2, "{summary:?}");
    assert!(pod.journal.as_path().join("2026-10-24.md").exists());
}

#[tokio::test]
async fn the_pod_tells_a_computer_when_it_has_something_new() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let laptop = Computer::new(&pod, "laptop");
    let mut events = laptop.client.events().await.unwrap();
    // The journal's settings are rev 1.
    assert_eq!(next(&mut events).await, Some(1));
    desk.write("2026-10-24.md", "today\n");
    desk.write("2026-10-23.md", "yesterday\n");
    desk.sync().await;
    // The desk knows its own uploads, so their news brings it no sync.
    assert_eq!(desk.state.rev, 3);
    // Changes close together may come as one update, with the latest rev.
    while next(&mut events).await < Some(3) {}
    // A file changed on the pod's volume by hand is news too.
    fs::write(pod.journal.as_path().join("2026-10-24.md"), "edited on the pod\n").unwrap();
    assert_eq!(next(&mut events).await, Some(4));

    let wrong = Client::new(&pod.address, "tdp_wrong").unwrap();
    assert_eq!(wrong.events().await.err().unwrap().kind, "unauthorized");
}

#[tokio::test]
async fn a_computers_live_loop_keeps_it_in_step() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let laptop = Computer::new(&pod, "laptop");
    // The laptop's loop, its syncs counted.
    let state = Arc::new(tokio::sync::Mutex::new(State::default()));
    let (root, backups, bases) = (laptop.journal.path().to_owned(), laptop.backups.path().to_owned(), laptop.bases.path().to_owned());
    let client = Arc::new(laptop.client);
    let online = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // What the loop said of its link, in order, and the word that the network changed.
    let said = Arc::new(std::sync::Mutex::new(Vec::new()));
    let network = Arc::new(tokio::sync::Notify::new());
    let looped = {
        let (state, client, root, online, links, fresh) = (state.clone(), client.clone(), root.clone(), online.clone(), said.clone(), network.clone());
        async move {
            let sync = || {
                let (state, client, root, backups, bases) = (state.clone(), client.clone(), root.clone(), backups.clone(), bases.clone());
                Box::pin(async move {
                    let mut state = state.lock().await;
                    let summary = sync::run(&root, &client, &mut state, &backups, &bases).await;
                    summary.error.is_none().then_some(state.rev)
                }) as sync::live::SyncFuture
            };
            let on_link = move |link: sync::live::Link| {
                online.store(link == sync::live::Link::Up, std::sync::atomic::Ordering::Relaxed);
                links.lock().unwrap().push(link);
            };
            sync::live::run(&root, &client, 0, sync, |_| {}, |_, _| {}, on_link, &tokio::sync::Notify::new(), &fresh).await
        }
    };
    let running = tokio::spawn(looped);
    let eventually = |what: &'static str, check: Box<dyn Fn() -> bool>| async move {
        for _ in 0..100 {
            if check() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what} within 5 s");
    };

    // The loop says when it has the pod's live updates.
    let up = online.clone();
    eventually("the live updates connected", Box::new(move || up.load(std::sync::atomic::Ordering::Relaxed))).await;

    // A change on the desk comes to the laptop by itself.
    desk.write("2026-10-24.md", "from the desk\n");
    desk.sync().await;
    let day = root.join("2026-10-24.md");
    eventually("the desk's day on the laptop", Box::new(move || fs::read_to_string(&day).is_ok_and(|t| t == "from the desk\n"))).await;

    // A file written on the laptop by another editor goes to the pod.
    fs::write(root.join("2026-10-23.md"), "written in vim\n").unwrap();
    let on_pod = pod.journal.as_path().join("2026-10-23.md");
    eventually("the laptop's edit on the pod", Box::new(move || on_pod.exists())).await;

    // The network changed (a tunnel's end, Wi-Fi to mobile): the connection
    // is dropped and made again at once, once for a burst of words, and
    // the loop goes on keeping the two in step.
    use sync::live::Link::{Down, Up};
    assert_eq!(*said.lock().unwrap(), [Up]);
    let begun = std::time::Instant::now();
    network.notify_one();
    network.notify_one();
    let links = said.clone();
    eventually("the live updates connected again", Box::new(move || *links.lock().unwrap() == [Up, Down, Up])).await;
    // With no wait between: well under the first retry's 2 s.
    assert!(begun.elapsed() < Duration::from_millis(1500), "{:?}", begun.elapsed());
    desk.write("2026-10-25.md", "after the tunnel
");
    desk.sync().await;
    let day = root.join("2026-10-25.md");
    eventually("the desk's day on the laptop after the change", Box::new(move || fs::read_to_string(&day).is_ok_and(|t| t == "after the tunnel\n"))).await;
    assert_eq!(*said.lock().unwrap(), [Up, Down, Up]);
    running.abort();
}

/// The next rev the pod sends, passing over run events and answers.
async fn next(events: &mut sync::client::Events) -> Option<u64> {
    loop {
        if let sync::api::Pushed::Changed(changed) = tokio::time::timeout(Duration::from_secs(5), events.next()).await.expect("an update within 5 s")? { return Some(changed.rev) }
    }
}

// SYNC-6: today made on the pod, its tools run there, and the tools'
// secrets synced.

/// A journal on the pod with a template, synced to `computers`.
async fn with_template(pod: &PodFixture, computers: &mut [&mut Computer]) {
    let root = pod.journal.as_path();
    fs::create_dir_all(root.join(".todayd/templates")).unwrap();
    fs::write(root.join(".todayd.json"), pod.settings(r#""template": "day""#)).unwrap();
    fs::write(
        root.join(".todayd/templates/day.md"),
        "<!-- section todo plugin=weekly-todo color=amber -->\n## Todo\n- [ ] plan\n<!-- section notes color=indigo -->\n## Notes\n",
    )
    .unwrap();
    for computer in computers {
        computer.sync().await;
    }
}

fn today() -> String {
    todayd_core::journal::today(0)
}

#[tokio::test]
async fn today_is_made_once_on_the_pod_when_two_computers_ask_at_once() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    with_template(&pod, &mut [&mut desk, &mut laptop]).await;
    let mut events = desk.client.events().await.unwrap();
    let date = today();
    let (a, b) = tokio::join!(desk.client.start_day(&date), laptop.client.start_day(&date));
    a.unwrap();
    b.unwrap();
    desk.sync().await;
    laptop.sync().await;
    let day = format!("{date}.md");
    let text = desk.read(&day);
    assert_eq!(text.matches("<!-- section todo").count(), 1, "{text}");
    assert!(text.contains("- [ ] plan"), "the tool ran on the pod: {text}");
    assert_eq!(laptop.read(&day), text);
    // Asking again changes nothing.
    desk.client.start_day(&date).await.unwrap();
    assert_eq!(fs::read_to_string(pod.journal.as_path().join(&day)).unwrap(), text);

    // The run's events reach the computers' live updates.
    let done = loop {
        if let sync::api::Pushed::Run { run } = tokio::time::timeout(Duration::from_secs(5), events.next()).await.expect("an event within 5 s").unwrap() { break run }
    };
    assert_eq!((done.date.as_str(), done.section_id.as_str()), (date.as_str(), "todo"));

    // The runner's refusals keep their kind: nothing to refresh from on the
    // week's first day, and tools run on today only.
    let refused = desk.client.refresh(&date, "todo").await.unwrap_err();
    assert_eq!((refused.kind, refused.message.as_str()), ("invalid", "Nothing to refresh from"));
    assert_eq!(desk.client.start_day("2020-01-01").await.unwrap_err().kind, "invalid");
    assert_eq!(desk.client.refresh(&date, "gone").await.unwrap_err().kind, "not_found");
    desk.client.run_pending(&date).await.unwrap();
}

#[tokio::test]
async fn the_tools_secrets_sync_with_the_pods_copy_first() {
    use todayd_core::{secrets, sync::secrets as synced};
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    let (desk_config, laptop_config) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    const KEY: &str = "calendar.ics_urls";
    secrets::set(desk_config.path(), KEY, "https://desk").unwrap();
    secrets::set(desk_config.path(), "pod.token.x", "never sent").unwrap();
    secrets::set(laptop_config.path(), KEY, "https://laptop").unwrap();

    // The desk connects first: the pod had none, so its value goes up.
    synced::run(&desk.client, &mut desk.state, desk_config.path()).await.unwrap();
    let on_pod = journals::data_dir(pod.data.path(), &pod.id);
    assert_eq!(secrets::get(&on_pod, KEY).as_deref(), Some("https://desk"));
    assert_eq!(secrets::get(&on_pod, "pod.token.x"), None);
    assert!(desk.state.secrets_replaced.is_empty());

    // The laptop connects with its own: the pod's is kept, and the laptop
    // says its value was replaced.
    synced::run(&laptop.client, &mut laptop.state, laptop_config.path()).await.unwrap();
    assert_eq!(secrets::get(laptop_config.path(), KEY).as_deref(), Some("https://desk"));
    assert_eq!(laptop.state.secrets_replaced.len(), 1);
    assert_eq!(laptop.state.secrets_replaced[0].by, "desk");

    // Saved on the laptop: it goes up, and the desk takes it, nothing to say.
    // A save is stamped to the millisecond and the pod keeps only a later
    // one: a moment between saves, as a person's are (with the dependencies
    // optimized the test made two in one millisecond, 2026-12-06).
    tokio::time::sleep(std::time::Duration::from_millis(3)).await;
    secrets::set(laptop_config.path(), KEY, "https://new").unwrap();
    synced::mark_saved(&mut laptop.state, KEY);
    assert!(laptop.state.secrets_replaced.is_empty());
    synced::run(&laptop.client, &mut laptop.state, laptop_config.path()).await.unwrap();
    synced::run(&desk.client, &mut desk.state, desk_config.path()).await.unwrap();
    assert_eq!(secrets::get(desk_config.path(), KEY).as_deref(), Some("https://new"));
    assert!(desk.state.secrets_replaced.is_empty());

    // Removed on the desk: removed everywhere.
    tokio::time::sleep(std::time::Duration::from_millis(3)).await;
    secrets::remove(desk_config.path(), KEY).unwrap();
    synced::mark_saved(&mut desk.state, KEY);
    synced::run(&desk.client, &mut desk.state, desk_config.path()).await.unwrap();
    synced::run(&laptop.client, &mut laptop.state, laptop_config.path()).await.unwrap();
    assert_eq!(secrets::get(laptop_config.path(), KEY), None);
    assert_eq!(secrets::get(&on_pod, KEY), None);
}

#[tokio::test]
async fn a_computer_keeps_one_base_per_text_file() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    desk.write("2026-10-23.md", "yesterday\n");
    desk.write("2026-10-24.md", "today\n");
    desk.write("attachments/2026-10-24/a.png", "png bytes");
    desk.sync().await;
    assert_eq!(desk.bases(), ["today\n", "yesterday\n"]);
    desk.write("2026-10-24.md", "today\nmore\n");
    desk.sync().await;
    assert_eq!(desk.bases(), ["today\nmore\n", "yesterday\n"]);
    desk.delete("2026-10-23.md");
    desk.sync().await;
    assert_eq!(desk.bases(), ["today\nmore\n"]);
}

#[tokio::test]
async fn a_day_changed_on_both_merges_after_the_pod_thinned_its_base() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n");
    desk.sync().await;
    laptop.sync().await;

    desk.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n<!-- entry 10:00 -->\ndesk\n");
    desk.sync().await;
    // The laptop, offline meanwhile, wrote its own entry; the pod's history
    // no longer has the version both started from.
    laptop.write("2026-10-24.md", "<!-- entry 09:00 -->\nstart\n<!-- entry 09:30 -->\nlaptop\n");
    forget_history(&pod);
    let summary = laptop.sync().await;
    assert_eq!(summary.merged, ["2026-10-24.md"], "{summary:?}");
    assert!(summary.overwritten.is_empty() && summary.backup.is_none());
    let merged = laptop.read("2026-10-24.md");
    assert!(merged.contains("laptop") && merged.contains("desk"), "{merged}");
    assert_eq!(laptop.bases(), std::slice::from_ref(&merged));
    desk.sync().await;
    assert_eq!(desk.read("2026-10-24.md"), merged);
}

#[tokio::test]
async fn without_a_base_anywhere_the_pods_copy_wins_and_this_one_is_backed_up() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write(".todayd/templates/demo.md", "## Plan\n");
    desk.sync().await;
    laptop.sync().await;
    desk.write(".todayd/templates/demo.md", "## Plan\n## Desk\n");
    desk.sync().await;
    laptop.write(".todayd/templates/demo.md", "## Plan\n## Laptop\n");
    forget_history(&pod);
    fs::remove_dir_all(laptop.bases.path()).unwrap();
    let summary = laptop.sync().await;
    assert_eq!(summary.overwritten, [".todayd/templates/demo.md"]);
    assert_eq!(laptop.read(".todayd/templates/demo.md"), "## Plan\n## Desk\n");
}

#[tokio::test]
async fn a_day_deleted_long_ago_doesnt_come_back() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write("2026-10-01.md", "old day\n");
    desk.write("2026-10-24.md", "today\n");
    desk.sync().await;
    laptop.sync().await;
    desk.delete("2026-10-01.md");
    desk.sync().await;
    forget_history(&pod);
    // The laptop comes back months later, the day unchanged there.
    let summary = laptop.sync().await;
    assert_eq!(summary.removed, ["2026-10-01.md"]);
    assert!(!laptop.has("2026-10-01.md"));
}

// The journals epic: pairing, and several journals on one pod.

#[tokio::test]
async fn a_new_device_pairs_and_picks_one_of_the_pods_journals() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    desk.write("2026-10-25.md", "in the first journal\n");
    desk.sync().await;

    // A paired device makes a code; the new one trades it for a token.
    let code = desk.client.pairing_code().await.unwrap().code;
    assert_eq!(Client::pair(&pod.address, "AAAA-AAAA", "laptop").await.unwrap_err().kind, "bad_code");
    let paired = Client::pair(&pod.address, &code, "laptop").await.unwrap();
    assert_eq!(paired.device, "laptop");
    let client = Client::new(&pod.address, &paired.token).unwrap();
    assert_eq!(client.device().await.unwrap(), "laptop");

    // It sees the pod's journals, makes one, and each keeps its own files.
    let journals = client.journals().await.unwrap();
    assert_eq!((journals.len(), journals[0].id.as_str(), journals[0].name.as_str()), (1, pod.id.as_str(), "Journal"));
    let work = client.create_journal(None, "Work").await.unwrap();
    assert_eq!(client.create_journal(Some(&work.id), "Again").await.unwrap_err().kind, "exists");
    let taken = client.create_journal(None, "WORK").await.unwrap_err();
    assert_eq!(taken.kind, "name_taken");
    assert!(taken.message.contains("called Work"), "{}", taken.message);
    let mut laptop = Computer { client: client.for_journal(&work.id), ..Computer::new(&pod, "spare") };
    laptop.write("2026-10-25.md", "at work\n");
    let summary = laptop.sync().await;
    assert_eq!((summary.received.as_slice(), summary.sent.as_slice()), ([".todayd.json".to_owned()].as_slice(), ["2026-10-25.md".to_owned()].as_slice()));
    assert_eq!(desk.sync().await.received, Vec::<String>::new());
    assert_eq!(desk.read("2026-10-25.md"), "in the first journal\n");
    assert_eq!(settings::identity(laptop.journal.path()).unwrap().name, "Work");

    // Renamed to the other journal's name: the pod refuses the settings, the
    // day still goes up, and the settings wait with the pod's words.
    laptop.write(".todayd.json", &format!("{{\"id\": \"{}\", \"name\": \"journal\"}}", work.id));
    laptop.write("2026-10-26.md", "next day\n");
    let summary = laptop.sync().await;
    assert_eq!(summary.sent, ["2026-10-26.md".to_owned()]);
    assert_eq!(summary.held.len(), 1);
    assert_eq!(summary.held[0].path, ".todayd.json");
    assert!(summary.held[0].reason.contains("called Journal"), "{}", summary.held[0].reason);
    // Another name goes up.
    laptop.write(".todayd.json", &format!("{{\"id\": \"{}\", \"name\": \"Office\"}}", work.id));
    assert_eq!(laptop.sync().await.sent, [".todayd.json".to_owned()]);
}

#[tokio::test]
async fn a_computer_synced_before_the_pod_migrated_carries_on_by_the_journals_id() {
    // A pod from before the journals epic: its journal at the root.
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    fs::write(journals.path().join("2026-10-24.md"), "on the pod\n").unwrap();
    let token = devices::add(data.path(), "desk").unwrap();
    let pod = Arc::new(server::Pod::new(journals.path().to_owned(), data.path().to_owned()).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, server::router(pod)).into_future());

    // The computer syncs as an app from before does: `main`, its state
    // under its folder's key.
    let (journal, config) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let dir = config.path();
    let old = state::path_key(journal.path());
    let mut desk = State::default();
    let main = Client::new(&address, &token).unwrap();
    let summary = sync::run(journal.path(), &main, &mut desk, &state::backups(dir, &old), &state::bases(dir, &old)).await;
    assert_eq!(summary.received, [".todayd.json", "2026-10-24.md"]);
    assert!(summary.overwritten.is_empty());
    state::save(dir, &old, &desk).unwrap();

    // It now has the journal's id: its state moves there, and syncs by it.
    let id = state::settle(dir, journal.path()).unwrap();
    assert!(settings::is_id(&id));
    let mut desk = state::load(dir, &id).unwrap();
    let by_id = Client::new(&address, &token).unwrap().for_journal(&id);
    let quiet = sync::run(journal.path(), &by_id, &mut desk, &state::backups(dir, &id), &state::bases(dir, &id)).await;
    assert!(quiet.error.is_none() && quiet.sent.is_empty() && quiet.received.is_empty(), "{quiet:?}");
    fs::write(journal.path().join("2026-10-24.md"), "on the pod\nand here\n").unwrap();
    let sent = sync::run(journal.path(), &by_id, &mut desk, &state::backups(dir, &id), &state::bases(dir, &id)).await;
    assert_eq!(sent.sent, ["2026-10-24.md"]);
    let root = journals.path().join(journals::FIRST_NAME);
    assert_eq!(fs::read_to_string(root.join("2026-10-24.md")).unwrap(), "on the pod\nand here\n");
}

#[tokio::test]
async fn a_journal_put_on_the_pod_keeps_its_own_settings() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    // A journal born on this computer, with settings of its own.
    let id = settings::new_id().unwrap();
    settings::set_identity(desk.journal.path(), &settings::Identity { id: id.clone(), name: "Notes".into() }).unwrap();
    settings::set(desk.journal.path(), "day_start", serde_json::json!(4)).unwrap();
    desk.write("2026-10-26.md", "hello\n");

    // What "Put on the pod" does: make the journal with its id, replace the
    // pod's settings file with this folder's, then sync.
    desk.client.create_journal(Some(&id), "Notes").await.unwrap();
    desk.client = Client::new(&pod.address, &devices::add(pod.data.path(), "desk again").unwrap()).unwrap().for_journal(&id);
    let rev = desk.client.list().await.unwrap().files.into_iter().find(|f| f.path == ".todayd.json").map(|f| f.rev);
    assert!(rev.is_some(), "the pod wrote its own");
    let mine = fs::read(desk.journal.path().join(".todayd.json")).unwrap();
    desk.client.put(".todayd.json", mine.clone(), rev).await.unwrap();
    let summary = desk.sync().await;
    assert!(summary.overwritten.is_empty() && summary.backup.is_none(), "{summary:?}");
    assert_eq!(summary.sent, ["2026-10-26.md"]);
    assert_eq!(fs::read(desk.journal.path().join(".todayd.json")).unwrap(), mine);
    assert_eq!(settings::read(desk.journal.path()).day_start, 4);
}

/// What a snapshot of the pod's disk holds: its journals and data, copied.
/// `restore` starts a new pod from them, gone back to that moment, as after
/// a restore from a snapshot (docs/epics/done/cloud-pod.md, CLOUD-4).
struct Snapshot {
    journals: TempDir,
    data: TempDir,
}

fn copy_all(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            fs::create_dir_all(&target).unwrap();
            copy_all(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn snapshot(pod: &PodFixture) -> Snapshot {
    let (journals, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    copy_all(pod._journals.path(), journals.path());
    copy_all(pod.data.path(), data.path());
    Snapshot { journals, data }
}

impl Snapshot {
    /// The pod from the snapshot, and this computer's client pointed at it
    /// with the token it had: the address is the same after a real restore.
    async fn restore(self, token: &str, id: &str, computers: &mut [&mut Computer]) -> PodFixture {
        let pod = Arc::new(server::Pod::new(self.journals.path().to_owned(), self.data.path().to_owned()).unwrap());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        pod.run_in_background(server::Background { watch: true, thin: false, storage: None, agent: false, subtitles: false, memories: false, summaries: false, routing: false, proposing: false });
        tokio::spawn(axum::serve(listener, server::router(pod)).into_future());
        for computer in computers.iter_mut() {
            computer.client = Client::new(&address, token).unwrap().for_journal(id);
        }
        let journal = self.journals.path().join("Journal");
        PodFixture { _journals: self.journals, journal, id: id.to_owned(), data: self.data, address }
    }
}

const ROLLED_BACK_DAY: &str = "2026-10-20.md";

/// A computer and a pod with one day, a snapshot of the pod, and a second
/// entry synced after the snapshot.
async fn wrote_after_a_snapshot() -> (PodFixture, Computer, String, Snapshot) {
    let pod = start_pod().await;
    let token = devices::add(pod.data.path(), "restored").unwrap();
    let dir = || TempDir::new().unwrap();
    let client = Client::new(&pod.address, &token).unwrap().for_journal(&pod.id);
    let mut desk = Computer { journal: dir(), backups: dir(), bases: dir(), client, state: State::default() };
    desk.write(ROLLED_BACK_DAY, "<!-- entry 09:00 -->\nbefore the snapshot\n");
    assert_eq!(desk.sync().await.error, None);
    let snap = snapshot(&pod);
    desk.write(ROLLED_BACK_DAY, "<!-- entry 09:00 -->\nbefore the snapshot\n<!-- entry 10:00 -->\nafter the snapshot\n");
    desk.write("2026-10-21.md", "<!-- entry 09:00 -->\na day after the snapshot\n");
    assert_eq!(desk.sync().await.error, None);
    (pod, desk, token, snap)
}

#[tokio::test]
async fn a_computer_unchanged_since_its_sync_keeps_what_a_restored_pod_lost() {
    let (old, mut desk, token, snap) = wrote_after_a_snapshot().await;
    let pod = snap.restore(&token, &old.id, &mut [&mut desk]).await;

    let summary = desk.sync().await;
    assert_eq!(summary.error, None);
    assert!(desk.read(ROLLED_BACK_DAY).contains("after the snapshot"), "the entry was lost here: {}", desk.read(ROLLED_BACK_DAY));
    assert!(desk.read("2026-10-21.md").contains("a day after the snapshot"));
    let on_pod = fs::read_to_string(pod.journal.join(ROLLED_BACK_DAY)).unwrap();
    assert!(on_pod.contains("after the snapshot"), "the entry didn't come back to the pod: {on_pod}");
    assert!(fs::read_to_string(pod.journal.join("2026-10-21.md")).unwrap().contains("a day after"));
}

#[tokio::test]
async fn a_computer_that_wrote_more_keeps_it_all_with_a_restored_pod() {
    let (old, mut desk, token, snap) = wrote_after_a_snapshot().await;
    let pod = snap.restore(&token, &old.id, &mut [&mut desk]).await;
    let day = desk.read(ROLLED_BACK_DAY);
    desk.write(ROLLED_BACK_DAY, &format!("{day}<!-- entry 11:00 -->\nwhile the pod was away\n"));

    assert_eq!(desk.sync().await.error, None);
    for text in [desk.read(ROLLED_BACK_DAY), fs::read_to_string(pod.journal.join(ROLLED_BACK_DAY)).unwrap()] {
        for entry in ["before the snapshot", "after the snapshot", "while the pod was away"] {
            assert!(text.contains(entry), "{entry} is gone: {text}");
        }
    }
}

#[tokio::test]
async fn a_file_made_again_after_a_snapshot_isnt_deleted_by_a_restored_pod() {
    let pod = start_pod().await;
    let token = devices::add(pod.data.path(), "restored").unwrap();
    let dir = || TempDir::new().unwrap();
    let client = Client::new(&pod.address, &token).unwrap().for_journal(&pod.id);
    let mut desk = Computer { journal: dir(), backups: dir(), bases: dir(), client, state: State::default() };
    desk.write("keep.md", "so the journal isn't empty\n");
    desk.write(ROLLED_BACK_DAY, "<!-- entry 09:00 -->\nfirst\n");
    assert_eq!(desk.sync().await.error, None);
    fs::remove_file(desk.journal.path().join(ROLLED_BACK_DAY)).unwrap();
    assert_eq!(desk.sync().await.error, None);
    let snap = snapshot(&pod);
    desk.write(ROLLED_BACK_DAY, "<!-- entry 09:00 -->\nwritten again\n");
    assert_eq!(desk.sync().await.error, None);

    let restored = snap.restore(&token, &pod.id, &mut [&mut desk]).await;
    assert_eq!(desk.sync().await.error, None);
    assert!(desk.journal.path().join(ROLLED_BACK_DAY).exists(), "deleted here because of the pod's old deletion");
    assert!(fs::read_to_string(restored.journal.join(ROLLED_BACK_DAY)).unwrap().contains("written again"));
}

#[tokio::test]
async fn a_settings_file_changed_after_a_snapshot_is_backed_up_when_a_restored_pod_replaces_it() {
    let pod = start_pod().await;
    let token = devices::add(pod.data.path(), "restored").unwrap();
    let dir = || TempDir::new().unwrap();
    let client = Client::new(&pod.address, &token).unwrap().for_journal(&pod.id);
    let mut desk = Computer { journal: dir(), backups: dir(), bases: dir(), client, state: State::default() };
    desk.write("attachments/a.png", "first");
    assert_eq!(desk.sync().await.error, None);
    let snap = snapshot(&pod);
    desk.write("attachments/a.png", "second");
    assert_eq!(desk.sync().await.error, None);

    let _restored = snap.restore(&token, &pod.id, &mut [&mut desk]).await;
    let summary = desk.sync().await;
    assert_eq!(summary.error, None);
    let backup = summary.backup.expect("a backup of the newer copy");
    assert_eq!(fs::read_to_string(Path::new(&backup).join("attachments/a.png")).unwrap(), "second");
}

#[tokio::test]
async fn two_computers_end_up_the_same_with_a_restored_pod_and_no_entry_twice() {
    let (old, mut desk, token, snap) = wrote_after_a_snapshot().await;
    // The laptop was last in step before the snapshot's copy changed, so it
    // holds what the pod went back to; a token of its own isn't what's tried.
    let dir = || TempDir::new().unwrap();
    let client = Client::new(&old.address, &token).unwrap().for_journal(&old.id);
    let mut laptop = Computer { journal: dir(), backups: dir(), bases: dir(), client, state: State::default() };
    laptop.sync().await;
    let pod = snap.restore(&token, &old.id, &mut [&mut desk, &mut laptop]).await;

    desk.sync().await;
    laptop.sync().await;
    desk.sync().await;
    let day = desk.read(ROLLED_BACK_DAY);
    assert_eq!(laptop.read(ROLLED_BACK_DAY), day);
    assert_eq!(fs::read_to_string(pod.journal.join(ROLLED_BACK_DAY)).unwrap(), day);
    assert_eq!(day.matches("before the snapshot").count(), 1, "{day}");
    assert_eq!(day.matches("after the snapshot").count(), 1, "{day}");
    assert!(desk.sync().await.sent.is_empty(), "in step");
}

#[tokio::test]
async fn a_thinned_version_is_still_one_the_pod_had() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    let mut laptop = Computer::new(&pod, "laptop");
    desk.write(ROLLED_BACK_DAY, "<!-- entry 09:00 -->\nfirst\n");
    desk.sync().await;
    laptop.sync().await;
    desk.write(ROLLED_BACK_DAY, "<!-- entry 09:00 -->\nfirst, edited\n");
    desk.sync().await;
    forget_history(&pod);
    assert_eq!(laptop.sync().await.merged, Vec::<String>::new(), "a plain download, not a merge from empty");
    assert_eq!(laptop.read(ROLLED_BACK_DAY), desk.read(ROLLED_BACK_DAY));
}


/// A file for the agent goes to the pod's data and never into the journal
/// (docs/epics/done/uploads.md, UP-1).
#[tokio::test]
async fn a_file_for_the_agent_is_kept_on_the_pod_and_not_in_the_journal() {
    let pod = start_pod().await;
    let computer = Computer::new(&pod, "laptop");
    let upload = computer.client.upload("notes.txt", b"a secret line\n".to_vec()).await.unwrap();
    assert_eq!((upload.name.as_str(), upload.size, upload.kind), ("notes.txt", 14, todayd_core::uploads::Kind::Text));
    assert_eq!(upload.markdown(), format!("[notes.txt](upload:{}) <!-- 14 B -->", upload.id));
    // Nothing of it in the journal's folder, at any depth.
    fn files(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() { files(&path, found) } else { found.push(path) }
        }
    }
    let mut found = Vec::new();
    files(&pod.journal, &mut found);
    assert!(found.iter().all(|path| !fs::read(path).unwrap().windows(13).any(|w| w == b"a secret line")), "{found:?}");
    // A binary named as text is refused in a sentence, and nothing is kept.
    let refused = computer.client.upload("notes.txt", b"\x7fELF\x02\x01\x01\x00".to_vec()).await.unwrap_err();
    assert_eq!(refused.kind, sync::api::UPLOAD_REFUSED);
    assert!(refused.message.contains("isn't a kind of file the agent takes"), "{}", refused.message);
    assert_eq!(computer.client.uploads().await.unwrap(), [upload.clone()]);
    // Removed, it is gone from the pod; again is fine.
    computer.client.delete_upload(&upload.id).await.unwrap();
    computer.client.delete_upload(&upload.id).await.unwrap();
    assert!(computer.client.uploads().await.unwrap().is_empty());
    assert!(!journals::data_dir(pod.data.path(), &pod.id).join("uploads").join(&upload.id).exists());
}

/// A journal put on a pod goes up whole: each file is counted as it starts
/// for the pod, so the app can say how far it is. Stopped part of the way
/// (the app closed), the next sync sends only what the pod hasn't got.
#[tokio::test]
async fn the_files_sent_are_counted_and_a_sync_cut_short_goes_on_where_it_stopped() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    desk.sync().await;
    for day in 1..=12 {
        desk.write(&format!("2026-10-{day:02}.md"), &format!("day {day}\n"));
    }
    let heard = std::sync::Mutex::new(Vec::new());
    let sending = |done: usize, total: usize| heard.lock().unwrap().push((done, total));
    let options = sync::Options { sending: Some(&sending), ..sync::Options::default() };
    // The record of this sync is lost, as when the app closes before it is saved: the files are on the pod.
    let mut lost = desk.state.clone();
    let first = sync::run_with(desk.journal.path(), &desk.client, &mut lost, desk.backups.path(), desk.bases.path(), &options).await;
    assert_eq!((first.error, first.sent.len()), (None, 12));
    assert_eq!(*heard.lock().unwrap(), (1..=12).map(|done| (done, 12)).collect::<Vec<_>>());

    heard.lock().unwrap().clear();
    desk.write("2026-10-13.md", "day 13\n");
    let again = sync::run_with(desk.journal.path(), &desk.client, &mut desk.state, desk.backups.path(), desk.bases.path(), &options).await;
    assert_eq!((again.error, again.sent), (None, vec!["2026-10-13.md".to_owned()]));
    assert_eq!(*heard.lock().unwrap(), [(1, 1)]);
}

/// A journal ticked on a device (pods-and-journals, PJ-9): its text first,
/// fetched several at a time with a count heard, the attachments left for
/// the next sync, which brings them with the count too.
#[tokio::test]
async fn a_new_device_takes_the_text_first_and_the_photos_at_the_next_sync() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod, "desk");
    desk.sync().await;
    for day in 1..=20 {
        desk.write(&format!("2026-10-{day:02}.md"), &format!("day {day}\n"));
    }
    for n in 1..=8 {
        desk.write(&format!("attachments/2026-10-01/photo {n}.png"), &format!("png {n}"));
    }
    assert_eq!(desk.sync().await.sent.len(), 28);

    let mut laptop = Computer::new(&pod, "laptop");
    let heard = std::sync::Mutex::new(Vec::new());
    let progress = |done: usize, total: usize, attachment: bool| heard.lock().unwrap().push((done, total, attachment));
    let options = sync::Options { later: true, progress: Some(&progress), sending: None };
    let first = sync::run_with(laptop.journal.path(), &laptop.client, &mut laptop.state, laptop.backups.path(), laptop.bases.path(), &options).await;
    assert_eq!(first.error, None);
    assert_eq!(first.later, 8);
    assert_eq!(laptop.read("2026-10-20.md"), "day 20\n");
    assert!(!laptop.has("attachments/2026-10-01/photo 1.png"));
    // The 20 days and the settings, counted in order, none an attachment.
    let counted: Vec<(usize, usize, bool)> = heard.lock().unwrap().clone();
    assert_eq!(counted, (1..=21).map(|done| (done, 21, false)).collect::<Vec<_>>());
    assert_eq!(laptop.state.rev, 0, "what was left counts as not seen, so the live loop syncs again");

    heard.lock().unwrap().clear();
    let options = sync::Options { later: false, progress: Some(&progress), sending: None };
    let second = sync::run_with(laptop.journal.path(), &laptop.client, &mut laptop.state, laptop.backups.path(), laptop.bases.path(), &options).await;
    assert_eq!((second.error, second.later, second.received.len()), (None, 0, 8));
    assert_eq!(laptop.read("attachments/2026-10-01/photo 8.png"), "png 8");
    assert_eq!(heard.lock().unwrap().last(), Some(&(8, 8, true)));
    assert!(laptop.state.rev > 0);
    // Nothing more to do.
    assert!(laptop.sync().await.received.is_empty());
}

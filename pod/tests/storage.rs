//! A real pod keeping its journal in a folder (docs/epics/done/storage.md,
//! STOR-1), with a computer syncing through it over HTTP on localhost.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use tempfile::TempDir;
use todayd_core::sync::{self, client::Client, state::State};
use todayd_pod::{devices, journals, server, storage};

struct Fixture {
    _journals: TempDir,
    data: TempDir,
    folder: TempDir,
    pod: Arc<server::Pod>,
    id: String,
    address: String,
}

/// A pod that looks at its storage every 50 ms and takes its changes in
/// every 200 ms.
async fn start_pod() -> Fixture {
    start_pod_with(true).await
}

/// `start_pod`, with a journal or none (`id` is then empty).
async fn start_pod_with(journal: bool) -> Fixture {
    let (journals, data, folder) = (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
    let id = if journal { journals::add(journals.path(), data.path(), None, "Journal").unwrap().id } else { String::new() };
    let pod = Arc::new(server::Pod::new(journals.path().to_owned(), data.path().to_owned()).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let times = server::StorageTimes { tick: Duration::from_millis(50), check: Duration::from_millis(200) };
    pod.run_in_background(server::Background { watch: true, thin: false, storage: Some(times), agent: false, subtitles: false, memories: false, summaries: false, routing: false, proposing: false });
    tokio::spawn(axum::serve(listener, server::router(pod.clone())).into_future());
    Fixture { _journals: journals, data, folder, pod, id, address }
}

impl Fixture {
    fn connect(&self, quiet: u64) {
        let backend = storage::Backend::Folder { path: self.folder.path().to_owned() };
        storage::connect(&self.journal_data(), backend, quiet, quiet).unwrap();
    }

    fn journal_data(&self) -> PathBuf {
        journals::data_dir(self.data.path(), &self.id)
    }

    fn in_folder(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.folder.path().join(path)).ok()
    }

    fn write_in_folder(&self, path: &str, text: &str) {
        fs::write(self.folder.path().join(path), text).unwrap();
    }
}

struct Computer {
    journal: TempDir,
    backups: TempDir,
    bases: TempDir,
    client: Client,
    state: State,
}

impl Computer {
    fn new(pod: &Fixture) -> Self {
        let token = devices::add(pod.data.path(), "desk").unwrap();
        let client = Client::new(&pod.address, &token).unwrap().for_journal(&pod.id);
        let dir = || TempDir::new().unwrap();
        Self { journal: dir(), backups: dir(), bases: dir(), client, state: State::default() }
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.journal.path().join(path), text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.journal.path().join(path)).unwrap_or_default()
    }

    async fn sync(&mut self) -> sync::state::Summary {
        let summary = sync::run(self.journal.path(), &self.client, &mut self.state, self.backups.path(), self.bases.path()).await;
        assert_eq!(summary.error, None);
        summary
    }
}

/// Waits up to 5 s for `done`.
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..100 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("Timed out waiting for {what}");
}

const DAY: &str = "2026-10-28.md";

fn day(entries: &[(&str, &str)]) -> String {
    entries.iter().map(|(time, text)| format!("<!-- entry {time} -->\n{text}\n")).collect()
}

fn has_settings(folder: &Path) -> bool {
    folder.join(".todayd.json").is_file()
}

#[tokio::test]
async fn a_journal_kept_in_a_folder_stays_in_step_both_ways() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod);
    desk.sync().await;
    desk.write(DAY, &day(&[("09:00", "start")]));
    desk.sync().await;

    // Connected: the journal is copied there at once.
    pod.connect(0);
    until("the copy", || pod.in_folder(DAY).is_some() && has_settings(pod.folder.path())).await;
    assert_eq!(pod.in_folder(DAY).unwrap(), day(&[("09:00", "start")]));

    // Edited in the folder: the computer gets it.
    pod.write_in_folder(DAY, &day(&[("09:00", "start"), ("09:30", "folder")]));
    for _ in 0..100 {
        if desk.read(DAY).contains("folder") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        desk.sync().await;
    }
    assert!(desk.read(DAY).contains("folder"));

    // Changed on both: merged, in the folder and on the computer.
    desk.write(DAY, &day(&[("09:00", "start"), ("09:30", "folder"), ("10:00", "desk")]));
    pod.write_in_folder(DAY, &day(&[("09:00", "start"), ("09:30", "folder"), ("09:45", "folder again")]));
    desk.sync().await;
    until("the merge in the folder", || pod.in_folder(DAY).is_some_and(|t| t.contains("desk") && t.contains("folder again"))).await;
    desk.sync().await;
    let text = desk.read(DAY);
    assert!(text.contains("desk") && text.contains("folder again"), "{text}");

    // Disconnected: the files stay, and changes stop going there.
    assert!(storage::disconnect(&pod.journal_data()).unwrap());
    tokio::time::sleep(Duration::from_millis(150)).await;
    desk.write("2026-10-29.md", "after\n");
    desk.sync().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(pod.in_folder(DAY).is_some());
    assert_eq!(pod.in_folder("2026-10-29.md"), None);
}

#[tokio::test]
async fn changes_wait_for_quiet_and_go_out_when_the_pod_stops() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod);
    desk.sync().await;
    pod.connect(30);
    until("the copy", || has_settings(pod.folder.path())).await;

    desk.write(DAY, "written\n");
    desk.sync().await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(pod.in_folder(DAY), None, "30 quiet minutes haven't passed");
    // But the folder's own changes still come in.
    pod.write_in_folder("2026-10-27.md", "from the folder\n");
    for _ in 0..100 {
        if desk.read("2026-10-27.md") == "from the folder\n" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        desk.sync().await;
    }
    assert_eq!(desk.read("2026-10-27.md"), "from the folder\n");

    pod.pod.sync_storage_on_stop(Duration::from_secs(5)).await;
    assert_eq!(pod.in_folder(DAY).as_deref(), Some("written\n"));
}

/// Against a real private repo on GitHub, LFS included:
/// `TODAYD_LIVE_REPO=git@github.com:me/test.git TODAYD_LIVE_STORAGE=<dir>
/// cargo test -p todayd-pod --test storage -- --ignored live`, where `<dir>`
/// holds a `deploy_key` added to the repo with write access (make one with
/// `todayd-pod storage connect`, or `ssh-keygen -t ed25519 -f <dir>/deploy_key`).
/// Each run adds a commit to the branch `TODAYD_LIVE_BRANCH` (by default
/// `todayd-live-test`, so a repo meant for a real journal keeps its `main`
/// clean).
#[test]
#[ignore = "needs a private GitHub repo and its deploy key"]
fn live_github_repo() {
    let (Ok(url), Ok(dir)) = (std::env::var("TODAYD_LIVE_REPO"), std::env::var("TODAYD_LIVE_STORAGE")) else {
        panic!("Set TODAYD_LIVE_REPO and TODAYD_LIVE_STORAGE");
    };
    let dir = PathBuf::from(dir);
    let branch = std::env::var("TODAYD_LIVE_BRANCH").unwrap_or_else(|_| "todayd-live-test".into());
    let git = storage::git::Git::new(&dir, &url, &branch);
    git.check().unwrap();
    let (journal, data, bases) = (TempDir::new().unwrap(), TempDir::new().unwrap(), TempDir::new().unwrap());
    let store = todayd_pod::store::Store::new(journal.path(), data.path());
    let stamp = chrono::Utc::now().to_rfc3339();
    fs::write(journal.path().join("2026-10-28.md"), format!("live test {stamp}\n")).unwrap();
    fs::create_dir_all(journal.path().join("attachments/live")).unwrap();
    fs::write(journal.path().join("attachments/live/test.png"), format!("not an image {stamp}")).unwrap();
    let mut state = storage::State::default();
    // The repo's own files come in first; the pod's go out with the push.
    let summary = storage::engine::sync(&store, "j_0123456789abcdef", &git, &mut state, bases.path(), true);
    assert_eq!(summary.error, None);
    let again = storage::engine::sync(&store, "j_0123456789abcdef", &git, &mut state, bases.path(), true);
    assert_eq!(again.error, None);
    assert!(!again.did_something(), "{again:?}");
    assert!(summary.held.is_empty() && again.held.is_empty(), "held: {:?}", again.held);
}

/// `git` on a repo on disk, apart from this machine's git settings.
fn git(repo: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .env("GIT_DIR", repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[tokio::test]
async fn a_device_connects_its_journal_to_a_repo_checks_it_and_disconnects() {
    let pod = start_pod().await;
    let mut desk = Computer::new(&pod);
    desk.write(DAY, "hello\n");
    desk.sync().await;
    assert!(!desk.client.storage().await.unwrap().connected);

    let refused = desk.client.connect_storage("journal").await.unwrap_err();
    assert_eq!(refused.kind, "storage");
    assert!(refused.message.contains("github.com/you/journal"), "{}", refused.message);

    // A repo on disk stands in for GitHub.
    let remote = TempDir::new().unwrap();
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let url = format!("file://{}", remote.path().display());
    let info = desk.client.connect_storage(&url).await.unwrap();
    assert!(info.connected && info.reached.is_none());
    let key = info.public_key.clone().unwrap();
    assert!(key.starts_with("ssh-ed25519 "), "{key}");
    // The same repo again keeps the key.
    assert_eq!(desk.client.connect_storage(&url).await.unwrap().public_key.as_ref(), Some(&key));

    // A check answers at once; the first save follows in the background.
    assert!(desk.client.check_storage().await.unwrap().checked);
    for _ in 0..100 {
        if desk.client.storage().await.unwrap().reached.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let info = desk.client.storage().await.unwrap();
    assert!(info.reached.is_some() && info.error.is_none(), "{info:?}");
    assert_eq!(git(remote.path(), &["show", &format!("main:{DAY}")]), "hello\n");

    let info = desk.client.disconnect_storage().await.unwrap();
    assert!(!info.connected);
    assert_eq!(desk.client.check_storage().await.unwrap_err().kind, "storage");
    // The repo keeps what it had.
    assert_eq!(git(remote.path(), &["show", &format!("main:{DAY}")]), "hello\n");
}

#[tokio::test]
async fn a_check_that_fails_says_why() {
    let pod = start_pod().await;
    let desk = Computer::new(&pod);
    desk.client.connect_storage("file:///nowhere/journal.git").await.unwrap();
    let e = desk.client.check_storage().await.unwrap_err();
    assert_eq!((e.kind, e.message.as_str()), ("storage", "No such repo, or the pod's key isn't added to it"));
}

/// The file `path` on the branch `main` of the repo on disk, if it has it.
fn in_repo(repo: &Path, path: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .env("GIT_DIR", repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["show", &format!("main:{path}")])
        .output()
        .unwrap();
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[tokio::test]
async fn a_new_pod_restores_the_journal_from_its_repo_and_a_device_comes_back() {
    // The old pod keeps the journal in a repo on disk, standing in for GitHub.
    let old = start_pod().await;
    let mut desk = Computer::new(&old);
    desk.sync().await;
    desk.write(DAY, &day(&[("09:00", "start")]));
    desk.write("2026-10-27.md", "yesterday\n");
    desk.sync().await;
    let remote = TempDir::new().unwrap();
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let url = format!("file://{}", remote.path().display());
    storage::connect(&old.journal_data(), storage::Backend::Git { url: url.clone(), branch: "main".into() }, 0, 0).unwrap();
    until("the save", || in_repo(remote.path(), DAY).is_some()).await;
    // Written after the last save: on this computer and the old pod only.
    desk.write(DAY, &day(&[("09:00", "start"), ("10:00", "after the save")]));

    // The old pod is gone; a device restores the journal on a new one.
    let new = start_pod_with(false).await;
    let token = devices::add(new.data.path(), "desk").unwrap();
    let client = Client::new(&new.address, &token).unwrap();
    let waiting = client.restore("file:///nowhere/journal.git").await.unwrap();
    assert!(waiting.journal.is_none() && waiting.waiting.is_some(), "{waiting:?}");
    assert!(waiting.public_key.unwrap().starts_with("ssh-ed25519 "));
    let restored = client.restore(&url).await.unwrap().journal.unwrap();
    assert_eq!((restored.id.as_str(), restored.name.as_str()), (old.id.as_str(), "Journal"));
    assert_eq!(client.journals().await.unwrap().len(), 1);
    assert_eq!(client.restore(&url).await.unwrap_err().kind, "storage");

    // This computer connects to it as the app does (a fresh sync state):
    // nothing is backed up, and the day written since the save merges in.
    desk.client = client.for_journal(&old.id);
    desk.state = State::default();
    let summary = desk.sync().await;
    assert!(summary.backup.is_none() && summary.overwritten.is_empty(), "{summary:?}");
    let text = desk.read(DAY);
    assert_eq!(text.matches("start").count(), 1, "{text}");
    assert!(text.contains("after the save"), "{text}");
    assert_eq!(desk.read("2026-10-27.md"), "yesterday\n");
    let on_pod = new.pod.journal(&old.id).unwrap().store.read(DAY).unwrap().unwrap().0;
    assert_eq!(String::from_utf8(on_pod).unwrap(), text);
    // The new pod keeps it in the repo (after its quiet time; here at once).
    // (Its first sync, right after the restore, may have sent it already.)
    let saved = new.pod.journal(&old.id).unwrap().sync_storage(true).unwrap().unwrap();
    assert_eq!(saved.error, None);
    assert_eq!(in_repo(remote.path(), DAY).unwrap(), text);
}

//! `GET /memory` on the plain port (docs/epics/done/private-pod-stress.md,
//! PP-D1): the guest's memory, each process's, and the pod's own account
//! (its allocator, the request bodies it holds, its folders' sizes by
//! kind). Sizes and times only; a journal is named by its id.

use std::{
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use axum::{extract::Request, middleware::Next, response::Response};
use todayd_core::attest::readings::{Folder, PodAccount, Readings};

/// The folders of each journal open now (`Pod::folder_sizes`).
pub type Folders = Arc<dyn Fn() -> Vec<Folder> + Send + Sync>;

static BODIES: AtomicU64 = AtomicU64::new(0);
static BODIES_PEAK: AtomicU64 = AtomicU64::new(0);

/// Counts a request's body, by its stated length, for as long as the
/// request is being answered.
pub async fn count_bodies(request: Request, next: Next) -> Response {
    let length = request.headers().get(axum::http::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<u64>().ok()).unwrap_or(0);
    if length == 0 {
        return next.run(request).await;
    }
    let now = BODIES.fetch_add(length, Ordering::Relaxed) + length;
    BODIES_PEAK.fetch_max(now, Ordering::Relaxed);
    struct Held(u64);
    impl Drop for Held {
        fn drop(&mut self) {
            BODIES.fetch_sub(self.0, Ordering::Relaxed);
        }
    }
    let _held = Held(length);
    let response = next.run(request).await;
    if length > TRIM_AFTER_BODY {
        trim_soon();
    }
    response
}

/// A request whose body was larger is followed by a trim (PM-10).
const TRIM_AFTER_BODY: u64 = 1 << 20;
/// Freed and kept above this, the allocator is trimmed once a minute.
const TRIM_ABOVE_KB: u64 = 16 * 1024;
const TRIM_EVERY: Duration = Duration::from_secs(60);

/// The trims asked for since the pod started (`trim_soon`): a test's
/// count, since memory given back can't be measured there.
pub static TRIMS_ASKED: AtomicU64 = AtomicU64::new(0);
static TRIMMER: OnceLock<mpsc::SyncSender<()>> = OnceLock::new();

/// Asks for what the allocator holds freed to be given back to the system
/// (`malloc_trim`), on a thread of its own, never in a request's path:
/// after an unlock has read a journal back and after a large body
/// (docs/epics/private-pod-memory.md, PM-10). From the first ask on, the
/// same thread trims once a minute while more than 16 MB is kept.
pub fn trim_soon() {
    TRIMS_ASKED.fetch_add(1, Ordering::Relaxed);
    let trimmer = TRIMMER.get_or_init(|| {
        // One waiting is enough: a second ask before it runs is the same trim.
        let (ask, asked) = mpsc::sync_channel::<()>(1);
        let started = std::thread::Builder::new().name("trim".into()).spawn(move || {
            loop {
                match asked.recv_timeout(TRIM_EVERY) {
                    Ok(()) => trim(),
                    Err(mpsc::RecvTimeoutError::Timeout) if heap().1 > TRIM_ABOVE_KB => trim(),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        if let Err(e) = started {
            eprintln!("No thread to trim the allocator: {e}");
        }
        ask
    });
    let _ = trimmer.try_send(());
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim() {
    // SAFETY: malloc_trim gives glibc's free pages back and takes nothing.
    unsafe { libc::malloc_trim(0) };
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn trim() {}

/// The allocator's in use and freed-but-kept, in kB.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn heap() -> (u64, u64) {
    // SAFETY: mallinfo2 reads glibc's own counters and takes nothing.
    let info = unsafe { libc::mallinfo2() };
    ((info.uordblks + info.hblkhd) as u64 / 1024, info.fordblks as u64 / 1024)
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn heap() -> (u64, u64) {
    (0, 0)
}

/// The folders are walked at most once in five seconds; between, the last
/// sizes are given.
pub struct Source {
    folders: Folders,
    last: Mutex<Option<(Instant, Vec<Folder>)>>,
}

impl Source {
    pub fn new(folders: Folders) -> Arc<Self> {
        Arc::new(Self { folders, last: Mutex::new(None) })
    }

    pub fn none() -> Arc<Self> {
        Self::new(Arc::new(Vec::new))
    }

    pub fn read(&self) -> Readings {
        let folders = {
            let mut last = self.last.lock().unwrap();
            match &*last {
                // None yet (still locked) is asked again at once.
                Some((at, sizes)) if at.elapsed() < Duration::from_secs(5) && !sizes.is_empty() => sizes.clone(),
                _ => {
                    let sizes = (self.folders)();
                    *last = Some((Instant::now(), sizes.clone()));
                    sizes
                }
            }
        };
        let (heap_used_kb, heap_freed_kept_kb) = heap();
        Readings::now(PodAccount {
            heap_used_kb,
            heap_freed_kept_kb,
            bodies_kb: BODIES.load(Ordering::Relaxed) / 1024,
            bodies_peak_kb: BODIES_PEAK.load(Ordering::Relaxed) / 1024,
            open_files: open_files(),
            folders,
        })
    }
}

/// The pod's open files, connections among them.
fn open_files() -> u64 {
    std::fs::read_dir("/proc/self/fd").map_or(0, |entries| entries.count() as u64)
}

/// Bytes under `path`, files only, not following links.
pub fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if meta.is_dir() {
        std::fs::read_dir(path).into_iter().flatten().flatten().map(|entry| size_of(&entry.path())).sum()
    } else if meta.is_file() {
        meta.len()
    } else {
        0
    }
}

/// One journal's folders by kind: `root` the journal's own folder, `data`
/// its folder in the pod's data.
pub fn folder(id: &str, root: &Path, data: &Path) -> Folder {
    let mut folder = Folder { journal: id.to_owned(), ..Folder::default() };
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let kb = size_of(&entry.path()) / 1024;
        match entry.file_name().to_str() {
            Some("attachments") => folder.attachments_kb += kb,
            Some(".todayd") => folder.settings_kb += kb,
            _ => folder.text_kb += kb,
        }
    }
    for entry in std::fs::read_dir(data).into_iter().flatten().flatten() {
        let kb = size_of(&entry.path()) / 1024;
        match entry.file_name().to_str() {
            Some(crate::store::HISTORY) => folder.history_kb += kb,
            Some("search" | "vectors") => folder.index_kb += kb,
            Some("uploads") => folder.laid_out_kb += kb,
            Some("storage" | "repo.git") => folder.clone_kb += kb,
            _ => folder.other_kb += kb,
        }
    }
    folder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journals_folders_are_sized_by_kind_and_named_by_id() {
        let (root, data) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        std::fs::write(root.path().join("2026-11-21.md"), vec![b'a'; 4096]).unwrap();
        std::fs::create_dir_all(root.path().join("attachments")).unwrap();
        std::fs::write(root.path().join("attachments/photo of Seoul.jpg"), vec![0; 8192]).unwrap();
        std::fs::create_dir_all(data.path().join("history/ab")).unwrap();
        std::fs::write(data.path().join("history/ab/cd"), vec![0; 2048]).unwrap();
        std::fs::create_dir_all(data.path().join("uploads")).unwrap();
        std::fs::write(data.path().join("uploads/x.csv"), vec![0; 1024]).unwrap();
        let folder = folder("j_1", root.path(), data.path());
        assert_eq!(folder, Folder { journal: "j_1".into(), text_kb: 4, attachments_kb: 8, history_kb: 2, laid_out_kb: 1, ..Folder::default() });
        let said = serde_json::to_string(&Source::new(Arc::new(move || vec![folder.clone()])).read()).unwrap();
        assert!(!said.contains("Seoul") && !said.contains("2026-11-21") && said.contains("\"j_1\""), "{said}");
        #[cfg(target_os = "linux")]
        assert!(Source::none().read().pod.open_files > 0, "the walk of /proc/self/fd is one at least");
    }
}

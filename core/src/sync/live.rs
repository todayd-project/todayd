//! Live sync (SYNC-4): a connection's background loop, which syncs when
//! the journal folder changes (a save, another editor, a script), when the
//! pod says it has something new, and every few minutes in case either
//! was missed. Shared by every app; the pod uses `watch` for its own
//! journal folder.
//!
//! The loop belongs to a connection (one journal on one pod), not to the
//! journal open in the app, so syncing journals that aren't open is later
//! a choice of policy (journals epic, JRN-3).

use std::{future::Future, path::Path, pin::Pin, time::Duration};

use notify::{RecursiveMode, Watcher};
use tokio::{
    sync::{Notify, mpsc},
    time::Instant,
};

use super::{
    api::{Pushed, ThreadAnswer},
    client::Client,
    paths,
};
use crate::runner::RunEvent;

/// How long the folder must be quiet before a sync: a save is a few
/// events (the temp file, the rename).
const QUIET: Duration = Duration::from_millis(500);
/// The longest a stream of changes holds a sync back.
const MAX_WAIT: Duration = Duration::from_secs(3);
/// A sync this often anyway, for anything both signals missed (a file held
/// back last time, a watcher that lost events).
const EVERY: Duration = Duration::from_secs(300);
/// Waits between attempts to reach the pod's live updates.
const RETRY_FIRST: Duration = Duration::from_secs(2);
/// At most this long, so a pod back from a restart is found soon (a sync
/// that missed it waits for that). An attempt at a pod that is down costs
/// next to nothing.
const RETRY_MAX: Duration = Duration::from_secs(10);

/// Watches the journal at `root`: the receiver gets a `()` whenever a file
/// that syncs changes, appears or goes. Keep the watcher: dropping it stops
/// the watching.
pub fn watch(root: &Path) -> notify::Result<(notify::RecommendedWatcher, mpsc::UnboundedReceiver<()>)> {
    let (tx, rx) = mpsc::unbounded_channel();
    let root_owned = root.to_owned();
    // A Mac's watcher names a changed file by its real path, Linux's by the
    // path watched: a journal reached through a link (a Mac's `/var` and
    // `/tmp` are links) is known by both.
    let real = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // An error (the kernel's queue overflowed) may hide a change.
        // Reading a file is no change.
        let relevant = event.map_or(true, |event| !event.kind.is_access() && event.paths.iter().any(|p| syncs(&root_owned, p) || syncs(&real, p)));
        if relevant {
            let _ = tx.send(());
        }
    })?;
    watcher.watch(root, RecursiveMode::Recursive)?;
    Ok((watcher, rx))
}

/// Whether the changed `full` path is a file that syncs, or a folder that
/// may hold some (a removed attachments folder).
fn syncs(root: &Path, full: &Path) -> bool {
    let Ok(relative) = full.strip_prefix(root) else {
        return false;
    };
    let path: Vec<&str> = relative.iter().filter_map(|p| p.to_str()).collect();
    paths::check(&path.join("/")).is_ok()
}

/// What the loop knows of the pod's live updates, said after each try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// Connected: the pod is reached.
    Up,
    /// Not connected, and the pod can't be reached.
    Down,
    /// Not connected: there was no room to start a private pod's sandbox
    /// (`attest::session::is_full`). Tried again like `Down`, and said in
    /// other words.
    Full,
    /// Not connected, for a reason that waits on me, not on the network
    /// (docs/areas/sync.md, "Out of reach, and why"): the pod's password
    /// isn't on this device, or isn't the current one;
    Password,
    /// the account is suspended;
    Suspended,
    /// the sandbox isn't one this device trusts.
    Untrusted,
    /// A private pod that ended for want of use (it said so, or its host
    /// says so): expected, and it starts again at what I do next.
    Asleep,
}

impl Link {
    /// What a try that failed with `e` says of the pod.
    pub fn of(e: &crate::journal::Error) -> Self {
        if crate::attest::session::is_asleep(e) {
            Link::Asleep
        } else if crate::attest::session::is_full(e) {
            Link::Full
        } else if [crate::attest::session::NO_SECRET, crate::attest::session::WRONG_PASSWORD].contains(&e.kind) {
            Link::Password
        } else if e.kind == crate::attest::session::SUSPENDED {
            Link::Suspended
        } else if e.kind == crate::attest::session::UNTRUSTED {
            Link::Untrusted
        } else {
            Link::Down
        }
    }

    /// Why the pod is out of reach, where it isn't just that: the word the
    /// page is told (`pod-link`'s `why`).
    pub fn why(self) -> Option<&'static str> {
        match self {
            Link::Full => Some("full"),
            Link::Password => Some("password"),
            Link::Suspended => Some("suspended"),
            Link::Untrusted => Some("untrusted"),
            Link::Up | Link::Down | Link::Asleep => None,
        }
    }
}

/// What a sync of the connection gave: the pod journal's rev it reached,
/// `None` if it didn't reach the pod.
pub type SyncFuture = Pin<Box<dyn Future<Output = Option<u64>> + Send>>;

/// Runs the connection's loop until the future is dropped, starting with a
/// sync: `sync` is called for each sync and must not run two at once with
/// any other (the caller's lock). `rev`: the pod's rev at the last sync.
/// `on_run` gets the events of tools run on the pod (SYNC-6);
/// `on_answers` the agent's answers as they are written (AGT-3), with
/// `true` when they replace all those shown; `on_link` whether the live
/// updates are connected: `Up` at each connection, and `Down` or `Asleep`
/// when one drops and after each try that fails. `wake` cuts a wait
/// between tries short (I am back: the pod is being started for me).
/// `fresh` (told by `notify_one`): the device's network changed, so the
/// connection there is, or the try under way, belongs to a path that may
/// be gone; it is dropped (`Down`) and made again at once, with no wait.
/// What the app shows of the pod is the caller's, from `on_link`: a
/// connection made again within its patience shows nothing.
pub async fn run(
    root: &Path,
    client: &Client,
    mut rev: u64,
    sync: impl Fn() -> SyncFuture,
    on_run: impl Fn(RunEvent),
    on_answers: impl Fn(Vec<ThreadAnswer>, bool),
    on_link: impl Fn(Link),
    wake: &Notify,
    fresh: &Notify,
) {
    // Without a watcher (too many folders watched already), the pod's
    // updates and the timer still sync.
    let (_watcher, mut changes) = match watch(root) {
        Ok((watcher, changes)) => (Some(watcher), changes),
        Err(e) => {
            eprintln!("Not watching {} for changes: {e}", root.display());
            (None, mpsc::unbounded_channel().1)
        }
    };
    let (pod_tx, mut pod_revs) = mpsc::unbounded_channel();
    let events = async {
        let mut wait = RETRY_FIRST;
        loop {
            // A try begun on the old network is given up for one on the new.
            let tried = tokio::select! {
                tried = client.events() => tried,
                () = fresh.notified() => continue,
            };
            match tried {
                Err(e) => on_link(Link::of(&e)),
                Ok(mut events) => {
                    on_link(Link::Up);
                    let mut ended = false;
                    let mut again_now = false;
                    loop {
                        let pushed = tokio::select! {
                            pushed = events.next() => pushed,
                            () = fresh.notified() => {
                                again_now = true;
                                None
                            }
                        };
                        let Some(pushed) = pushed else { break };
                        wait = RETRY_FIRST;
                        match pushed {
                            Pushed::Changed(changed) => {
                                let _ = pod_tx.send(changed.rev);
                            }
                            Pushed::Run { run } => on_run(run),
                            Pushed::Answers { answers } => on_answers(answers, true),
                            Pushed::Answer { answer } => on_answers(vec![answer], false),
                            // A private pod stopped: its next session waits
                            // for me, so the retries below find it asleep.
                            Pushed::Ended { .. } => {
                                client.ended();
                                ended = true;
                                break;
                            }
                        }
                    }
                    on_link(if ended { Link::Asleep } else { Link::Down });
                    if again_now {
                        wait = RETRY_FIRST;
                        continue;
                    }
                }
            }
            // I am back (`wake`): the pod is being started for me, so the
            // next try is now, not up to `RETRY_MAX` later.
            tokio::select! {
                () = tokio::time::sleep(wait) => wait = (wait * 2).min(RETRY_MAX),
                () = wake.notified() => wait = RETRY_FIRST,
                () = fresh.notified() => wait = RETRY_FIRST,
            }
        }
    };
    let driver = async {
        // Changes made while the loop wasn't running, on either side.
        // `missed`: the last sync didn't reach the pod, so the pod's next
        // word (it is back) brings a sync even with nothing new there.
        let mut missed = true;
        if let Some(reached) = sync().await {
            rev = reached;
            missed = false;
        }
        // `Some`: when the first change since the last sync was seen, and
        // the latest.
        let mut due: Option<(Instant, Instant)> = None;
        let mut every = tokio::time::interval_at(Instant::now() + EVERY, EVERY);
        loop {
            let deadline = due.map(|(first, last)| (last + QUIET).min(first + MAX_WAIT));
            let now_due = async {
                match deadline {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                Some(()) = changes.recv() => {
                    let now = Instant::now();
                    due = Some((due.map_or(now, |(first, _)| first), now));
                    continue;
                }
                Some(pod) = pod_revs.recv() => {
                    if pod <= rev && !missed {
                        continue;
                    }
                }
                () = now_due => {}
                _ = every.tick() => {}
            }
            due = None;
            match sync().await {
                Some(reached) => (rev, missed) = (reached, false),
                None => missed = true,
            }
            // The sync's own downloads show as changes; they come to a quick
            // sync that finds nothing to do.
        }
    };
    tokio::join!(events, driver);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_try_says_why_the_pod_is_out_of_reach() {
        use crate::attest::session::{NO_SECRET, SUSPENDED, UNTRUSTED, WRONG_PASSWORD};
        let of = |kind: &'static str| Link::of(&crate::journal::Error::new(kind, "words"));
        assert!(of("offline") == Link::Down && of("private_pod") == Link::Down);
        assert!(of(NO_SECRET) == Link::Password && of(WRONG_PASSWORD) == Link::Password);
        assert!(of(SUSPENDED) == Link::Suspended && of(UNTRUSTED) == Link::Untrusted);
        assert_eq!([Link::Up, Link::Down, Link::Asleep].map(Link::why), [None; 3]);
        assert_eq!([Link::Full, Link::Password, Link::Suspended, Link::Untrusted].map(Link::why), [Some("full"), Some("password"), Some("suspended"), Some("untrusted")]);
    }
}

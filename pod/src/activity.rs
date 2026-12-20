//! Whether the pod is in use (docs/areas/private-pod.md, "A session's end"):
//! what a private pod's host asks before it ends the sandbox. The pod, not
//! an app, knows whether anyone is there, so the host asks it.
//!
//! One clock, "idle since", and a count of work in progress:
//!
//! - **Me** (`me`): a request of mine through an app that changes something
//!   (a save, a file added, a merge by hand, settings), or an app saying I
//!   am there (`/v1/present`, on real input). Sets the clock back.
//! - **Work for me** (`work`): an answer, a job, a plan's steps, a merge,
//!   an export. Holds the pod while it runs; the clock starts at its end.
//! - **Upkeep** (the night's memory, subtitles, scope lines) and what isn't
//!   activity (live updates and their pings, a sync with nothing to send,
//!   the unlock) touch neither.
//!
//! - **A wake** (`woken`): a device woke the pod for a job due, with no
//!   word of mine (docs/epics/app-driven-jobs.md, WAKE-1). Touches neither;
//!   until a word of mine comes, the session is a wake's (`Report::wake`),
//!   which the host stops after a minute idle, not ten.
//!
//! The host stops a pod idle for ten minutes with no work, and one that has
//! claimed work for 30 minutes with nothing from me; both are its numbers,
//! sent with the stop, and the pod refuses a stop they no longer hold for,
//! so a word of mine between the host's look and its stop calls it off.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// The model calls that are upkeep: they don't hold the pod (`Agent`'s
/// `what` for each call). Everything else the agent does is for me.
pub const UPKEEP: [&str; 4] = ["memory", "note-memory", "subtitle", "summary"];

pub struct Activity {
    state: Mutex<State>,
    /// `true` once a stop is taken: the pod ends.
    stopping: watch::Sender<bool>,
}

struct State {
    /// Since when nothing of mine came and no work ran.
    idle_since: Instant,
    /// The last word of mine.
    mine: Instant,
    working: usize,
    /// A device woke the pod for a job.
    woken: bool,
    /// A word of mine came since the pod started.
    used: bool,
}

/// `GET /activity`: what the host learns, and nothing of what.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Seconds idle: 0 while work runs.
    pub idle: u64,
    /// Work for me is running.
    pub working: bool,
    /// Seconds since the last word of mine.
    pub mine: u64,
    /// A stop was taken.
    pub stopping: bool,
    /// The session is a wake's: woken for a job, nothing of mine since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wake: bool,
    /// The guest's memory: how much of it the pod and the journals take is
    /// the operator's to see, as sizes and times are (docs/areas/private-pod.md,
    /// "The promise"), and the host logs its lows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<todayd_core::attest::unlock::Memory>,
}

/// `POST /stop`: the host's numbers, which must still hold.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Stop {
    /// Stop if no work runs and the pod has been idle this many seconds.
    #[serde(default)]
    pub idle: Option<u64>,
    /// Stop if nothing of mine came for this many seconds, work or not.
    #[serde(default)]
    pub mine: Option<u64>,
    /// `idle` holds only while the session is a wake's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wake: bool,
}

/// Held while work for me runs.
pub struct Work(Arc<Activity>);

impl Drop for Work {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.working -= 1;
        if state.working == 0 {
            state.idle_since = Instant::now();
        }
    }
}

impl Default for Activity {
    fn default() -> Self {
        let now = Instant::now();
        Self { state: Mutex::new(State { idle_since: now, mine: now, working: 0, woken: false, used: false }), stopping: watch::channel(false).0 }
    }
}

impl Activity {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// A word of mine: the clock goes back.
    pub fn me(&self) {
        let mut state = self.state.lock().unwrap();
        let now = Instant::now();
        state.mine = now;
        state.idle_since = now;
        state.used = true;
    }

    /// A device woke the pod for a job: a session of nothing else is
    /// stopped soon after its work.
    pub fn woken(&self) {
        self.state.lock().unwrap().woken = true;
    }

    /// Work for me, held until the guard is dropped.
    pub fn work(self: &Arc<Self>) -> Work {
        self.state.lock().unwrap().working += 1;
        Work(self.clone())
    }

    /// Work for me unless `what` is upkeep.
    pub fn work_unless_upkeep(self: &Arc<Self>, what: &str) -> Option<Work> {
        (!UPKEEP.contains(&what)).then(|| self.work())
    }

    pub fn report(&self) -> Report {
        let state = self.state.lock().unwrap();
        let working = state.working > 0;
        Report {
            idle: if working { 0 } else { state.idle_since.elapsed().as_secs() },
            working,
            mine: state.mine.elapsed().as_secs(),
            stopping: *self.stopping.borrow(),
            wake: state.woken && !state.used,
            memory: todayd_core::attest::unlock::Memory::now(),
        }
    }

    /// Takes the host's stop if its numbers still hold, and from then on
    /// the pod is stopping; `false` if they don't (something of mine came
    /// since the host looked), and nothing changes. A stop asks one of
    /// the two; a stop asking neither is refused.
    pub fn stop(&self, asked: Stop) -> bool {
        let state = self.state.lock().unwrap();
        let held = |secs: u64, since: Instant| since.elapsed() >= Duration::from_secs(secs);
        let wake = !asked.wake || (state.woken && !state.used);
        let idle = asked.idle.is_some_and(|secs| state.working == 0 && held(secs, state.idle_since)) && wake;
        let mine = asked.mine.is_some_and(|secs| held(secs, state.mine));
        if idle || mine {
            // Under the state's lock: no word of mine lands between the
            // check and the stop.
            self.stopping.send_replace(true);
        }
        idle || mine || *self.stopping.borrow()
    }

    pub fn is_stopping(&self) -> bool {
        *self.stopping.borrow()
    }

    /// Resolves once a stop is taken.
    pub async fn stopped(&self) {
        let mut stopping = self.stopping.subscribe();
        let _ = stopping.wait_for(|stopping| *stopping).await;
    }

    /// For tests: as if the clock had last gone back `ago`.
    #[doc(hidden)]
    pub fn idle_for(&self, ago: Duration) {
        let mut state = self.state.lock().unwrap();
        let then = Instant::now().checked_sub(ago).expect("the clock goes back that far");
        state.idle_since = then;
        state.mine = then;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEN: Duration = Duration::from_secs(600);

    #[test]
    fn a_pod_idle_ten_minutes_with_no_work_is_stopped() {
        let activity = Activity::new();
        assert!(!activity.stop(Stop { idle: Some(600), mine: None, wake: false }));
        activity.idle_for(TEN);
        let report = activity.report();
        assert!(report.idle >= 600 && !report.working && !report.stopping, "{report:?}");
        assert!(activity.stop(Stop { idle: Some(600), mine: None, wake: false }));
        assert!(activity.report().stopping);
        // Asked again, it says it is stopping all the same.
        assert!(activity.stop(Stop::default()));
    }

    #[test]
    fn work_holds_the_pod_and_the_clock_starts_at_its_end() {
        let activity = Activity::new();
        activity.idle_for(TEN * 2);
        let work = activity.work();
        assert_eq!(activity.report().idle, 0);
        assert!(activity.report().working);
        assert!(!activity.stop(Stop { idle: Some(600), mine: None, wake: false }), "a run in progress holds the pod");
        // Work with nothing of mine for long enough is stopped all the same.
        assert!(!activity.stop(Stop { idle: None, mine: Some(1800), wake: false }));
        drop(work);
        let report = activity.report();
        assert!(!report.working && report.idle < 2 && report.mine >= 1200, "{report:?}");
        assert!(!activity.stop(Stop { idle: Some(600), mine: None, wake: false }));
    }

    #[test]
    fn work_claimed_for_long_with_nothing_of_mine_is_stopped() {
        let activity = Activity::new();
        let _work = activity.work();
        activity.idle_for(Duration::from_secs(1800));
        assert!(activity.stop(Stop { idle: None, mine: Some(1800), wake: false }));
    }

    #[test]
    fn a_word_of_mine_after_the_hosts_look_calls_the_stop_off() {
        let activity = Activity::new();
        activity.idle_for(TEN);
        assert!(activity.report().idle >= 600);
        activity.me();
        assert!(!activity.stop(Stop { idle: Some(600), mine: Some(600), wake: false }));
        assert!(!activity.report().stopping);
    }

    #[test]
    fn upkeep_doesnt_hold_the_pod() {
        let activity = Activity::new();
        assert!(activity.work_unless_upkeep("memory").is_none());
        assert!(activity.work_unless_upkeep("subtitle").is_none());
        let reply = activity.work_unless_upkeep("reply");
        assert!(reply.is_some() && activity.report().working);
    }

    #[test]
    fn a_session_only_a_wake_used_is_a_wakes_until_a_word_of_mine() {
        let activity = Activity::new();
        assert!(!activity.report().wake);
        activity.woken();
        activity.idle_for(Duration::from_secs(60));
        assert!(activity.report().wake);
        // A word of mine: an ordinary session, which a wake's stop doesn't end.
        activity.me();
        activity.idle_for(Duration::from_secs(60));
        assert!(!activity.report().wake);
        assert!(!activity.stop(Stop { idle: Some(60), mine: None, wake: true }));
        // A wake's stop, while it is one.
        let activity = Activity::new();
        activity.woken();
        let work = activity.work();
        activity.idle_for(Duration::from_secs(120));
        assert!(!activity.stop(Stop { idle: Some(60), mine: None, wake: true }), "a job running holds it");
        drop(work);
        activity.idle_for(Duration::from_secs(60));
        assert!(activity.stop(Stop { idle: Some(60), mine: None, wake: true }));
    }

    #[tokio::test]
    async fn a_stop_is_heard() {
        let activity = Activity::new();
        let heard = tokio::spawn({
            let activity = activity.clone();
            async move { activity.stopped().await }
        });
        activity.idle_for(TEN);
        assert!(activity.stop(Stop { idle: Some(600), mine: None, wake: false }));
        tokio::time::timeout(Duration::from_secs(1), heard).await.unwrap().unwrap();
    }
}

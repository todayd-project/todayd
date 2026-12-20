//! Reminders as the phone's own notifications (epics `done/notifications.md`
//! and `done/watch.md`, `docs/areas/reminders.md`). The reminder lists sync to
//! the phone, so the phone schedules a notification for each open reminder
//! still to come, and Android shows it at its time whether the app runs or
//! not; no push service. `reconcile` makes Android's scheduled set match
//! the lists of every journal the phone knows, after a sync, a change to a
//! list and at a start. The plan (`plan`) is pure and tested here.
//!
//! The alarms and notifications are the app's own Kotlin
//! (`ReminderAlarms.kt`), given the plan as JSON (`Plan::to_json`): by the
//! app's `reminder-alarms` plugin while the page is up, or as what Rust
//! answers a notification's button or the phone's restart (`Native.kt`),
//! which run with no window. A reminder's notification has Done, Snooze 1
//! hour and Tomorrow 9:00 (`act`), shown on a paired watch too; they change
//! the list and sync it, the app running or not.
//!
//! A tap on a notification reaches the page through `MainActivity.kt`,
//! which hands the notification to `notification_tapped` here, whether the
//! tap started the app or found it running.

// The plan is used on the phone only, and in the tests everywhere.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

use chrono::{Duration, NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use todayd_core::{
    journal::{Error, Journal, Result},
    registry, reminders, settings,
};

/// Android lets an app hold about 500 alarms; this many of the soonest are
/// scheduled, and the next ones as those go by.
const MOST: usize = 64;

/// The posts of jobs this phone has shown, in the config folder: a wake
/// shows only what is new.
const JOBS_SHOWN: &str = "jobs-shown.json";

/// Where a tap takes the page: the journal, the list and the entry the
/// reminder links to (as the list's rows give it, `2026-11-06.md#09:12`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tap {
    pub journal: String,
    pub list: String,
    pub context: Option<String>,
}

/// The reminder a notification's buttons change: its journal's folder, its
/// list and its line as written (`reminders::edit` finds it by the line).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub journal: String,
    pub list: String,
    pub line: String,
}

/// One open reminder with a time: a notification at `at`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alarm {
    /// The same for the same reminder (journal, list, time and words), so a
    /// reminder keeps its notification across reconciles; a new time or new
    /// words is another notification.
    pub id: i32,
    pub at: NaiveDateTime,
    pub title: String,
    pub body: String,
    pub tap: Tap,
    /// For Done and Snooze; `None` for a job, whose notification only says
    /// its answer is in.
    pub target: Option<Target>,
}

/// The open reminders with a time in the journal at `root`, from every
/// list in its `reminders/` folder, and its jobs (`jobs/Jobs.md`), each at
/// its time, where the phone wakes the pod rather than show anything
/// (app-driven jobs, WAKE-5). Reads only: a journal with
/// no lists gets none made (`Journal::reminder_lists` makes the default one).
pub fn alarms(root: &Path, now: NaiveDateTime) -> Vec<Alarm> {
    let journal = settings::read(root).name.unwrap_or_else(|| root.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
    let mut alarms = job_alarms(root, &journal, now);
    let Ok(items) = fs::read_dir(root.join(reminders::FOLDER)) else {
        return alarms;
    };
    for item in items.flatten() {
        let (Ok(file), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else {
            continue;
        };
        let Some(list) = file.strip_suffix(".md").filter(|n| kind.is_file() && reminders::is_name(n)) else {
            continue;
        };
        let Ok(text) = fs::read_to_string(item.path()) else {
            continue;
        };
        for row in reminders::rows(&text, now, false) {
            let Some(at) = row.when.as_deref().and_then(|w| NaiveDateTime::parse_from_str(w, reminders::TIME).ok()) else {
                continue;
            };
            if row.done || row.text.trim().is_empty() {
                continue;
            }
            let path = root.to_string_lossy();
            alarms.push(Alarm {
                id: id_of(&[&path, list, row.when.as_deref().unwrap_or(""), &row.text]),
                at,
                title: row.text.clone(),
                body: if list == reminders::DEFAULT { journal.clone() } else { format!("{journal} · {list}") },
                tap: Tap { journal: path.clone().into_owned(), list: list.to_owned(), context: row.context },
                target: Some(Target { journal: path.into_owned(), list: list.to_owned(), line: row.line }),
            });
        }
    }
    alarms
}

/// The jobs' alarms: one for each open job, at its time. Not shown: the
/// phone wakes the pod (`wake_and_show`), and shows the posts that landed.
fn job_alarms(root: &Path, journal: &str, now: NaiveDateTime) -> Vec<Alarm> {
    let Ok(text) = fs::read_to_string(root.join(reminders::JOBS_PATH)) else { return Vec::new() };
    let path = root.to_string_lossy();
    reminders::rows(&text, now, false)
        .into_iter()
        .filter(|row| !row.done && !row.text.trim().is_empty())
        .filter_map(|row| {
            let at = NaiveDateTime::parse_from_str(row.when.as_deref()?, reminders::TIME).ok()?;
            Some(Alarm {
                id: id_of(&[&path, reminders::JOBS, row.when.as_deref().unwrap_or(""), &row.text]),
                at,
                title: row.text.clone(),
                body: format!("{journal} · a job"),
                tap: Tap { journal: path.clone().into_owned(), list: reminders::JOBS.to_owned(), context: row.context },
                target: None,
            })
        })
        .collect()
}

/// A notification id from `parts`: FNV-1a, kept positive. Stable across
/// runs and Rust versions, as Android keeps the ids.
fn id_of(parts: &[&str]) -> i32 {
    let mut hash: u32 = 0x811c_9dc5;
    for part in parts {
        for byte in part.bytes().chain([0]) {
            hash ^= u32::from(byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
    }
    (hash & 0x7fff_ffff) as i32
}

/// What to change on Android to match the lists.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Scheduled for a reminder no longer open (ticked, deleted, a new
    /// time or words): cancelled.
    pub cancel: Vec<i32>,
    /// Open, still to come and not scheduled: scheduled, soonest first.
    pub schedule: Vec<Alarm>,
    /// Every open reminder's id, shown or to come. A notification on the
    /// screen whose id isn't here (ticked elsewhere, or by its own Done) is
    /// taken off the screen; Kotlin asks Android which are shown.
    pub keep: Vec<i32>,
}

/// The plan from the open reminders and Android's `pending` (scheduled,
/// not yet shown) notifications. A reminder whose time has passed is left
/// alone: Android has shown it (a shown one leaves `pending`), or it came
/// in by a sync too late, and the pod posts it on today either way.
pub fn plan(open: &[Alarm], now: NaiveDateTime, pending: &[i32]) -> Plan {
    let keep: HashSet<i32> = open.iter().map(|a| a.id).collect();
    let pending_set: HashSet<i32> = pending.iter().copied().collect();
    let mut coming: Vec<&Alarm> = open.iter().filter(|a| a.at > now).collect();
    coming.sort_by_key(|a| a.at);
    let mut seen = HashSet::new();
    let schedule = coming
        .into_iter()
        .take(MOST)
        .filter(|a| !pending_set.contains(&a.id) && seen.insert(a.id))
        .cloned()
        .collect();
    let mut keep: Vec<i32> = keep.into_iter().collect();
    keep.sort_unstable();
    Plan { cancel: pending.iter().copied().filter(|id| !keep.contains(id)).collect(), schedule, keep }
}

/// What Kotlin is told (`ReminderAlarms.apply`).
#[derive(Serialize)]
struct PlanJson<'a> {
    cancel: &'a [i32],
    keep: &'a [i32],
    schedule: Vec<AlarmJson<'a>>,
}

#[derive(Serialize)]
struct AlarmJson<'a> {
    id: i32,
    /// Milliseconds since 1970, as `AlarmManager` takes them.
    at: i64,
    title: &'a str,
    body: &'a str,
    /// The JSON `MainActivity` hands to `notification_tapped` on a tap, in
    /// the notification plugin's shape (`extra.tap`, `tap_of`).
    tap: String,
    target: Option<&'a Target>,
    /// A job's alarm: the pod is woken, nothing shown (`JobWakeService`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    job: bool,
}

impl Plan {
    pub fn to_json(&self) -> String {
        let schedule = self
            .schedule
            .iter()
            .filter_map(|a| {
                // A time that doesn't exist here (the clocks going forward) is left out.
                let at = a.at.and_local_timezone(chrono::Local).earliest()?.timestamp_millis();
                let tap = serde_json::json!({ "id": a.id, "extra": { "tap": a.tap } }).to_string();
                Some(AlarmJson { id: a.id, at, title: &a.title, body: &a.body, tap, target: a.target.as_ref(), job: a.tap.list == reminders::JOBS })
            })
            .collect();
        serde_json::to_string(&PlanJson { cancel: &self.cancel, keep: &self.keep, schedule }).unwrap_or_default()
    }
}

/// What this app has scheduled on Android: each notification's id and
/// time, kept in the config folder (`RECORD`). Android can't be asked what
/// an app has scheduled.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Record(BTreeMap<i32, NaiveDateTime>);

/// The record's file in the app's config folder.
const RECORD: &str = "reminder-alarms.json";
/// The record of the alarms the notification plugin scheduled, before the
/// watch epic: those are cancelled and scheduled again as the app's own, so
/// every reminder gets its buttons.
const PLUGIN_RECORD: &str = "scheduled-notifications.json";

impl Record {
    /// Read from `dir`; empty if there is none or it doesn't parse.
    pub fn read(dir: &Path) -> Self {
        Self::read_file(&dir.join(RECORD))
    }

    fn read_file(path: &Path) -> Self {
        let saved: BTreeMap<i32, String> = fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Self(saved.into_iter().filter_map(|(id, at)| Some((id, NaiveDateTime::parse_from_str(&at, reminders::TIME).ok()?))).collect())
    }

    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        let saved: BTreeMap<i32, String> = self.0.iter().map(|(id, at)| (*id, at.format(reminders::TIME).to_string())).collect();
        fs::write(dir.join(RECORD), serde_json::to_string(&saved).unwrap_or_default())
    }

    /// The ids still to come at `now`: Android's pending set. One whose time
    /// has passed has been shown.
    pub fn pending(&self, now: NaiveDateTime) -> Vec<i32> {
        self.0.iter().filter(|(_, at)| **at > now).map(|(id, _)| *id).collect()
    }

    /// The record once `plan` is carried out: the pending ones not
    /// cancelled, and the ones scheduled.
    pub fn after(&self, plan: &Plan, now: NaiveDateTime) -> Self {
        let mut next: BTreeMap<i32, NaiveDateTime> = self.0.iter().filter(|(id, at)| **at > now && !plan.cancel.contains(id)).map(|(id, at)| (*id, *at)).collect();
        next.extend(plan.schedule.iter().map(|a| (a.id, a.at)));
        Self(next)
    }
}

/// The plan for every journal the phone knows, its record saved as if it
/// were carried out (an alarm set but not recorded could never be
/// cancelled; one recorded but not set is only cancelled for nothing).
/// `restarted`: the phone has restarted, which drops every alarm, so all
/// are scheduled again.
pub fn plan_now(dir: &Path, now: NaiveDateTime, restarted: bool) -> std::io::Result<Plan> {
    let open: Vec<Alarm> = registry::list(dir)
        .into_iter()
        .map(|k| std::path::PathBuf::from(k.path))
        .filter(|root| root.is_dir())
        .flat_map(|root| alarms(&root, now))
        .collect();
    let plugins = dir.join(PLUGIN_RECORD);
    let record = if restarted { Record::default() } else { Record::read(dir) };
    // The plugin's alarms, once: cancelled (Kotlin cancels the plugin's
    // alarms too, before it schedules) and the open ones scheduled again.
    let from_plugin = if plugins.exists() { Record::read_file(&plugins).pending(now) } else { Vec::new() };
    // Not counted as the app's own: cancelled and scheduled again.
    let mut pending = record.pending(now);
    pending.retain(|id| !from_plugin.contains(id));
    let mut plan = plan(&open, now, &pending);
    for id in from_plugin {
        if !plan.cancel.contains(&id) {
            plan.cancel.push(id);
        }
    }
    record.after(&plan, now).write(dir)?;
    if plugins.exists() {
        fs::remove_file(&plugins)?;
    }
    Ok(plan)
}

/// A job's post to show, after a wake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobPost {
    pub id: i32,
    pub title: String,
    pub text: String,
    /// As `AlarmJson::tap`: today, at the post.
    pub tap: String,
}

/// The job posts in the journals at `roots` since the alarm's minute `at`
/// (and on today, past midnight), not yet shown on this phone; noted as
/// shown in `dir`. Notes of days before yesterday are let go.
pub fn new_job_posts(dir: &Path, roots: &[std::path::PathBuf], at: NaiveDateTime, now: NaiveDateTime) -> Vec<JobPost> {
    let path = dir.join(JOBS_SHOWN);
    let mut shown: std::collections::BTreeSet<String> = fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut days = vec![(at.date(), at.format("%H:%M").to_string())];
    if now.date() != at.date() {
        days.push((now.date(), "00:00".to_owned()));
    }
    let mut found = Vec::new();
    for root in roots {
        let journal = settings::read(root).name.unwrap_or_else(|| root.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
        let folder = root.to_string_lossy();
        for (day, since) in &days {
            let date = day.format("%Y-%m-%d").to_string();
            for post in todayd_core::wake::posts_since(root, &date, since) {
                let key = format!("{folder}\n{date}\n{}\n{}", post.created, post.title);
                if !shown.insert(key) {
                    continue;
                }
                let id = id_of(&[&folder, reminders::JOBS, &date, &post.created, &post.title]);
                let tap = Tap { journal: folder.clone().into_owned(), list: reminders::JOBS.to_owned(), context: Some(format!("{date}.md#{}", post.created)) };
                let text = if post.text.is_empty() { journal.clone() } else { post.text };
                found.push(JobPost { id, title: post.title, text, tap: serde_json::json!({ "id": id, "extra": { "tap": tap } }).to_string() });
            }
        }
    }
    let since = (now.date() - Duration::days(1)).format("%Y-%m-%d").to_string();
    shown.retain(|key| key.split('\n').nth(1).is_some_and(|date| date >= since.as_str()));
    if let Err(e) = todayd_core::journal::atomic_write(&path, serde_json::to_string(&shown).unwrap_or_default().as_bytes()) {
        eprintln!("todayd: could not note the jobs' posts shown: {e}");
    }
    found
}

/// What a notification's button does to its reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Ticked; a repeating one moves to its next time.
    Done,
    /// An hour from now.
    Hour,
    /// Tomorrow at 9:00.
    Tomorrow,
}

impl Act {
    pub fn parse(what: &str) -> Option<Self> {
        match what {
            "done" => Some(Self::Done),
            "hour" => Some(Self::Hour),
            "tomorrow" => Some(Self::Tomorrow),
            _ => None,
        }
    }
}

/// Carries out a button on the reminder `target`, in its list as it is on
/// disk now (`Journal::change_list`). A reminder changed or gone meanwhile
/// (ticked elsewhere, a sync) is left as it is: `Err` with `kind: "gone"`.
pub fn act(target: &Target, what: Act, now: NaiveDateTime) -> Result<()> {
    let now = now.with_second(0).and_then(|t| t.with_nanosecond(0)).unwrap_or(now);
    let edit = match what {
        Act::Done => reminders::Edit::Done(true),
        Act::Hour => reminders::Edit::When(now + Duration::hours(1)),
        Act::Tomorrow => reminders::Edit::When((now.date() + Duration::days(1)).and_time(NaiveTime::from_hms_opt(9, 0, 0).expect("9:00"))),
    };
    if !reminders::is_name(&target.list) {
        return Err(Error::new("invalid", "Not a reminder list"));
    }
    Journal::open(Path::new(&target.journal))?.change_list(&target.list, |t| reminders::edit(t, &target.line, &edit, now))?;
    Ok(())
}

/// The tap's `Tap` from the notification's JSON (`extra.tap`).
pub fn tap_of(notification: &str) -> Option<Tap> {
    let value: serde_json::Value = serde_json::from_str(notification).ok()?;
    serde_json::from_value(value.get("extra")?.get("tap")?.clone()).ok()
}

#[cfg(target_os = "android")]
pub use android::{alarms_plugin, notification_tapped, reconcile, set_app};

/// Elsewhere there are no notifications yet.
#[cfg(not(target_os = "android"))]
pub fn reconcile(_app: &tauri::AppHandle) {}

/// Reconciles at the page's start and when it goes to the background. Not
/// at the app's setup: the plugins' Android halves load with the webview,
/// and a call before that fails.
#[tauri::command]
pub fn reconcile_notifications(app: tauri::AppHandle) {
    reconcile(&app);
}

/// The tap waiting for the page, taken once (`None` off Android).
#[tauri::command]
pub fn take_notification_tap() -> Option<Tap> {
    #[cfg(target_os = "android")]
    return android::take();
    #[cfg(not(target_os = "android"))]
    None
}

#[cfg(target_os = "android")]
mod android {
    use std::{
        path::{Path, PathBuf},
        sync::{Mutex, OnceLock, mpsc},
        time::Duration,
    };

    use serde::Serialize;
    use tauri::{
        AppHandle, Emitter, Manager, Wry,
        plugin::{PluginHandle, TauriPlugin},
    };
    use tauri_plugin_notification::{NotificationExt, PermissionState};

    use super::{Act, Target, plan_now, tap_of};

    /// How long a button waits for its sync with the pod: Android gives a
    /// receiver about 10 s. A sync not done by then goes on if the app
    /// stays alive, and otherwise at the app's next opening.
    const SYNC_WAIT: Duration = Duration::from_secs(7);

    static APP: OnceLock<AppHandle> = OnceLock::new();
    /// One plan at a time (its record is read and written).
    static PLANNING: Mutex<()> = Mutex::new(());
    /// Asked once per start, so a "no" isn't asked again at every sync.
    static ASKED: Mutex<bool> = Mutex::new(false);
    static TAP: Mutex<Option<super::Tap>> = Mutex::new(None);

    /// The app's own `ReminderAlarmsPlugin` (Kotlin), which sets the alarms.
    struct Alarms(PluginHandle<Wry>);

    #[derive(Serialize)]
    struct Apply {
        plan: String,
    }

    pub fn alarms_plugin() -> TauriPlugin<Wry> {
        tauri::plugin::Builder::new("reminder-alarms")
            .setup(|app, api| {
                app.manage(Alarms(api.register_android_plugin("dev.todayd.app", "ReminderAlarmsPlugin")?));
                Ok(())
            })
            .build()
    }

    pub fn set_app(app: &AppHandle) {
        let _ = APP.set(app.clone());
    }

    pub fn take() -> Option<super::Tap> {
        TAP.lock().unwrap().take()
    }

    fn now() -> chrono::NaiveDateTime {
        chrono::Local::now().naive_local()
    }

    /// Makes Android's notifications match the reminder lists, on a thread
    /// of its own (the plugins' calls wait on Android's main thread).
    pub fn reconcile(app: &AppHandle) {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = run(&app) {
                eprintln!("todayd: notifications: {e}");
            }
        });
    }

    fn run(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
        let dir = crate::config_dir(app).map_err(|e| e.message)?;
        let plan = {
            let _one = PLANNING.lock().unwrap();
            plan_now(&dir, now(), false)?
        };
        if !plan.schedule.is_empty() {
            // Android 13 and later ask before an app's first notification.
            let n = app.notification();
            let state = n.permission_state()?;
            if matches!(state, PermissionState::Prompt | PermissionState::PromptWithRationale) && !std::mem::replace(&mut *ASKED.lock().unwrap(), true) {
                n.request_permission()?;
            }
        }
        app.state::<Alarms>().0.run_mobile_plugin::<serde_json::Value>("apply", Apply { plan: plan.to_json() })?;
        Ok(())
    }

    /// A button on a reminder's notification (`ReminderActionReceiver`),
    /// with or without the app running: the list changed, the journal
    /// synced, and the plan for Kotlin to carry out.
    fn button(dir: &Path, target: &Target, what: Act) -> String {
        if let Err(e) = super::act(target, what, now()) {
            eprintln!("todayd: a reminder's button: {}", e.message);
        } else {
            let (tx, rx) = mpsc::channel();
            let root = PathBuf::from(&target.journal);
            let dir_owned = dir.to_owned();
            tauri::async_runtime::spawn(async move {
                // With the app running, its sync: the page hears of it and the
                // journal's lock is held; else the sync alone.
                let done = match APP.get() {
                    Some(app) => crate::pod::sync_journal(app, &root).await.map(|_| ()),
                    None => crate::pod::sync_files(&dir_owned, &root).await.map(|_| ()),
                };
                let _ = tx.send(done);
            });
            match rx.recv_timeout(SYNC_WAIT) {
                Ok(Err(e)) if e.kind != "not_connected" => eprintln!("todayd: a reminder's sync: {}", e.message),
                Err(_) => eprintln!("todayd: a reminder's sync is taking long; left to finish"),
                _ => {}
            }
        }
        plan_json(dir, false)
    }

    fn plan_json(dir: &Path, restarted: bool) -> String {
        let _one = PLANNING.lock().unwrap();
        match plan_now(dir, now(), restarted) {
            Ok(plan) => plan.to_json(),
            Err(e) => {
                eprintln!("todayd: notifications: {e}");
                String::new()
            }
        }
    }

    /// `Native.act` (Kotlin): a button, by its name (`done`, `hour`,
    /// `tomorrow`), on the reminder at `line` in `list` of the journal at
    /// `journal`; `dir` is the app's config folder. Answers the plan's JSON,
    /// empty if there is none to carry out.
    #[jni::jni_mangle("dev.todayd.app.Native")]
    pub fn act<'caller>(
        mut env: jni::EnvUnowned<'caller>,
        _this: jni::objects::JObject<'caller>,
        dir: jni::objects::JString<'caller>,
        journal: jni::objects::JString<'caller>,
        list: jni::objects::JString<'caller>,
        line: jni::objects::JString<'caller>,
        what: jni::objects::JString<'caller>,
    ) -> jni::objects::JObject<'caller> {
        env.with_env(|env| -> jni::errors::Result<_> {
            let dir = PathBuf::from(dir.try_to_string(env)?);
            let target = Target { journal: journal.try_to_string(env)?, list: list.try_to_string(env)?, line: line.try_to_string(env)? };
            let json = match Act::parse(&what.try_to_string(env)?) {
                Some(what) => button(&dir, &target, what),
                None => plan_json(&dir, false),
            };
            Ok(jni::objects::JObject::from(env.new_string(json)?))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    /// A reminder's alarm (app-driven jobs, WAKE-7): its entry written on
    /// today in its journal, as the pod would write it, and the journal
    /// synced (at most `SYNC_WAIT`); the plan, a repeating one having moved.
    fn remind(dir: &Path, root: &Path) -> String {
        match todayd_core::remind::post_just_due(root, now()) {
            Ok(written) if !written.is_empty() => {
                let (tx, rx) = mpsc::channel();
                let (dir_owned, root_owned) = (dir.to_owned(), root.to_owned());
                tauri::async_runtime::spawn(async move {
                    let done = match APP.get() {
                        Some(app) => {
                            if crate::pod::is_open(app, &root_owned) {
                                let _ = app.emit("written-here", &written);
                            }
                            crate::pod::sync_journal(app, &root_owned).await.map(drop)
                        }
                        None => crate::pod::sync_files(&dir_owned, &root_owned).await.map(drop),
                    };
                    let _ = tx.send(done);
                });
                match rx.recv_timeout(SYNC_WAIT) {
                    Ok(Err(e)) if e.kind != "not_connected" => eprintln!("todayd: a reminder's sync: {}", e.message),
                    Err(_) => eprintln!("todayd: a reminder's sync is taking long; left to finish"),
                    _ => {}
                }
            }
            Ok(_) => {}
            Err(e) => eprintln!("todayd: a reminder's entry: {}", e.message),
        }
        plan_json(dir, false)
    }

    /// `Native.remind` (Kotlin, `ReminderDueReceiver`): a reminder's alarm
    /// in the journal at `journal`; answers the plan's JSON.
    #[jni::jni_mangle("dev.todayd.app.Native")]
    pub fn remind_jni<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, dir: jni::objects::JString<'caller>, journal: jni::objects::JString<'caller>) -> jni::objects::JObject<'caller> {
        env.with_env(|env| -> jni::errors::Result<_> {
            let dir = PathBuf::from(dir.try_to_string(env)?);
            let json = remind(&dir, Path::new(&journal.try_to_string(env)?));
            Ok(jni::objects::JObject::from(env.new_string(json)?))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    /// How long a job's wake waits for the runs it took up: a foreground
    /// service holds the phone for it (`JobWakeService`).
    const WAKE_WAIT: Duration = Duration::from_secs(10 * 60);
    /// One wake at a time: jobs at the same minute share the first's.
    static WAKING: Mutex<()> = Mutex::new(());

    /// A job's alarm (app-driven jobs, WAKE-5): the pod woken, the
    /// journals on it synced, and what to show: the job posts since the
    /// alarm's minute not shown yet, and the plan.
    fn wake_and_show(dir: &Path, at: chrono::NaiveDateTime) -> String {
        let _one = WAKING.lock().unwrap();
        let roots = crate::pod::on_device_pod(dir);
        let dir_owned = dir.to_owned();
        let synced = roots.clone();
        tauri::async_runtime::block_on(async move {
            match crate::pod::wake_device_pod(&dir_owned, WAKE_WAIT).await {
                Ok(woken) => {
                    let posted: usize = woken.journals.iter().map(|j| j.posted.len()).sum();
                    eprintln!("todayd: woke the pod for a job: {posted} posted{}", if woken.finished { "" } else { ", still running" });
                }
                Err(e) => eprintln!("todayd: could not wake the pod for a job: {}", e.message),
            }
            for root in &synced {
                let done = match APP.get() {
                    Some(app) => crate::pod::sync_journal(app, root).await.map(drop),
                    None => crate::pod::sync_files(&dir_owned, root).await.map(drop),
                };
                if let Err(e) = done {
                    eprintln!("todayd: no sync of {} after a wake: {}", root.display(), e.message);
                }
            }
        });
        let posts = super::new_job_posts(dir, &roots, at, now());
        let plan = plan_json(dir, false);
        serde_json::json!({ "plan": plan, "posts": posts }).to_string()
    }

    /// `Native.wakeJobs` (Kotlin, `JobWakeService`): a job's alarm at
    /// `at` (milliseconds since 1970); answers `{plan, posts}`.
    #[jni::jni_mangle("dev.todayd.app.Native")]
    pub fn wake_jobs<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, dir: jni::objects::JString<'caller>, at: jni::sys::jlong) -> jni::objects::JObject<'caller> {
        env.with_env(|env| -> jni::errors::Result<_> {
            let dir = PathBuf::from(dir.try_to_string(env)?);
            let at = chrono::DateTime::from_timestamp_millis(at).map(|t| t.with_timezone(&chrono::Local).naive_local()).unwrap_or_else(now);
            let json = wake_and_show(&dir, at);
            Ok(jni::objects::JObject::from(env.new_string(json)?))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    /// `Native.replan` (Kotlin): the plan after the phone restarts, which
    /// drops every alarm.
    #[jni::jni_mangle("dev.todayd.app.Native")]
    pub fn replan<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, dir: jni::objects::JString<'caller>) -> jni::objects::JObject<'caller> {
        env.with_env(|env| -> jni::errors::Result<_> {
            let json = plan_json(Path::new(&dir.try_to_string(env)?), true);
            Ok(jni::objects::JObject::from(env.new_string(json)?))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    /// `Native.initTls` (Kotlin): as `MainActivity`'s, for a sync started by
    /// a button with no activity.
    #[jni::jni_mangle("dev.todayd.app.Native")]
    pub fn init_tls<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, context: jni::objects::JObject<'caller>) {
        env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    /// Called by `MainActivity` with a tapped notification's JSON, at a
    /// start and while running; the page takes it (`take_notification_tap`),
    /// told by `notification-tap` if it is up.
    #[jni::jni_mangle("dev.todayd.app.MainActivity")]
    pub fn notification_tapped<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, notification: jni::objects::JString<'caller>) {
        env.with_env(|env| -> jni::errors::Result<()> {
            let json = notification.try_to_string(env)?;
            if let Some(tap) = tap_of(&json) {
                *TAP.lock().unwrap() = Some(tap);
                if let Some(app) = APP.get() {
                    let _ = app.emit("notification-tap", ());
                }
            }
            Ok(())
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, reminders::TIME).unwrap()
    }

    fn write(root: &Path, list: &str, text: &str) {
        fs::create_dir_all(root.join(reminders::FOLDER)).unwrap();
        fs::write(root.join(reminders::path(list)), text).unwrap();
    }

    #[test]
    fn open_reminders_with_a_time_from_every_list() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("My Journal");
        write(
            &root,
            reminders::DEFAULT,
            "- [ ] 2026-11-07 09:00 Call mom ([context](../2026-11-06.md#09:12))\n- [ ] No time here\n- [x] 2026-11-05 18:00 Dry cleaning\n",
        );
        write(&root, "Work", "- [ ] 2026-11-06 08:00 Standup\n");
        fs::write(root.join("reminders/.hidden.md"), "- [ ] 2026-11-08 09:00 Hidden\n").unwrap();
        let mut found = alarms(&root, at("2026-11-06 10:00"));
        found.sort_by_key(|a| a.at);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].title.as_str(), found[0].body.as_str()), ("Standup", "My Journal · Work"));
        assert_eq!((found[1].title.as_str(), found[1].body.as_str()), ("Call mom", "My Journal"));
        assert_eq!(found[1].tap, Tap { journal: root.to_string_lossy().into_owned(), list: reminders::DEFAULT.into(), context: Some("2026-11-06.md#09:12".into()) });
    }

    #[test]
    fn a_job_wakes_the_pod_at_its_time() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("My Journal");
        fs::create_dir_all(root.join("jobs")).unwrap();
        fs::write(root.join("jobs/Jobs.md"), "- [ ] 2026-11-06 23:35 every weekday Check the S&P ([context](../2026-11-06.md#19:39))\n- [x] 2026-11-05 09:00 Done\n").unwrap();
        let found = alarms(&root, at("2026-11-06 10:00"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].at, at("2026-11-06 23:35"));
        assert_eq!((found[0].title.as_str(), found[0].body.as_str()), ("Check the S&P", "My Journal · a job"));
        let plan = Plan { schedule: found.clone(), ..Plan::default() };
        assert!(plan.to_json().contains("\"job\":true"), "{}", plan.to_json());
        assert_eq!(found[0].tap.list, reminders::JOBS);
        assert_eq!(found[0].tap.context.as_deref(), Some("2026-11-06.md#19:39"));
    }

    /// After a wake (WAKE-5): the job posts since the alarm's minute, each
    /// shown once, its first line and the next, a tap opening today at it.
    #[test]
    fn the_posts_a_wake_brought_are_shown_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("My Journal");
        fs::create_dir_all(&root).unwrap();
        let day = "<!-- entry 07:00 by a1 \"Juno\" job -->\n**Weather**\n\nSunny.\n<!-- entry 09:00 by a1 \"Juno\" job -->\n**Check the S&P** ([context](2026-11-20.md#19:39))\n\nDown 1.2%.\n";
        fs::write(root.join("2026-11-21.md"), day).unwrap();
        let roots = [root.clone()];
        let found = new_job_posts(dir.path(), &roots, at("2026-11-21 09:00"), at("2026-11-21 09:02"));
        assert_eq!(found.iter().map(|p| (p.title.as_str(), p.text.as_str())).collect::<Vec<_>>(), [("Check the S&P", "Down 1.2%.")]);
        let tap = tap_of(&found[0].tap).unwrap();
        assert_eq!((tap.list.as_str(), tap.context.as_deref()), (reminders::JOBS, Some("2026-11-21.md#09:00")));
        // Shown: not again, by another wake.
        assert!(new_job_posts(dir.path(), &roots, at("2026-11-21 09:00"), at("2026-11-21 09:05")).is_empty());
        // A job with nothing to post: nothing new to show.
        assert!(new_job_posts(dir.path(), &roots, at("2026-11-21 10:00"), at("2026-11-21 10:01")).is_empty());
    }

    #[test]
    fn a_journal_without_lists_has_none_and_gets_none_made() {
        let dir = tempfile::tempdir().unwrap();
        assert!(alarms(dir.path(), at("2026-11-06 10:00")).is_empty());
        assert!(!dir.path().join(reminders::FOLDER).exists());
    }

    #[test]
    fn the_same_reminder_keeps_its_id_and_a_new_time_changes_it() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "A", "- [ ] 2026-11-07 09:00 Call mom\n");
        let first = alarms(dir.path(), at("2026-11-06 10:00"))[0].id;
        write(dir.path(), "A", "# A\n\n- [ ] 2026-11-07 09:00 Call mom\n- [ ] 2026-11-08 09:00 Other\n");
        assert_eq!(alarms(dir.path(), at("2026-11-06 11:00"))[0].id, first);
        write(dir.path(), "A", "- [ ] 2026-11-07 10:00 Call mom\n");
        assert_ne!(alarms(dir.path(), at("2026-11-06 10:00"))[0].id, first);
        assert!(first >= 0);
    }

    fn alarm(id: i32, when: &str) -> Alarm {
        Alarm { id, at: at(when), title: String::new(), body: String::new(), tap: Tap { journal: String::new(), list: String::new(), context: None }, target: None }
    }

    #[test]
    fn plans_what_is_new_and_cancels_what_went() {
        let now = at("2026-11-06 10:00");
        let open = [alarm(1, "2026-11-06 12:00"), alarm(2, "2026-11-07 09:00"), alarm(3, "2026-11-06 09:00")];
        // 1 is scheduled; 9 was ticked elsewhere; 3 has fired and shows.
        let plan = plan(&open, now, &[1, 9]);
        assert_eq!(plan.schedule.iter().map(|a| a.id).collect::<Vec<_>>(), [2]);
        assert_eq!(plan.cancel, [9]);
        // 3 is still open, so it stays on the screen; any other shown goes.
        assert_eq!(plan.keep, [1, 2, 3]);
    }

    #[test]
    fn a_time_passed_is_not_scheduled_again() {
        let plan = plan(&[alarm(1, "2026-11-06 09:59")], at("2026-11-06 10:00"), &[]);
        assert_eq!(plan, Plan { keep: vec![1], ..Plan::default() });
    }

    #[test]
    fn only_the_soonest_are_scheduled() {
        let open: Vec<Alarm> = (0..100).rev().map(|i| alarm(i, &format!("2026-12-{:02} {:02}:00", 1 + i / 24, i % 24))).collect();
        let plan = plan(&open, at("2026-11-06 10:00"), &[]);
        assert_eq!(plan.schedule.len(), MOST);
        assert_eq!(plan.schedule[0].id, 0);
        assert!(plan.cancel.is_empty());
    }

    #[test]
    fn a_deleted_or_moved_reminder_is_cancelled_by_the_record() {
        let dir = tempfile::tempdir().unwrap();
        let now = at("2026-11-06 10:00");
        let first = plan(&[alarm(1, "2026-11-06 12:00"), alarm(2, "2026-11-07 09:00")], now, &Record::read(dir.path()).pending(now));
        Record::default().after(&first, now).write(dir.path()).unwrap();
        // 1 deleted; 2 moved to a new time, so a new id.
        let later = at("2026-11-06 11:00");
        let record = Record::read(dir.path());
        let second = plan(&[alarm(3, "2026-11-07 10:00")], later, &record.pending(later));
        assert_eq!(second.cancel, [1, 2]);
        assert_eq!(second.schedule.iter().map(|a| a.id).collect::<Vec<_>>(), [3]);
        assert_eq!(record.after(&second, later).pending(later), [3]);
    }

    #[test]
    fn a_shown_notification_leaves_the_record() {
        let mut record = Record::default();
        record.0.insert(1, at("2026-11-06 09:00"));
        record.0.insert(2, at("2026-11-06 12:00"));
        let now = at("2026-11-06 10:00");
        assert_eq!(record.pending(now), [2]);
        assert_eq!(record.after(&Plan::default(), now).0.len(), 1);
    }

    #[test]
    fn the_tap_from_the_plugins_json() {
        let json = r#"{"id":5,"title":"Call mom","extra":{"tap":{"journal":"/j","list":"Default Reminders","context":null}}}"#;
        assert_eq!(tap_of(json), Some(Tap { journal: "/j".into(), list: "Default Reminders".into(), context: None }));
        assert_eq!(tap_of(r#"{"id":5}"#), None);
    }

    #[test]
    fn a_reminders_alarm_names_its_line_and_a_jobs_none() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("My Journal");
        write(&root, reminders::DEFAULT, "- [ ] 2026-11-07 09:00 Call mom ([context](../2026-11-06.md#09:12))\n");
        fs::create_dir_all(root.join("jobs")).unwrap();
        fs::write(root.join("jobs/Jobs.md"), "- [ ] 2026-11-07 10:00 Check the S&P\n").unwrap();
        let found = alarms(&root, at("2026-11-06 10:00"));
        let reminder = found.iter().find(|a| a.title == "Call mom").unwrap();
        let target = reminder.target.as_ref().unwrap();
        assert_eq!(target.line, "- [ ] 2026-11-07 09:00 Call mom ([context](../2026-11-06.md#09:12))");
        assert_eq!(target.list, reminders::DEFAULT);
        assert!(found.iter().find(|a| a.title == "Check the S&P").unwrap().target.is_none());
    }

    fn list(root: &Path, name: &str) -> String {
        fs::read_to_string(root.join(reminders::path(name))).unwrap()
    }

    fn target_of(root: &Path, line: &str) -> Target {
        Target { journal: root.to_string_lossy().into_owned(), list: reminders::DEFAULT.into(), line: line.into() }
    }

    #[test]
    fn done_ticks_and_a_repeating_one_moves_on() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, reminders::DEFAULT, "- [ ] 2026-11-07 09:00 Call mom\n- [ ] 2026-11-09 09:00 every weekday Stand-up\n");
        let now = at("2026-11-07 09:01");
        act(&target_of(root, "- [ ] 2026-11-07 09:00 Call mom"), Act::Done, now).unwrap();
        act(&target_of(root, "- [ ] 2026-11-09 09:00 every weekday Stand-up"), Act::Done, at("2026-11-09 09:01")).unwrap();
        let text = list(root, reminders::DEFAULT);
        assert!(text.contains("- [x] 2026-11-07 09:00 Call mom"), "{text}");
        assert!(text.contains("- [ ] 2026-11-10 09:00 every weekday Stand-up"), "{text}");
    }

    #[test]
    fn snooze_an_hour_from_now_or_to_tomorrow_morning() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, reminders::DEFAULT, "- [ ] 2026-11-07 09:00 Call mom\n- [ ] 2026-11-07 09:00 Water plants\n");
        act(&target_of(root, "- [ ] 2026-11-07 09:00 Call mom"), Act::Hour, at("2026-11-07 09:12")).unwrap();
        act(&target_of(root, "- [ ] 2026-11-07 09:00 Water plants"), Act::Tomorrow, at("2026-11-07 23:30")).unwrap();
        let text = list(root, reminders::DEFAULT);
        assert!(text.contains("- [ ] 2026-11-07 10:12 Call mom"), "{text}");
        assert!(text.contains("- [ ] 2026-11-08 09:00 Water plants"), "{text}");
    }

    #[test]
    fn a_reminder_changed_meanwhile_is_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, reminders::DEFAULT, "- [x] 2026-11-07 09:00 Call mom\n");
        let e = act(&target_of(root, "- [ ] 2026-11-07 09:00 Call mom"), Act::Done, at("2026-11-07 09:01")).unwrap_err();
        assert_eq!(e.kind, "gone");
        assert_eq!(list(root, reminders::DEFAULT), "- [x] 2026-11-07 09:00 Call mom\n");
    }

    #[test]
    fn the_plan_for_kotlin_has_the_time_in_milliseconds_and_the_tap() {
        let mut a = alarm(7, "2026-11-07 09:00");
        a.target = Some(Target { journal: "/j".into(), list: "L".into(), line: "- [ ] x".into() });
        let json: serde_json::Value = serde_json::from_str(&Plan { cancel: vec![3], schedule: vec![a], keep: vec![7] }.to_json()).unwrap();
        let local = at("2026-11-07 09:00").and_local_timezone(chrono::Local).earliest().unwrap().timestamp_millis();
        assert_eq!(json["schedule"][0]["at"], local);
        assert_eq!(json["schedule"][0]["target"]["line"], "- [ ] x");
        assert_eq!(json["cancel"], serde_json::json!([3]));
        let tap: String = serde_json::from_value(json["schedule"][0]["tap"].clone()).unwrap();
        assert_eq!(tap_of(&tap).map(|t| t.journal), Some(String::new()));
    }

    #[test]
    fn the_plugins_alarms_are_cancelled_and_scheduled_again_once() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let root = dir.path().join("My Journal");
        fs::create_dir_all(&config).unwrap();
        write(&root, reminders::DEFAULT, "- [ ] 2026-11-07 09:00 Call mom\n");
        registry::opened(&config, &root).unwrap();
        let now = at("2026-11-06 10:00");
        let id = alarms(&root, now)[0].id;
        fs::write(config.join(PLUGIN_RECORD), format!(r#"{{"{id}":"2026-11-07 09:00","5":"2026-11-08 09:00"}}"#)).unwrap();
        let first = plan_now(&config, now, false).unwrap();
        let mut cancelled = first.cancel.clone();
        cancelled.sort_unstable();
        assert_eq!(cancelled, [5, id]);
        assert_eq!(first.schedule.iter().map(|a| a.id).collect::<Vec<_>>(), [id]);
        assert!(!config.join(PLUGIN_RECORD).exists());
        let second = plan_now(&config, now, false).unwrap();
        assert!(second.cancel.is_empty() && second.schedule.is_empty());
        // A restart drops every alarm: all scheduled again.
        assert_eq!(plan_now(&config, now, true).unwrap().schedule.len(), 1);
    }
}

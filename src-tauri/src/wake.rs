//! Jobs driven by the app, on a computer while the app runs
//! (docs/epics/app-driven-jobs.md, WAKE-4). A private pod has no sandbox
//! at a job's time unless a device starts one: at the next job's time in
//! the journals here on the private pod, the pod is woken
//! (`Session::wake`), and those journals synced, which brings the post
//! as any sync does. Nothing new on the page.
//!
//! The time is looked at every `LOOK_EVERY` against the wall's clock: a
//! computer's sleep stops a timer's, so a time passed while it slept is
//! found soon after it wakes. A sync that touched the jobs' list looks at
//! once (`again`). It also writes the reminders that just came due on
//! today (`post_reminders`, WAKE-7).
//!
//! With the app closed (WAKE-6), a timer of the system's runs the app's
//! own program with no window, `todayd --wake` (`once`): it wakes the pod
//! if a job is due, syncs, sets the timer to the next job's time, and
//! exits. On Linux a systemd user timer (`timer`), which runs a time
//! missed while the computer slept or was off once it is back; on a Mac a
//! launchd agent, which does the same; Windows with its build. The app keeps the timer at the next time
//! too, and holds a lock (`APP_LOCK`) the program finds held and leaves
//! the work to it. The setting `wake_closed` (on by default) takes the
//! timer away. The time last woken for is shared by both (`WOKEN`).

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::{Local, NaiveDateTime};
use tauri::AppHandle;
use tokio::sync::Notify;

/// The time every job due up to was woken for, in the config folder.
const WOKEN: &str = "wake.json";
/// Held by the running app.
const APP_LOCK: &str = "app.lock";

/// How often the next time is looked at.
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// How long a wake waits for the runs it took up.
const WAIT: Duration = Duration::from_secs(5 * 60);

static NOW: Notify = Notify::const_new();

/// The jobs' list changed by a sync: the next time is looked at now.
pub(crate) fn again() {
    NOW.notify_one();
}

/// Starts the timer, for as long as the app runs.
pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { run(app).await });
}

async fn run(app: AppHandle) {
    if let Ok(dir) = crate::config_dir(&app) {
        hold_app_lock(&dir);
    }
    loop {
        if let Ok(dir) = crate::config_dir(&app) {
            let roots = {
                let dir = dir.clone();
                tauri::async_runtime::spawn_blocking(move || crate::pod::on_private_pod(&dir)).await.unwrap_or_default()
            };
            let now = Local::now().naive_local();
            post_reminders(&app, &roots, now).await;
            let woken = read_woken(&dir);
            if todayd_core::wake::next_due(&roots, woken).is_some_and(|at| at <= now) {
                wake(&app, &dir, &roots).await;
                write_woken(&dir, now);
                continue;
            }
            keep_timer(&dir, todayd_core::wake::next_due(&roots, woken));
        }
        tokio::select! {
            () = tokio::time::sleep(LOOK_EVERY) => {}
            () = NOW.notified() => {}
        }
    }
}

/// Writes on today the reminders that just came due in the journals here
/// on the private pod, asleep at most times (app-driven jobs, WAKE-7):
/// the page takes the entry in as after a sync, and the sync takes it to
/// the pod, which writes it no more.
async fn post_reminders(app: &AppHandle, roots: &[PathBuf], now: NaiveDateTime) {
    for root in roots {
        let written = {
            let root = root.clone();
            tauri::async_runtime::spawn_blocking(move || todayd_core::remind::post_just_due(&root, now)).await
        };
        let written = match written {
            Ok(Ok(written)) => written,
            Ok(Err(e)) => {
                eprintln!("todayd: no reminders written in {}: {}", root.display(), e.message);
                continue;
            }
            Err(_) => continue,
        };
        if written.is_empty() {
            continue;
        }
        if crate::pod::is_open(app, root) {
            use tauri::Emitter;
            let _ = app.emit("written-here", &written);
        }
        crate::notifications::reconcile(app);
        if let Err(e) = crate::pod::sync_journal(app, root).await {
            eprintln!("todayd: no sync of {} after a reminder: {}", root.display(), e.message);
        }
    }
}

/// Wakes the private pod for the jobs due, then syncs its journals here.
/// A pod out of reach is let be: the job runs late, at the next session.
async fn wake(app: &AppHandle, dir: &Path, roots: &[PathBuf]) {
    match crate::private::wake(dir, WAIT).await {
        Ok(woken) => {
            let (taken, posted) = woken.journals.iter().fold((0, 0), |(t, p), j| (t + j.taken.len(), p + j.posted.len()));
            eprintln!("todayd: woke the private pod for a job: {taken} taken up, {posted} posted{}", if woken.finished { "" } else { ", still running" });
        }
        Err(e) => {
            eprintln!("todayd: could not wake the private pod for a job: {}", e.message);
            return;
        }
    }
    for root in roots {
        if let Err(e) = crate::pod::sync_journal(app, root).await {
            eprintln!("todayd: no sync of {} after a wake: {}", root.display(), e.message);
        }
    }
}

/// The time every job due up to was woken for, by the app or the program.
fn read_woken(dir: &Path) -> Option<NaiveDateTime> {
    let text = fs::read_to_string(dir.join(WOKEN)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    NaiveDateTime::parse_from_str(value["woken"].as_str()?, todayd_core::reminders::TIME).ok()
}

fn write_woken(dir: &Path, at: NaiveDateTime) {
    let json = serde_json::json!({ "woken": at.format(todayd_core::reminders::TIME).to_string() });
    if let Err(e) = todayd_core::journal::atomic_write(&dir.join(WOKEN), json.to_string().as_bytes()) {
        eprintln!("todayd: could not note the wake: {e}");
    }
}

/// Takes the app's lock for as long as it runs: the program with no
/// window, finding it held, leaves the jobs to the app.
fn hold_app_lock(dir: &Path) {
    static HELD: std::sync::OnceLock<fs::File> = std::sync::OnceLock::new();
    let _ = fs::create_dir_all(dir);
    match fs::File::create(dir.join(APP_LOCK)) {
        Ok(file) if file.try_lock().is_ok() => {
            let _ = HELD.set(file);
        }
        _ => eprintln!("todayd: another instance holds {APP_LOCK}"),
    }
}

/// Whether the app runs: its lock is held.
fn app_runs(dir: &Path) -> bool {
    fs::File::create(dir.join(APP_LOCK)).is_ok_and(|file| file.try_lock().is_err())
}

/// The setting: the system's timer wakes the pod with the app closed.
pub(crate) fn wake_closed(dir: &Path) -> bool {
    crate::prefs::read(dir).wake_closed
}

/// The system's timer set to `next`, or taken away with no job to come or
/// the setting off.
fn keep_timer(dir: &Path, next: Option<NaiveDateTime>) {
    let next = next.filter(|_| wake_closed(dir));
    if let Err(e) = timer::keep(next) {
        eprintln!("todayd: could not set the timer for the jobs: {e}");
    }
}

/// The setting changed: the timer follows it now.
pub(crate) fn setting_changed(dir: &Path) {
    let roots = crate::pod::on_private_pod(dir);
    keep_timer(dir, todayd_core::wake::next_due(&roots, read_woken(dir)));
}

/// `todayd --wake`, run by the system's timer with the app closed: wakes
/// the private pod if a job is due, syncs, and sets the timer to the next
/// time. Nothing if the app runs: it does the same.
pub fn once() {
    let Some(dir) = crate::config_dir_without_app() else {
        eprintln!("todayd --wake: no config folder");
        return;
    };
    if app_runs(&dir) {
        return;
    }
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    runtime.block_on(async {
        let roots = crate::pod::on_private_pod(&dir);
        let now = Local::now().naive_local();
        let mut woken = read_woken(&dir);
        if wake_closed(&dir) && todayd_core::wake::next_due(&roots, woken).is_some_and(|at| at <= now) {
            match crate::private::wake(&dir, WAIT).await {
                Ok(found) => {
                    let posted: usize = found.journals.iter().map(|j| j.posted.len()).sum();
                    eprintln!("todayd --wake: woke the private pod: {posted} posted");
                    for root in &roots {
                        if let Err(e) = crate::pod::sync_files(&dir, root).await {
                            eprintln!("todayd --wake: no sync of {}: {}", root.display(), e.message);
                        }
                    }
                }
                Err(e) => eprintln!("todayd --wake: could not wake the private pod: {}", e.message),
            }
            write_woken(&dir, now);
            woken = Some(now);
        }
        keep_timer(&dir, todayd_core::wake::next_due(&roots, woken));
    });
}

/// The system's timer for the next job's time.
#[cfg(target_os = "linux")]
mod timer {
    use std::{fs, io, path::PathBuf, process::Command};

    use chrono::NaiveDateTime;

    const NAME: &str = "todayd-wake";

    /// systemd's user units, `~/.config/systemd/user`.
    fn units() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
        Some(config.join("systemd").join("user"))
    }

    /// The service and the timer that run `exe --wake` at `at`.
    pub(super) fn unit_files(exe: &str, at: NaiveDateTime) -> (String, String) {
        let service = format!(
            "[Unit]\nDescription=todayd: wake the private pod for a job due\n\n[Service]\nType=oneshot\nExecStart=\"{}\" --wake\n",
            exe.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let timer = format!(
            "[Unit]\nDescription=todayd: the next job due on the private pod\n\n[Timer]\nOnCalendar={}\nPersistent=true\nAccuracySec=1s\n\n[Install]\nWantedBy=timers.target\n",
            at.format("%Y-%m-%d %H:%M:00")
        );
        (service, timer)
    }

    fn systemctl(args: &[&str]) -> io::Result<()> {
        let output = Command::new("systemctl").arg("--user").args(args).output()?;
        if output.status.success() { Ok(()) } else { Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned())) }
    }

    /// The timer at `next`, written and started only when it changes; with
    /// none, taken away.
    pub(super) fn keep(next: Option<NaiveDateTime>) -> io::Result<()> {
        let Some(units) = units() else { return Ok(()) };
        let (service_path, timer_path) = (units.join(format!("{NAME}.service")), units.join(format!("{NAME}.timer")));
        let Some(next) = next else {
            if timer_path.exists() {
                let _ = systemctl(&["disable", "--now", &format!("{NAME}.timer")]);
                let _ = fs::remove_file(&timer_path);
                let _ = fs::remove_file(&service_path);
                systemctl(&["daemon-reload"])?;
            }
            return Ok(());
        };
        let exe = std::env::current_exe()?;
        let (service, timer) = unit_files(&exe.to_string_lossy(), next);
        if fs::read_to_string(&service_path).ok().as_deref() == Some(&service) && fs::read_to_string(&timer_path).ok().as_deref() == Some(&timer) {
            return Ok(());
        }
        fs::create_dir_all(&units)?;
        fs::write(&service_path, service)?;
        fs::write(&timer_path, timer)?;
        systemctl(&["daemon-reload"])?;
        systemctl(&["enable", &format!("{NAME}.timer")])?;
        systemctl(&["restart", &format!("{NAME}.timer")])
    }
}

/// The system's timer on a Mac: a launchd agent of mine,
/// `~/Library/LaunchAgents/dev.todayd.app.wake.plist`, which runs
/// `todayd --wake` at the next job's time (the month, day, hour and
/// minute: launchd has no year), at once if the Mac slept through it, and
/// at each login (`RunAtLoad`), which is how a time passed with the Mac off
/// is found, where systemd has `Persistent`.
///
/// launchd reads an agent's file only when it is loaded, and unloading an
/// agent ends the program it is running. The program can't then load its
/// own agent again with a new time, so there are two names taken in turn:
/// the new time is loaded under the name not running, and the old one
/// unloaded last (`plan`). An agent's file names itself to its program
/// (`LABEL_ENV`).
#[cfg(target_os = "macos")]
mod timer {
    use std::{fs, io, path::PathBuf, process::Command};

    use chrono::{Datelike, NaiveDateTime, Timelike};

    pub(super) const LABELS: [&str; 2] = ["dev.todayd.app.wake", "dev.todayd.app.wake-2"];
    /// The agent this program was started by, if any.
    const LABEL_ENV: &str = "TODAYD_WAKE_LABEL";

    /// My own agents, `~/Library/LaunchAgents`.
    fn agents() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("HOME")?).join("Library").join("LaunchAgents"))
    }

    fn xml(text: &str) -> String {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    /// The agent `label` that runs `exe --wake` at `at`.
    pub(super) fn agent_file(label: &str, exe: &str, at: NaiveDateTime) -> String {
        format!(
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
                "<plist version=\"1.0\">\n<dict>\n",
                "\t<key>Label</key>\n\t<string>{label}</string>\n",
                "\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{exe}</string>\n\t\t<string>--wake</string>\n\t</array>\n",
                "\t<key>EnvironmentVariables</key>\n\t<dict>\n\t\t<key>{env}</key>\n\t\t<string>{label}</string>\n\t</dict>\n",
                "\t<key>StartCalendarInterval</key>\n\t<dict>\n",
                "\t\t<key>Month</key>\n\t\t<integer>{month}</integer>\n\t\t<key>Day</key>\n\t\t<integer>{day}</integer>\n",
                "\t\t<key>Hour</key>\n\t\t<integer>{hour}</integer>\n\t\t<key>Minute</key>\n\t\t<integer>{minute}</integer>\n\t</dict>\n",
                "\t<key>RunAtLoad</key>\n\t<true/>\n",
                "\t<key>ProcessType</key>\n\t<string>Background</string>\n",
                "</dict>\n</plist>\n",
            ),
            label = xml(label),
            exe = xml(exe),
            env = LABEL_ENV,
            month = at.month(),
            day = at.day(),
            hour = at.hour(),
            minute = at.minute(),
        )
    }

    /// What to do to have the one agent wanted: which name to write and
    /// load, and which to unload and delete after, the running one last.
    #[derive(Debug, PartialEq)]
    pub(super) struct Plan {
        pub write: Option<usize>,
        pub remove: Vec<usize>,
    }

    /// `have`: each name's file as it is; `want`: each name's file for the
    /// next time, `None` for no timer; `own`: the name this program was
    /// started by. An agent already as wanted stays, never loaded again.
    pub(super) fn plan(have: &[Option<String>; 2], want: Option<&[String; 2]>, own: Option<usize>) -> Plan {
        let is = |i: usize| want.is_some_and(|want| have[i].as_deref() == Some(want[i].as_str()));
        // The one that stays or is written.
        let (keep, write) = match want {
            None => (None, None),
            Some(_) => match own.filter(|&i| is(i)).or_else(|| (0..2).find(|&i| is(i))) {
                Some(kept) => (Some(kept), None),
                None => {
                    let new = match own {
                        Some(own) => 1 - own,
                        None => (0..2).find(|&i| have[i].is_none()).unwrap_or(0),
                    };
                    (Some(new), Some(new))
                }
            },
        };
        let mut remove: Vec<usize> = (0..2).filter(|&i| have[i].is_some() && Some(i) != keep).collect();
        remove.sort_by_key(|&i| Some(i) == own);
        Plan { write, remove }
    }

    unsafe extern "C" {
        safe fn getuid() -> u32;
    }

    fn launchctl(args: &[&str]) -> io::Result<()> {
        let output = Command::new("launchctl").args(args).output()?;
        if output.status.success() { Ok(()) } else { Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned())) }
    }

    /// The agent at `next`, written and loaded only when it changes; with
    /// none, taken away.
    pub(super) fn keep(next: Option<NaiveDateTime>) -> io::Result<()> {
        let Some(agents) = agents() else { return Ok(()) };
        let path = |i: usize| agents.join(format!("{}.plist", LABELS[i]));
        let have = [fs::read_to_string(path(0)).ok(), fs::read_to_string(path(1)).ok()];
        let want = match next {
            Some(next) => {
                let exe = std::env::current_exe()?;
                let exe = exe.to_string_lossy();
                Some([agent_file(LABELS[0], &exe, next), agent_file(LABELS[1], &exe, next)])
            }
            None => None,
        };
        let own = std::env::var(LABEL_ENV).ok().and_then(|label| LABELS.iter().position(|l| *l == label));
        let plan = plan(&have, want.as_ref(), own);
        let domain = format!("gui/{}", getuid());
        if let (Some(new), Some(want)) = (plan.write, &want) {
            fs::create_dir_all(&agents)?;
            // One left loaded under this name by a file since deleted.
            let _ = launchctl(&["bootout", &format!("{domain}/{}", LABELS[new])]);
            fs::write(path(new), &want[new])?;
            launchctl(&["bootstrap", &domain, &path(new).to_string_lossy()])?;
        }
        // Its file first: unloading the agent this program runs under ends it here.
        for old in plan.remove {
            let _ = fs::remove_file(path(old));
            let _ = launchctl(&["bootout", &format!("{domain}/{}", LABELS[old])]);
        }
        Ok(())
    }
}

/// No timer of the system's here yet: Windows (the Task Scheduler) comes
/// with its build.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod timer {
    pub(super) fn keep(_next: Option<chrono::NaiveDateTime>) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_woken_for_is_kept_for_the_app_and_its_program() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_woken(dir.path()), None);
        let at = NaiveDateTime::parse_from_str("2026-11-21 09:00", todayd_core::reminders::TIME).unwrap();
        write_woken(dir.path(), at);
        assert_eq!(read_woken(dir.path()), Some(at));
    }

    #[test]
    fn the_program_leaves_the_jobs_to_the_app_while_it_runs() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!app_runs(dir.path()));
        let held = fs::File::create(dir.path().join(APP_LOCK)).unwrap();
        held.try_lock().unwrap();
        assert!(app_runs(dir.path()));
        drop(held);
        assert!(!app_runs(dir.path()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_macs_agent_runs_the_program_at_the_next_jobs_time() {
        let at = NaiveDateTime::parse_from_str("2026-11-22 07:30", todayd_core::reminders::TIME).unwrap();
        let agent = timer::agent_file(timer::LABELS[0], "/Applications/To & day.app/Contents/MacOS/todayd", at);
        assert!(agent.contains("<string>/Applications/To &amp; day.app/Contents/MacOS/todayd</string>\n\t\t<string>--wake</string>"), "{agent}");
        assert!(agent.contains("<key>Month</key>\n\t\t<integer>11</integer>\n\t\t<key>Day</key>\n\t\t<integer>22</integer>\n\t\t<key>Hour</key>\n\t\t<integer>7</integer>\n\t\t<key>Minute</key>\n\t\t<integer>30</integer>"), "{agent}");
        assert!(agent.contains("<key>RunAtLoad</key>\n\t<true/>") && agent.contains("<key>TODAYD_WAKE_LABEL</key>\n\t\t<string>dev.todayd.app.wake</string>"), "{agent}");
        // The Mac's own reader takes it.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("agent.plist");
        fs::write(&file, &agent).unwrap();
        let lint = std::process::Command::new("plutil").arg("-lint").arg(&file).output().unwrap();
        assert!(lint.status.success(), "{}", String::from_utf8_lossy(&lint.stdout));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_macs_agents_take_turns_so_the_program_never_unloads_itself_first() {
        use timer::{Plan, plan};
        let at = |time: &str| NaiveDateTime::parse_from_str(time, todayd_core::reminders::TIME).unwrap();
        let files = |time: &str| [timer::agent_file(timer::LABELS[0], "/todayd", at(time)), timer::agent_file(timer::LABELS[1], "/todayd", at(time))];
        let (seven, nine) = (files("2026-11-22 07:30"), files("2026-11-22 09:00"));
        let (first, second) = (|f: &[String; 2]| [Some(f[0].clone()), None], |f: &[String; 2]| [None, Some(f[1].clone())]);
        // The app, with none yet: the first name.
        assert_eq!(plan(&[None, None], Some(&seven), None), Plan { write: Some(0), remove: vec![] });
        // As wanted already: nothing, by the app or by the program it runs.
        assert_eq!(plan(&first(&seven), Some(&seven), None), Plan { write: None, remove: vec![] });
        assert_eq!(plan(&first(&seven), Some(&seven), Some(0)), Plan { write: None, remove: vec![] });
        // The program under the first name, the time moved: the second is loaded, then its own unloaded.
        assert_eq!(plan(&first(&seven), Some(&nine), Some(0)), Plan { write: Some(1), remove: vec![0] });
        assert_eq!(plan(&second(&nine), Some(&seven), Some(1)), Plan { write: Some(0), remove: vec![1] });
        // The app, the time moved: the free name, then the old one.
        assert_eq!(plan(&first(&seven), Some(&nine), None), Plan { write: Some(1), remove: vec![0] });
        // The new one, started as it was loaded, finds the old still there: it stays and the old goes.
        assert_eq!(plan(&[Some(seven[0].clone()), Some(nine[1].clone())], Some(&nine), Some(1)), Plan { write: None, remove: vec![0] });
        // Both there and neither right, by the program: the other name written, its own last.
        assert_eq!(plan(&[Some(seven[0].clone()), Some(seven[1].clone())], Some(&nine), Some(1)), Plan { write: Some(0), remove: vec![1] });
        // No job to come, or the setting off: all go, the program's own last.
        assert_eq!(plan(&[Some(seven[0].clone()), Some(seven[1].clone())], None, Some(0)), Plan { write: None, remove: vec![1, 0] });
        assert_eq!(plan(&[None, None], None, None), Plan { write: None, remove: vec![] });
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_timer_runs_the_program_at_the_next_jobs_time() {
        let at = NaiveDateTime::parse_from_str("2026-11-22 07:30", todayd_core::reminders::TIME).unwrap();
        let (service, timer) = timer::unit_files("/home/me/My Apps/todayd", at);
        assert!(service.contains("ExecStart=\"/home/me/My Apps/todayd\" --wake\n") && service.contains("Type=oneshot"), "{service}");
        assert!(timer.contains("OnCalendar=2026-11-22 07:30:00\nPersistent=true\n"), "{timer}");
    }
}

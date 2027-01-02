#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "ios")]
mod scan;
mod arrivals;
mod links;
mod local;
mod meaning;
#[cfg(desktop)]
mod menu;
mod notifications;
mod share;
mod pod;
mod posts;
mod prefs;
mod private;
mod runtime;
mod search;
#[cfg(desktop)]
mod spelling;
mod update;
#[cfg(desktop)]
mod wake;
mod weather;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use todayd_core::{
    attachments, daylinks,
    journal::{self, Day, Error, Journal, FileText, Result},
    merge,
    tools,
    reminders,
    runner::{self, Runner},
    settings, template,
};

const DEFAULT_JOURNAL_NAME: &str = "My Journal";
/// The folder in the home folder where the app makes journals.
const JOURNALS_FOLDER: &str = "Journals";

#[derive(Default)]
pub(crate) struct AppState {
    journal: Mutex<Option<Journal>>,
}

impl AppState {
    pub(crate) fn journal(&self) -> Result<Journal> {
        self.journal
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| Error::new("no_journal", "No folder is open"))
    }
}

#[derive(Serialize)]
pub(crate) struct JournalInfo {
    root: String,
    name: String,
    days: Vec<Day>,
}

/// A day as shown in the editor: its header text plus the file's content.
#[derive(Serialize)]
struct OpenedDay {
    title: String,
    file: FileText,
    /// Today's tool sections that have nothing to refresh from; empty on
    /// other days.
    no_refresh: Vec<String>,
    /// What an emptied section starts again with, by section id: the active
    /// template's text for it (`- [ ] ` in the starter), without its last
    /// line breaks. A section the template gives no text isn't in it.
    starts: BTreeMap<String, String>,
    /// Today is still being made (`pod::day_coming`): the file is as it is
    /// until then, and `day-made` says when.
    coming: bool,
}

/// The active template's starting text by section id (`OpenedDay::starts`);
/// none without a template, or with one that can't be read.
fn section_starts(journal: &Journal) -> BTreeMap<String, String> {
    let Some(name) = settings::read(journal.root()).template else {
        return BTreeMap::new();
    };
    let Ok(template) = template::load(journal.root(), &name) else {
        return BTreeMap::new();
    };
    let mut starts = BTreeMap::new();
    for section in template.sections {
        let text = section.body.trim_end_matches(['\n', '\r']);
        if !text.trim().is_empty() {
            // The first section with an id is the template's, as on a day.
            starts.entry(section.fields.id).or_insert_with(|| text.to_owned());
        }
    }
    starts
}

/// Whether the page draws in Korean: it says so once as it starts (`set_language`, from main.tsx, before the app is drawn), since "the
/// same as the computer" is settled there. What Rust words for the page, a day's title, goes by it; English until told.
static KOREAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn language() -> &'static str {
    if KOREAN.load(std::sync::atomic::Ordering::Relaxed) { "ko" } else { "en" }
}

#[tauri::command]
fn set_language(language: &str) {
    KOREAN.store(language == "ko", std::sync::atomic::Ordering::Relaxed);
}

fn opened_day(journal: &Journal, runner: &Runner, date: &str, file: FileText) -> Result<OpenedDay> {
    let today = journal::today(settings::read(journal.root()).day_start);
    Ok(OpenedDay {
        title: journal::day_title(date, &today, language())?,
        no_refresh: if date == today { runner.no_refresh(journal, date, &file.content) } else { Vec::new() },
        starts: section_starts(journal),
        coming: false,
        file,
    })
}

/// The day list's rows (`Journal::days_listed`), as the journal's settings have them: with its day summaries hidden
/// (`day_summaries` off), no day carries its two words or its summary, and each says itself in counts, in the page's language.
fn listed_days(journal: &Journal, latest: usize, months: &[String]) -> Result<Vec<Day>> {
    let settings = settings::read(journal.root());
    let mut days = journal.days_listed(&journal::today(settings.day_start), latest, months)?;
    if !settings.day_summaries {
        journal.without_summaries(&mut days, language());
    }
    Ok(days)
}

pub(crate) fn open_journal(app: &AppHandle, state: &AppState, path: &Path) -> Result<JournalInfo> {
    let journal = Journal::open(path)?;
    let info = JournalInfo {
        root: journal.root().to_string_lossy().into_owned(),
        name: display_name(&journal),
        // Read: the days the list shows as it opens (`list_days`).
        days: listed_days(&journal, days_shown(app), &[])?,
    };
    remember_journal(app, journal.root());
    // A journal is opened twice at once on start (React runs effects twice
    // in development); two writes of the list would share a temp file.
    static NOTING: Mutex<()> = Mutex::new(());
    if let Ok(dir) = config_dir(app) {
        pod::settle(&dir, journal.root());
    }
    if let Ok(dir) = config_dir(app)
        && let Err(e) = {
            let _noting = NOTING.lock().unwrap();
            todayd_core::registry::opened(&dir, journal.root())
        }
    {
        eprintln!("todayd: could not note the journal in the list of journals: {e}");
    }
    if let (Ok(dir), Some(me)) = (config_dir(app), settings::identity(journal.root()))
        && let Err(e) = arrivals::done(&dir, &me.id)
    {
        eprintln!("todayd: could not note that a journal brought here was opened: {}", e.message);
    }
    // Runs write into their own journal's files; a new journal starts clean.
    let runner = app.state::<Runner>();
    runner.stop_all();
    runner.set_open_day(None);
    search::open(app, journal.root());
    *state.journal.lock().unwrap() = Some(journal);
    // Search by meaning on this computer is for a local journal only: started for one, stopped for a pod's.
    meaning::look(app);
    // And a local journal's past days given their subtitles by the program picked here.
    local::look_subtitles();
    Ok(info)
}

/// Closes the open journal (it was forgotten): runs stop, and the app
/// starts at the first-start screen next time.
pub(crate) fn close_journal(app: &AppHandle, state: &AppState) {
    let runner = app.state::<Runner>();
    runner.stop_all();
    runner.set_open_day(None);
    search::close(app);
    *state.journal.lock().unwrap() = None;
    meaning::look(app);
    if let Ok(dir) = app.path().app_config_dir() {
        let _ = prefs::set_value(&dir, "last_journal", serde_json::Value::Null);
    }
}

/// The last opened journal is kept in `~/.config/dev.todayd.app/state.json`,
/// with this computer's preferences (prefs.rs). Failing to persist it only
/// costs a re-pick on next launch, so errors are ignored.
pub(crate) fn remember_journal(app: &AppHandle, root: &Path) {
    let Ok(dir) = app.path().app_config_dir() else {
        return;
    };
    let _ = prefs::set_value(&dir, "last_journal", serde_json::json!(root));
}

/// The key in `state.json` of where the journals' folder was at the last start.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
const HOME_WAS: &str = "journals_home";

/// iOS may give an updated app's storage a new path, and the journals'
/// paths kept from before would all look gone: what is kept in `dir`
/// follows the journals' folder to `home`, once per move. Called at the
/// start, before anything reads a journal's path.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn follow_home(dir: &Path, home: &Path) -> Result<()> {
    // Made at the first start, before any journal: a journal made in that
    // run must be found after an update that comes before a second one
    // (found in the simulator, 2026-12-25), and only a folder that is there
    // has a real path, as the journals' own are kept (`Journal::open`).
    std::fs::create_dir_all(home)?;
    let home = &std::fs::canonicalize(home)?;
    let was = prefs::value(dir, HOME_WAS).and_then(|v| v.as_str().map(PathBuf::from));
    if was.as_ref() == Some(home) {
        return Ok(());
    }
    if let Some(was) = was {
        todayd_core::registry::follow_home(dir, &was, home)?;
        let last = prefs::value(dir, "last_journal").and_then(|v| todayd_core::registry::rehomed(v.as_str()?, &was, home));
        if let Some(last) = last {
            prefs::set_value(dir, "last_journal", serde_json::json!(last))?;
        }
    }
    // Last: until it is written, a failed move is tried again.
    prefs::set_value(dir, HOME_WAS, serde_json::json!(home))
}

pub(crate) fn last_journal(app: &AppHandle) -> Option<String> {
    let dir = app.path().app_config_dir().ok()?;
    Some(prefs::value(&dir, "last_journal")?.as_str()?.to_owned())
}

pub(crate) fn config_dir(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_config_dir()
        .map_err(|e| Error::new("io", format!("No config folder: {e}")))
}

/// The page's background (`#rrggbb`) and the app's theme, for what the
/// system draws around the page on an iPhone (ios.rs). Android's activity
/// is told by the page itself (`TodaydBars`), and a computer draws none.
#[tauri::command]
fn set_bars(window: tauri::WebviewWindow, color: &str, theme: &str) -> Result<()> {
    let color = rgb(color).ok_or_else(|| Error::new("invalid", "Not a colour"))?;
    let dark = match theme {
        "dark" => Some(true),
        "light" => Some(false),
        _ => None,
    };
    #[cfg(target_os = "ios")]
    window.with_webview(move |webview| ios::paint(&webview, color, dark)).map_err(|e| Error::new("io", e.to_string()))?;
    #[cfg(not(target_os = "ios"))]
    let _ = (window, color, dark);
    Ok(())
}

/// The colour of the room under the page by an iPhone's home bar, and beside it, while what
/// shows there isn't in the app's background colour; none gives it back.
#[tauri::command]
fn set_foot(window: tauri::WebviewWindow, color: Option<&str>) -> Result<()> {
    let color = color.map(|color| rgb(color).ok_or_else(|| Error::new("invalid", "Not a colour"))).transpose()?;
    #[cfg(target_os = "ios")]
    window.with_webview(move |webview| ios::paint_foot(&webview, color)).map_err(|e| Error::new("io", e.to_string()))?;
    #[cfg(not(target_os = "ios"))]
    let _ = (window, color);
    Ok(())
}

/// The parts of a colour written `#rrggbb`.
fn rgb(color: &str) -> Option<(u8, u8, u8)> {
    let hex = color.strip_prefix('#').filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some((part(0)?, part(2)?, part(4)?))
}

/// This computer's preferences (text size, theme); defaults if none are saved.
#[tauri::command(async)]
fn get_prefs(app: AppHandle) -> Result<prefs::Prefs> {
    Ok(prefs::read(&config_dir(&app)?))
}

/// Changes one preference; resolves with all of them as they now are.
#[tauri::command(async)]
fn set_pref(app: AppHandle, key: &str, value: serde_json::Value) -> Result<prefs::Prefs> {
    let dir = config_dir(&app)?;
    let prefs = prefs::set(&dir, key, value)?;
    #[cfg(desktop)]
    if key == prefs::WAKE_CLOSED {
        wake::setting_changed(&dir);
    }
    #[cfg(desktop)]
    if key == prefs::THEME {
        system_theme(&app, &prefs.theme);
    }
    Ok(prefs)
}

/// What the system draws for the page follows the theme chosen: a `<select>`'s list is the
/// system's, not the page's, and under a dark desktop a light page had a dark list (2026-12-25).
/// "system" gives it back to the desktop.
#[cfg(all(desktop, not(target_os = "linux")))]
fn system_theme(app: &AppHandle, theme: &str) {
    let theme = match theme {
        "dark" => Some(tauri::Theme::Dark),
        "light" => Some(tauri::Theme::Light),
        _ => None,
    };
    for window in app.webview_windows().values() {
        let _ = window.set_theme(theme);
    }
}

/// On Linux the list is GTK's, drawn in this program's GTK theme. Tauri's `set_theme` only sets
/// GTK's wish for a dark variant, which does nothing where the desktop names a dark theme outright
/// ("Adwaita-dark"), and for "system" it clears the wish whatever the desktop had. So the theme's
/// name is set here: for light the desktop's without its `-dark`, for dark the desktop's with the
/// wish for dark, for "system" both as the desktop had them. This program's settings only.
#[cfg(target_os = "linux")]
fn system_theme(app: &AppHandle, theme: &str) {
    let theme = theme.to_string();
    let _ = app.run_on_main_thread(move || {
        use gtk::{prelude::GtkSettingsExt, Settings};
        static DESKTOP: std::sync::OnceLock<(Option<String>, bool)> = std::sync::OnceLock::new();
        let Some(settings) = Settings::default() else { return };
        let (name, dark) = DESKTOP.get_or_init(|| (settings.gtk_theme_name().map(|n| n.to_string()), settings.is_gtk_application_prefer_dark_theme()));
        let Some(name) = name else { return };
        let (name, dark) = gtk_theme(name, *dark, &theme);
        settings.set_gtk_theme_name(Some(&name));
        settings.set_gtk_application_prefer_dark_theme(dark);
    });
}

/// The GTK theme's name and its wish for dark, for the desktop's own and the theme chosen.
#[cfg(target_os = "linux")]
fn gtk_theme(desktop: &str, desktop_dark: bool, theme: &str) -> (String, bool) {
    match theme {
        "light" => (desktop.strip_suffix("-dark").or_else(|| desktop.strip_suffix(":dark")).unwrap_or(desktop).to_string(), false),
        "dark" => (desktop.to_string(), true),
        _ => (desktop.to_string(), desktop_dark),
    }
}

/// The app's config folder with no app running (`todayd --wake`): as
/// Tauri makes it, the system's config folder and the app's identifier.
#[cfg(desktop)]
pub(crate) fn config_dir_without_app() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")));
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library").join("Application Support"));
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    Some(base?.join(IDENTIFIER))
}

/// The app's identifier (`tauri.conf.json`), which names its config folder.
#[cfg(desktop)]
const IDENTIFIER: &str = "dev.todayd.app";

/// `todayd --wake`: the system's timer wakes the private pod for a job due
/// with the app closed (app-driven jobs, WAKE-6), and nothing else.
#[cfg(desktop)]
pub fn wake_once() {
    wake::once();
}

/// `todayd --update`: installs a newer release if there is one, with no window (update.rs). False if it could not.
#[cfg(desktop)]
pub fn update_once() -> bool {
    update::once(context())
}

/// The app's config and page, built in once: the app's run and `--update` both take it.
fn context() -> tauri::Context {
    tauri::generate_context!()
}

/// Settings for the tools the active template names, drawn from what
/// each tool declares (tools/config.rs). Secrets are only counted.
#[tauri::command(async)]
fn tool_settings(app: AppHandle, state: State<AppState>) -> Result<Vec<tools::config::Group>> {
    let root = state.journal()?.root().to_owned();
    Ok(tools::config::groups(&root, &secrets_dir(&app, &root)?))
}

/// The folder of the journal at `root`'s tool secrets: per journal, as
/// several journals may sync at once, each with its pod's secrets.
fn secrets_dir(app: &AppHandle, root: &Path) -> Result<PathBuf> {
    Ok(todayd_core::registry::secrets_dir(&config_dir(app)?, root))
}

/// Changes one tool setting (`null` removes it) and resolves with the
/// tool settings as they now are. Refused with `kind: "invalid"` and a
/// message when the value doesn't fit.
#[tauri::command(async)]
fn set_tool_setting(
    app: AppHandle,
    state: State<AppState>,
    tool: &str,
    key: &str,
    value: serde_json::Value,
) -> Result<Vec<tools::config::Group>> {
    let root = state.journal()?.root().to_owned();
    let dir = secrets_dir(&app, &root)?;
    tools::config::set(&root, &dir, tool, key, value)?;
    let name = tools::secret_key(tool, key);
    if tools::config::secret_keys().iter().any(|(k, _)| *k == name) {
        pod::secret_saved(&app, &root, &name);
    }
    Ok(tools::config::groups(&root, &dir))
}

// Commands are the functions the webview can call. `(async)` runs them on a
// worker thread instead of the main (UI) thread, so slow disks can't freeze
// the window.

/// A phone has no folders to pick: its journals are in the app's own storage.
#[cfg(mobile)]
#[tauri::command(async)]
fn pick_journal() -> Option<JournalInfo> {
    None
}

/// Import a folder… (pods-and-journals, PJ-6): shows the native folder
/// picker, and the folder chosen becomes a journal of this device: given
/// an id and a name (its folder's) if it has none, then opened. A second
/// folder of a journal this device has is refused: one folder per journal.
/// `None` means the user cancelled.
#[cfg(desktop)]
#[tauri::command(async)]
fn pick_journal(app: AppHandle, state: State<AppState>) -> Result<Option<JournalInfo>> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Import a folder")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| Error::new("invalid", e.to_string()))?;
    import_folder(&config_dir(&app)?, &path)?;
    open_journal(&app, &state, &path).map(Some)
}

/// Makes the folder at `path` a journal this device can list (`pick_journal`).
fn import_folder(dir: &Path, path: &Path) -> Result<()> {
    if !path.is_dir() {
        return Err(Error::new("not_found", format!("{} isn't a folder", path.display())));
    }
    match settings::identity(path) {
        Some(identity) => {
            let other = todayd_core::registry::list(dir)
                .into_iter()
                .filter(|known| known.id.as_deref() == Some(identity.id.as_str()))
                .map(|known| PathBuf::from(known.path))
                .find(|other| other.as_path() != path && other.is_dir() && settings::identity(other).is_some_and(|i| i.id == identity.id));
            if let Some(other) = other {
                return Err(Error::new("copy", format!("This folder is a copy of {}, which is here already at {}: open that one", identity.name, other.display())));
            }
        }
        None => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let name = settings::check_name(&name).unwrap_or_else(|_| "Imported".into());
            settings::set_identity(path, &settings::Identity { id: settings::new_id()?, name })?;
        }
    }
    Ok(())
}

/// Reopens the journal from the previous session, if it still exists.
#[tauri::command(async)]
fn restore_journal(app: AppHandle, state: State<AppState>) -> Option<JournalInfo> {
    let path = last_journal(&app)?;
    open_journal(&app, &state, Path::new(&path)).ok()
}

/// The journal's name (`.todayd.json`, shared by every device), or its
/// folder's when it has none.
fn display_name(journal: &Journal) -> String {
    settings::read(journal.root()).name.unwrap_or_else(|| journal.name())
}

/// Where the app makes journal folders: `Journals` in the home folder.
pub(crate) fn journals_home(app: &AppHandle) -> Result<PathBuf> {
    // On a phone, the app's private storage (docs/areas/android.md).
    #[cfg(mobile)]
    let home = app.path().app_data_dir().map_err(|e| Error::new("io", e.to_string()))?;
    #[cfg(desktop)]
    let home = app.path().home_dir().map_err(|e| Error::new("io", e.to_string()))?;
    // Its real path, as a journal's own is kept (`Journal::open`): on
    // Android the app's storage is both /data/user/0/… and /data/data/…,
    // and a folder compared under the other spelling looked like no
    // journal's (settings' cleanup offered to delete the open journal).
    let home = home.join(JOURNALS_FOLDER);
    Ok(std::fs::canonicalize(&home).unwrap_or(home))
}

/// Where the local journals' folders are: `~/Journals/local/` (the
/// developer, 2026-11-20). A pod journal's is in a folder named after its
/// pod beside it (`pod::pod_home`), so the file manager says which is
/// which: the pod's copies come and go with it, a local one is its only
/// copy. The same on a phone, in the app's own storage.
pub(crate) const LOCAL_FOLDER: &str = "local";

pub(crate) fn local_home(app: &AppHandle) -> Result<PathBuf> {
    Ok(journals_home(app)?.join(LOCAL_FOLDER))
}

/// A folder that doesn't exist yet in `parent` for a journal called
/// `name`, a number added if the name is taken.
pub(crate) fn new_journal_folder(parent: &Path, name: &str) -> PathBuf {
    let base = settings::folder_name(name);
    let mut folder = parent.join(&base);
    let mut n = 2;
    while folder.exists() {
        folder = parent.join(format!("{base} {n}"));
        n += 1;
    }
    folder
}

/// The folder offered on first launch for a journal started here.
fn default_journal_path(app: &AppHandle) -> Result<PathBuf> {
    Ok(local_home(app)?.join(DEFAULT_JOURNAL_NAME))
}

/// Where the default journal would go, for the welcome screen to show.
#[tauri::command(async)]
fn default_journal(app: AppHandle) -> Result<String> {
    Ok(default_journal_path(&app)?.to_string_lossy().into_owned())
}

/// Starts a journal here ("Start a journal here"): opens the default
/// journal's folder, creating it if needed, and gives it an id and a name
/// if it has none: it is born on this computer.
#[tauri::command(async)]
fn create_default_journal(app: AppHandle, state: State<AppState>) -> Result<JournalInfo> {
    let path = default_journal_path(&app)?;
    Journal::create(&path)?;
    born_here(&path)?;
    open_journal(&app, &state, &path)
}

/// What someone's first journal gets when it is born: an id and its name,
/// and the starter template as its active one, so the first day opens with
/// Today and This week (beta-first-start.md, Q3: only the daily and the
/// weekly todo list, nothing that spends credits; it was settled and never
/// made, a new journal's days had no sections: the developer, 2026-12-09).
/// A folder that is a journal already (it has an id) is left as it is, and
/// so is a template setting it has.
fn born_here(path: &Path) -> Result<()> {
    if settings::identity(path).is_some() {
        return Ok(());
    }
    settings::set_identity(path, &settings::Identity { id: settings::new_id()?, name: DEFAULT_JOURNAL_NAME.into() })?;
    if settings::read(path).template.is_none() {
        settings::set(path, "template", template::STARTER.into())?;
    }
    Ok(())
}

/// Makes a journal called `name` on this computer ("New journal" in
/// settings): a new folder for it in `~/Journals/`, with an id and the
/// name, listed with the journals. Not opened: the page switches to it
/// (`open_known_journal`) after saving the open day. Its folder.
#[tauri::command(async)]
fn create_journal(app: AppHandle, name: &str) -> Result<String> {
    let name = settings::check_name(name)?;
    let home = local_home(&app)?;
    std::fs::create_dir_all(&home)?;
    let folder = new_journal_folder(&home, &name);
    Journal::create(&folder)?;
    settings::set_identity(&folder, &settings::Identity { id: settings::new_id()?, name })?;
    let root = Journal::open(&folder)?.root().to_owned();
    todayd_core::registry::opened(&config_dir(&app)?, &root)?;
    Ok(root.to_string_lossy().into_owned())
}

/// The open journal's today (`YYYY-MM-DD`, local time, changing at the
/// journal's day start; midnight without a journal). The UI polls this to
/// notice the day ending. The settings file is read on every call, so a hand
/// edit to the day start is picked up too.
#[tauri::command(async)]
fn today(state: State<AppState>) -> String {
    let day_start = state.journal().map_or(0, |j| settings::read(j.root()).day_start);
    journal::today(day_start)
}

/// The journal's days, newest first. Read for their previews are only
/// those the day list shows (`Journal::days_listed`): the `latest` ones the
/// folded list has (the device's `days_shown`, given by the page, which may
/// have just changed it), the months shown in full once unfolded, and
/// `months` (`YYYY-MM`), the folded months opened and the open day's. The
/// rest come by their date alone.
#[tauri::command(async)]
fn list_days(state: State<AppState>, latest: usize, months: Vec<String>) -> Result<Vec<Day>> {
    let journal = state.journal()?;
    listed_days(&journal, latest.min(365), &months)
}

/// How many days this device's folded day list shows (`prefs::Prefs::days_shown`).
fn days_shown(app: &AppHandle) -> usize {
    config_dir(app).map_or(prefs::Prefs::default().days_shown, |dir| prefs::read(&dir).days_shown) as usize
}

/// The reminder lists, with what is open and due in each (REM-1); the
/// default list is made if there is none.
#[tauri::command(async)]
fn reminder_lists(state: State<AppState>) -> Result<Vec<journal::ReminderList>> {
    let journal = state.journal()?;
    let mut lists = journal.reminder_lists(chrono::Local::now().naive_local())?;
    // The agent's jobs after my lists, once there is one (agent jobs epic, JOB-1).
    lists.extend(journal.job_list());
    Ok(lists)
}

#[tauri::command(async)]
fn read_list(state: State<AppState>, name: &str) -> Result<FileText> {
    state.journal()?.read_list(name)
}

#[tauri::command(async)]
fn write_list(app: AppHandle, state: State<AppState>, name: &str, content: &str, seen_mtime: Option<u64>, force: bool) -> Result<Option<u64>> {
    let written = state.journal()?.write_list(name, content, seen_mtime, force)?;
    notifications::reconcile(&app);
    Ok(written)
}

/// The agent's memory file `name` (docs/epics/done/memories.md, MEM-4), opened
/// where a day would be.
#[tauri::command(async)]
fn read_memory(state: State<AppState>, name: &str) -> Result<FileText> {
    if let Some(week) = name.strip_prefix(PLAN_FILE) {
        return state.journal()?.read_plan(week);
    }
    match name.strip_prefix(SKILL_FILE) {
        Some(skill) => state.journal()?.read_skill(skill),
        None => state.journal()?.read_memory(name),
    }
}

#[tauri::command(async)]
fn write_memory(state: State<AppState>, name: &str, content: &str, seen_mtime: Option<u64>, force: bool) -> Result<Option<u64>> {
    if let Some(week) = name.strip_prefix(PLAN_FILE) {
        return state.journal()?.write_plan(week, content, seen_mtime, force);
    }
    match name.strip_prefix(SKILL_FILE) {
        Some(skill) => state.journal()?.write_skill(skill, content, seen_mtime, force),
        None => state.journal()?.write_memory(name, content, seen_mtime, force),
    }
}

/// How full the agent's memory file `name` is with `content`, for the line
/// its page shows when it is nearly full or over; nothing for a file with
/// no limit (Facts) or a skill.
#[tauri::command]
fn memory_room(name: &str, content: &str) -> Option<todayd_core::memory::Room> {
    todayd_core::memory::all().find(|f| f.name == name).and_then(|f| todayd_core::memory::room(f, content))
}

/// A skill open where a memory file would be, in the same way (plain
/// markdown in place of the day): the page names it `skill:<name>`
/// (`skillFile` in `src/memory.ts`), and the memory commands read and
/// write its file in `skills/`.
const SKILL_FILE: &str = "skill:";

/// A week's plan open where a memory file would be (docs/areas/plan.md),
/// in the same way: the page names it `plan:<the week's first day>`
/// (`planFile` in `src/plan.ts`), and the memory commands read and write
/// its file in `plans/`.
const PLAN_FILE: &str = "plan:";

/// A week, for the plan's page: which it is, and the weeks beside it.
#[derive(Serialize)]
struct PlanWeek {
    /// The week's first day, which names its plan.
    week: String,
    /// "Dec 27 – Jan 2", with the year when it isn't today's.
    title: String,
    /// The first days of the week before and the week after.
    before: String,
    after: String,
    /// The week today is in, by its first day, and today.
    this_week: String,
    today: String,
}

/// The week `date` is in (today's, without one), by the journal's week start.
#[tauri::command(async)]
fn plan_week(state: State<AppState>, date: Option<&str>) -> Result<PlanWeek> {
    let journal = state.journal()?;
    let today = journal::today(settings::read(journal.root()).day_start);
    let week = journal.plan_week(date.unwrap_or(&today))?;
    let first = journal::parse_date(&week)?;
    let step = |days: i64| (first + chrono::Duration::days(days)).format("%Y-%m-%d").to_string();
    let last = first + chrono::Duration::days(6);
    let year = if chrono::Datelike::year(&last) == chrono::Datelike::year(&journal::parse_date(&today)?) { String::new() } else { last.format(", %Y").to_string() };
    Ok(PlanWeek {
        title: format!("{}{year}", todayd_core::plans::title(first)),
        before: step(-7),
        after: step(7),
        this_week: journal.plan_week(&today)?,
        today,
        week,
    })
}

/// A skill of the open journal, for settings' list.
#[derive(Serialize)]
struct SkillName {
    name: String,
    title: String,
    /// Mine, a file in `skills/`; otherwise built in.
    mine: bool,
}

/// The skills of the open journal, built in and my own, in the agent's
/// order: what settings lists by name.
#[tauri::command(async)]
fn journal_skills(state: State<AppState>) -> Result<Vec<SkillName>> {
    let journal = state.journal()?;
    let mine = todayd_core::skills::mine(journal.root());
    Ok(todayd_core::skills::all_in(journal.root())
        .into_iter()
        .filter(|s| s.kind == todayd_core::skills::Kind::Skill)
        .map(|s| SkillName { name: s.name.clone(), title: s.title.clone(), mine: mine.iter().any(|m| m.name == s.name) })
        .collect())
}

/// The built-in skill `name`'s text, as shipped with the app; nothing for
/// a skill of mine alone. A skill's page compares my copy with it.
#[tauri::command]
fn built_in_skill(name: &str) -> Option<&'static str> {
    todayd_core::skills::built_in_text(name)
}

/// Takes my copy of the built-in skill `name` out, to the journal's trash:
/// the built-in one is used again (`Journal::use_built_in_skill`).
#[tauri::command(async)]
fn use_built_in_skill(state: State<AppState>, name: &str) -> Result<()> {
    state.journal()?.use_built_in_skill(name)
}

/// Why the text of the skill `name` can't be used by the agent, in
/// words, or nothing: shown over a skill open in the editor.
#[tauri::command]
fn skill_problem(name: &str, content: &str) -> Option<String> {
    todayd_core::skills::problem(name, content)
}

/// The notes, for the Notes tab (topics epic).
#[tauri::command(async)]
fn notes(state: State<AppState>) -> Result<Vec<journal::Note>> {
    state.journal()?.notes()
}

/// The Notes pane's Recent list (epic proposals): the notes by what last
/// changed what they know, each with the logs proposed for it.
#[tauri::command(async)]
fn recent_notes(state: State<AppState>) -> Result<Vec<todayd_core::proposals::Recent>> {
    Ok(state.journal()?.recent_notes())
}

/// The articles kept in the open journal (epic `reader.md`): the ones
/// waiting to be read first, then the ones read.
#[tauri::command(async)]
fn articles(state: State<AppState>) -> Result<Vec<todayd_core::articles::Article>> {
    Ok(state.journal()?.articles())
}

/// The web addresses that have a kept article: each address's key
/// (`articles::key`, which `src/articles.ts` works out the same way) and
/// its article's name. A link to one opens the reader.
#[tauri::command(async)]
fn kept_articles(state: State<AppState>) -> Result<std::collections::BTreeMap<String, String>> {
    Ok(state.journal()?.kept_addresses())
}

/// The kept articles whose page is opened on the web, not the copy
/// (`articles::Meta::web`): their names.
#[tauri::command(async)]
fn web_articles(state: State<AppState>) -> Result<Vec<String>> {
    Ok(state.journal()?.web_articles())
}

/// The pages the pod judged readable while the agent read them, not kept
/// yet (`articles::READABLE`): each address's key. A link to one is marked
/// as an article's, and the page is kept when I open it.
#[tauri::command(async)]
fn readable_pages(state: State<AppState>) -> Result<Vec<String>> {
    Ok(state.journal()?.readable_pages())
}

/// An article, to read.
#[tauri::command(async)]
fn read_article(state: State<AppState>, name: &str) -> Result<todayd_core::articles::Page> {
    let mut page = state.journal()?.read_article(name)?;
    // The day it was published in words, as the app shows dates (formatted here, not in the page).
    if let Some(day) = page.meta.published.as_deref().and_then(|d| todayd_core::journal::parse_date(d).ok()) {
        page.meta.published = Some(day.format("%B %-d, %Y").to_string());
    }
    Ok(page)
}

/// The notes and days that link an article's page, a day by its date in
/// words.
#[tauri::command(async)]
fn article_links(state: State<AppState>, name: &str) -> Result<Vec<todayd_core::links::From>> {
    let journal = state.journal()?;
    let today = journal::today(settings::read(journal.root()).day_start);
    let mut from = journal.article_linked_from(name)?;
    for from in from.iter_mut().filter(|f| f.note().is_none()) {
        if let Ok(title) = todayd_core::journal::day_title(&from.title, &today, language()) {
            from.title = title;
        }
    }
    Ok(from)
}

/// Marks an article read today, or waiting to be read again.
#[tauri::command(async)]
fn set_article_read(state: State<AppState>, name: &str, read: bool) -> Result<()> {
    let today = todayd_core::notes::today();
    state.journal()?.set_article_read(name, read.then_some(today.as_str()))
}

/// Deletes an article: the copy only, its page is still on the web.
#[tauri::command(async)]
fn delete_article(state: State<AppState>, name: &str) -> Result<()> {
    state.journal()?.delete_article(name)
}

/// Whether a web address is never read in the app, by the address alone
/// (`articles::never`): its menu offers no "Read here".
#[tauri::command(async)]
fn never_read_here(link: &str) -> bool {
    todayd_core::articles::never(link)
}

/// A note's Sources and Linked from (epic links, LINK-6), from the open
/// journal's link index; none for a name that isn't a note's.
#[tauri::command(async)]
fn note_links(state: State<AppState>, name: &str) -> Result<todayd_core::links::NoteLinks> {
    if !todayd_core::notes::is_name(name) {
        return Err(Error::new("invalid", "Not a note's name"));
    }
    let journal = state.journal()?;
    let today = journal::today(settings::read(journal.root()).day_start);
    let mut links = journal.links(|l| l.of_note(name));
    // A day by its date in words, as the app shows dates (formatted here, not in the page).
    for from in links.linked_from.iter_mut().filter(|f| f.note().is_none()) {
        if let Ok(title) = todayd_core::journal::day_title(&from.title, &today, language()) {
            from.title = title;
        }
    }
    Ok(links)
}

/// Makes a note by its title (TC-4); its name.
#[tauri::command(async)]
fn create_note(state: State<AppState>, title: &str) -> Result<String> {
    state.journal()?.create_note(title)
}

/// Where this device keeps each note's document as I last saw it (TOP-10):
/// a folder per journal in the app's config folder, so phones and laptops
/// each mark what is new to them.
fn seen_note_path(app: &AppHandle, journal: &Journal, name: &str) -> Result<PathBuf> {
    if !todayd_core::notes::is_name(name) {
        return Err(Error::new("invalid", "Not a note's name"));
    }
    let root = journal.root().to_string_lossy().into_owned();
    let id = settings::read(journal.root()).id.unwrap_or_else(|| format!("{:016x}", root.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))));
    let dir = config_dir(app)?;
    // Once: the folder was "topics-seen" until 2026-11-30. To delete once
    // every device has opened a note on a build with it.
    let (old, new) = (dir.join("topics-seen"), dir.join("notes-seen"));
    if old.is_dir() && !new.exists() {
        let _ = std::fs::rename(&old, &new);
    }
    Ok(new.join(id).join(format!("{name}.md")))
}

/// What changed in note `name`'s document since this device last showed it
/// (`note_seen`): its new or changed paragraphs as 1-based line ranges.
/// Nothing the first time, when there is nothing to compare with.
#[tauri::command(async)]
fn note_changes(app: AppHandle, state: State<AppState>, name: &str) -> Result<Vec<(usize, usize)>> {
    let journal = state.journal()?;
    let now = journal.read_note(name)?.file.content;
    let path = seen_note_path(&app, &journal, name)?;
    match std::fs::read_to_string(&path) {
        Ok(seen) => Ok(todayd_core::notes::changed_lines(&seen, &now)),
        Err(_) => {
            note_seen(app, state, name)?;
            Ok(Vec::new())
        }
    }
}

/// Note `name`'s document as it is now is what this device has shown.
#[tauri::command(async)]
fn note_seen(app: AppHandle, state: State<AppState>, name: &str) -> Result<()> {
    let journal = state.journal()?;
    let now = journal.read_note(name)?.file.content;
    let path = seen_note_path(&app, &journal, name)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    todayd_core::journal::atomic_write(&path, now.as_bytes())?;
    Ok(())
}

/// A note's document without its front matter, and its fields.
#[tauri::command(async)]
fn read_note(state: State<AppState>, name: &str) -> Result<journal::NotePage> {
    state.journal()?.read_note(name)
}

#[tauri::command(async)]
fn write_note(state: State<AppState>, name: &str, content: &str, seen_mtime: Option<u64>, force: bool) -> Result<Option<u64>> {
    state.journal()?.write_note(name, content, seen_mtime, force)
}

/// The entries of `date` in a note, with its name and colour (TOP-2).
#[tauri::command(async)]
fn note_dots(state: State<AppState>, date: &str) -> Result<Vec<journal::NoteDot>> {
    state.journal()?.note_dots(date)
}

/// Puts a day's log in a note's New (TOP-3, "Add to note"); `false` if it is there already.
#[tauri::command(async)]
fn add_to_note(state: State<AppState>, name: &str, label: &str, target: &str) -> Result<bool> {
    state.journal()?.add_to_note(name, label, target)
}

/// Takes a log out of a note (TOP-3): New and the document's links.
#[tauri::command(async)]
fn dismiss_from_note(state: State<AppState>, name: &str, target: &str) -> Result<bool> {
    state.journal()?.dismiss_from_note(name, target)
}

/// Marks a log the last merge left out to merge anyway.
#[tauri::command(async)]
fn force_note_log(state: State<AppState>, name: &str, target: &str) -> Result<bool> {
    state.journal()?.force_note_log(name, target)
}

/// Skips an update to a merged log: out of New, still a source.
#[tauri::command(async)]
fn skip_note_update(state: State<AppState>, name: &str, target: &str) -> Result<bool> {
    state.journal()?.skip_note_update(name, target)
}

/// A note's threads (docs/epics/note-threads.md); empty if it has none yet.
#[tauri::command(async)]
fn read_threads(state: State<AppState>, name: &str) -> Result<FileText> {
    state.journal()?.read_threads(name)
}

#[tauri::command(async)]
fn write_threads(state: State<AppState>, name: &str, content: &str, seen_mtime: Option<u64>, force: bool) -> Result<Option<u64>> {
    state.journal()?.write_threads(name, content, seen_mtime, force)
}

/// The thread of the log at `target` (`2026-11-08.md#12:40`), as messages:
/// what a log waiting in a note's New says, shown on its card. Empty when
/// it is gone from its day.
#[tauri::command(async)]
fn note_log(state: State<AppState>, target: &str) -> Result<Vec<posts::Message>> {
    let Some(link) = daylinks::parse(target) else { return Ok(Vec::new()) };
    let Some(anchor) = link.anchor else { return Ok(Vec::new()) };
    let note = state.journal()?.read_day(&link.date)?;
    Ok(posts::thread(&note.content, &anchor))
}

/// The Notes pane beyond the notes (note indexes): every index with its
/// rows and what waits below it, and Unsorted. A journal from before
/// indexes is converted on the way, once (`Journal::convert_order`).
#[tauri::command(async)]
fn notes_pane(state: State<AppState>) -> Result<todayd_core::indexes::Pane> {
    let journal = state.journal()?;
    journal.convert_order()?;
    journal.pane()
}

/// Makes an index, linked at the end of index `within`; its name.
#[tauri::command(async)]
fn create_index(state: State<AppState>, title: &str, within: &str) -> Result<String> {
    state.journal()?.create_index(title, within)
}

/// Links a note or an index at the end of index `index`, or
/// (`filed` false) takes its link out: whether anything changed.
#[tauri::command(async)]
fn file_in_index(state: State<AppState>, index: &str, name: &str, filed: bool) -> Result<bool> {
    let journal = state.journal()?;
    if filed { journal.file_in_index(index, name) } else { journal.take_out_of_index(index, name) }
}

/// Moves a row of index `index` to place `to` (from 0) among those the pane draws: where it was dropped.
#[tauri::command(async)]
fn move_in_index(state: State<AppState>, index: &str, name: &str, to: usize) -> Result<()> {
    state.journal()?.move_in_index(index, name, to)
}

/// Deletes an index, into the journal's trash: what was only in it shows in Unsorted.
#[tauri::command(async)]
fn delete_index(state: State<AppState>, name: &str) -> Result<()> {
    state.journal()?.delete_index(name)
}

/// Sets a note's description, status or colour.
#[tauri::command(async)]
fn set_note_field(state: State<AppState>, name: &str, key: &str, value: &str) -> Result<()> {
    state.journal()?.set_note_field(name, key, value)
}

/// Deletes an archived note, into the journal's trash (WF-2).
#[tauri::command(async)]
fn delete_note(state: State<AppState>, name: &str) -> Result<()> {
    state.journal()?.delete_note(name)
}

/// A list's reminders as the Reminders view shows them (REM-6): in
/// groups, with their times in words.
#[tauri::command(async)]
fn reminder_rows(app: AppHandle, state: State<AppState>, name: &str) -> Result<Vec<reminders::Row>> {
    let note = state.journal()?.read_list(name)?;
    Ok(reminders::rows(&note.content, chrono::Local::now().naive_local(), twelve_hour(&app)))
}

/// Whether this device shows times on the 12-hour clock (`prefs::Prefs::clock_12`).
pub(crate) fn twelve_hour(app: &AppHandle) -> bool {
    config_dir(app).is_ok_and(|dir| prefs::read(&dir).clock_12)
}

/// The time chip's quick choices now.
#[tauri::command]
fn reminder_times(app: AppHandle) -> Vec<reminders::QuickTime> {
    reminders::quick_times(chrono::Local::now().naive_local(), twelve_hour(&app))
}

/// A time picked on the chip (`YYYY-MM-DD HH:MM`) in the words a row's chip has now.
#[tauri::command]
fn reminder_label(app: AppHandle, when: &str) -> Result<String> {
    Ok(reminders::label(chip_time(Some(when))?, chrono::Local::now().naive_local(), twelve_hour(&app)))
}

/// A time as the chip sends it (`YYYY-MM-DD HH:MM`), or none: tomorrow 9:00.
fn chip_time(when: Option<&str>) -> Result<chrono::NaiveDateTime> {
    match when {
        None => Ok(reminders::default_time(chrono::Local::now().naive_local())),
        Some(t) => chrono::NaiveDateTime::parse_from_str(t, reminders::TIME).map_err(|_| Error::new("invalid", format!("{t} isn't a time"))),
    }
}

/// A reminder of the open journal that came due within the last hour: the
/// desktop's pop-up while the app is in use (notifications epic, NOT-4).
#[derive(Serialize)]
struct JustDue {
    list: String,
    /// `YYYY-MM-DD HH:MM`.
    when: String,
    /// Its time in words (`Today 9:00`).
    label: String,
    text: String,
    /// For a job's answer (JOB-5): the day link to open, at its thread's entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
}

#[tauri::command(async)]
fn reminders_just_due(app: AppHandle, state: State<AppState>) -> Result<Vec<JustDue>> {
    let journal = state.journal()?;
    let now = chrono::Local::now().naive_local();
    let twelve = twelve_hour(&app);
    let mut found = Vec::new();
    for list in journal.reminder_lists(now)?.into_iter().filter(|l| l.due > 0) {
        let text = journal.read_list(&list.name)?.content;
        for r in reminders::just_due(&text, now, chrono::Duration::hours(1)) {
            let Some(t) = r.when else { continue };
            found.push(JustDue { list: list.name.clone(), when: t.format(reminders::TIME).to_string(), label: reminders::label(t, now, twelve), text: r.text, target: None });
        }
    }
    // The agent's answers to its jobs on today not seen yet, posted within
    // the last hour (agent jobs epic, JOB-5).
    let date = journal::today(settings::read(journal.root()).day_start);
    if let Ok(text) = std::fs::read_to_string(journal.root().join(format!("{date}.md"))) {
        for post in todayd_core::requests::new_job_posts(&text) {
            let when = if post.created.len() == 5 { format!("{date} {}", post.created) } else { post.created.clone() };
            let Ok(t) = chrono::NaiveDateTime::parse_from_str(&when, reminders::TIME) else { continue };
            if t > now || now - t > chrono::Duration::hours(1) {
                continue;
            }
            let target = format!("{date}.md#{}", post.entry.replace(' ', "T"));
            found.push(JustDue { list: reminders::JOBS.to_owned(), when, label: reminders::label(t, now, twelve), text: post.text, target: Some(target) });
        }
    }
    found.sort_by(|a, b| a.when.cmp(&b.when));
    Ok(found)
}

/// Adds a reminder from the view's box; the list's rows after.
#[tauri::command(async)]
fn reminder_add(app: AppHandle, state: State<AppState>, name: &str, text: &str, when: Option<&str>, repeat: Option<&str>) -> Result<Vec<reminders::Row>> {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return Err(Error::new("invalid", "Write what to remember"));
    }
    let when = chip_time(when)?;
    let repeat = repeat.map(repeat_of).transpose()?;
    let line = reminders::bullet_repeating(false, when, repeat, &words, None);
    let after = state.journal()?.change_list(name, |t| Some(reminders::place(t, &line)))?;
    notifications::reconcile(&app);
    Ok(reminders::rows(&after, chrono::Local::now().naive_local(), twelve_hour(&app)))
}

/// A repeat as the chip sends it (`every weekday`).
fn repeat_of(words: &str) -> Result<reminders::Repeat> {
    reminders::Repeat::parse(words).ok_or_else(|| Error::new("invalid", format!("{words} isn't a repeat")))
}

/// An edit to one reminder from the view, as the page sends it.
#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ReminderEdit {
    Done { done: bool },
    Text { text: String },
    When { when: String },
    /// A repeat's words, or none to stop it repeating.
    Repeat { repeat: Option<String> },
    Delete,
}

/// Edits the reminder whose line is `line`; the list's rows after.
#[tauri::command(async)]
fn reminder_edit(app: AppHandle, state: State<AppState>, name: &str, line: &str, edit: ReminderEdit) -> Result<Vec<reminders::Row>> {
    let edit = match edit {
        ReminderEdit::Done { done } => reminders::Edit::Done(done),
        ReminderEdit::Delete => reminders::Edit::Delete,
        ReminderEdit::When { when } => reminders::Edit::When(chip_time(Some(&when))?),
        ReminderEdit::Repeat { repeat } => reminders::Edit::Repeat(repeat.as_deref().map(repeat_of).transpose()?),
        ReminderEdit::Text { text } => {
            let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if words.is_empty() {
                reminders::Edit::Delete
            } else {
                reminders::Edit::Text(words)
            }
        }
    };
    let now = chrono::Local::now().naive_local();
    let after = state.journal()?.change_list(name, |t| reminders::edit(t, line, &edit, now))?;
    notifications::reconcile(&app);
    Ok(reminders::rows(&after, chrono::Local::now().naive_local(), twelve_hour(&app)))
}

/// Clears a list's completed reminders; its rows after.
#[tauri::command(async)]
fn reminder_clear_completed(app: AppHandle, state: State<AppState>, name: &str) -> Result<Vec<reminders::Row>> {
    let after = state.journal()?.change_list(name, |t| Some(reminders::clear_completed(t)))?;
    notifications::reconcile(&app);
    Ok(reminders::rows(&after, chrono::Local::now().naive_local(), twelve_hour(&app)))
}

/// The changes that put a list's reminders in order (`reminders::tidy`),
/// in UTF-16 positions, as the editor applies them.
#[tauri::command(async)]
fn tidy_list(text: &str) -> Vec<todayd_core::textdiff::Change> {
    todayd_core::textdiff::changes(text, &reminders::tidy(text))
}

/// The changes that take a list's completed reminders out (Clear
/// completed, `reminders::clear_completed`).
#[tauri::command(async)]
fn clear_completed_list(text: &str) -> Vec<todayd_core::textdiff::Change> {
    todayd_core::textdiff::changes(text, &reminders::clear_completed(text))
}

#[tauri::command(async)]
fn read_day(state: State<AppState>, runner: State<Runner>, date: &str) -> Result<OpenedDay> {
    let journal = state.journal()?;
    let note = journal.read_day(date)?;
    opened_day(&journal, &runner, date, note)
}

#[tauri::command(async)]
fn write_day(
    state: State<AppState>,
    date: &str,
    content: &str,
    seen_mtime: Option<u64>,
    force: bool,
) -> Result<Option<u64>> {
    let journal = state.journal()?;
    // What I changed in the day's section that shows the week's plan goes into the plan (`Journal::day_into_plan`).
    let before = journal.read_day(date).map(|day| day.content).unwrap_or_default();
    let written = journal.write_day(date, content, seen_mtime, force)?;
    // The day is saved: a plan that couldn't be written is caught up by the next change.
    let _ = journal.day_into_plan(date, &before, content);
    Ok(written)
}

/// Tells the runner which day the editor shows: tool results for that day
/// go to the editor, others straight into their files. Call it before
/// reading the day, and with `null` when no day is shown.
#[tauri::command]
fn set_open_day(runner: State<Runner>, date: Option<String>) {
    runner.set_open_day(date);
}

/// Tools run for today only.
fn require_today(journal: &Journal, date: &str) -> Result<()> {
    if date == journal::today(settings::read(journal.root()).day_start) {
        Ok(())
    } else {
        Err(Error::new("invalid", "Sections are filled on today only"))
    }
}

/// Opens today, first creating its file from the active template if it has
/// none (runner.rs). Section output arrives afterwards as `section-run`
/// events. Without a template it reads like `read_day`.
/// A journal with a pod has today made there, if the pod answers (SYNC-6):
/// waited for `wait_ms` at most, then the day is answered as it is, `coming`.
#[tauri::command]
async fn start_day(app: AppHandle, state: State<'_, AppState>, runner: State<'_, Runner>, date: String, wait_ms: u64) -> Result<OpenedDay> {
    let journal = state.journal()?;
    require_today(&journal, &date)?;
    if !day_waited(&app, &runner, &journal, &date, std::time::Duration::from_millis(wait_ms)).await? {
        let note = journal.read_day(&date)?;
        return Ok(OpenedDay { coming: true, ..opened_day(&journal, &runner, &date, note)? });
    }
    let note = runner.start_day(&journal, &date).await?;
    opened_day(&journal, &runner, &date, note)
}

/// Has today made if it has no file and the journal has a pod, waiting
/// `wait` at most; whether nothing is left to wait for.
async fn day_waited(app: &AppHandle, runner: &Runner, journal: &Journal, date: &str, wait: std::time::Duration) -> Result<bool> {
    if journal.read_day(date)?.mtime.is_some() {
        return Ok(true);
    }
    let Some(mut coming) = pod::day_coming(app, runner, journal, date) else { return Ok(true) };
    Ok(tokio::time::timeout(wait, coming.changed()).await.is_ok())
}

/// Where a quote was posted: the day and its entry's time.
#[derive(Serialize)]
struct Quoted {
    date: String,
    time: String,
}

/// Posts a passage quoted from an article or a note on today, without
/// today's editor (the developer, 2026-12-12: the post took me from what I
/// was reading): written in today's file (`Journal::quote_on_day`), which
/// the page then takes in as after a sync. Today is started first if it
/// has no file, as when I open it.
#[tauri::command]
async fn post_quote(app: AppHandle, state: State<'_, AppState>, runner: State<'_, Runner>, text: String) -> Result<Quoted> {
    let journal = state.journal()?;
    let date = journal::today(settings::read(journal.root()).day_start);
    // Not made in a few seconds: the quote goes in, and the day's sections come round it.
    if day_waited(&app, &runner, &journal, &date, std::time::Duration::from_secs(8)).await? {
        runner.start_day(&journal, &date).await?;
    }
    let time = journal.quote_on_day(&date, chrono::Local::now().naive_local(), &text)?;
    Ok(Quoted { date, time })
}

/// Adds the active template's sections to today, which has a file but no
/// sections ("Add today's sections").
#[tauri::command]
async fn add_sections(state: State<'_, AppState>, runner: State<'_, Runner>, date: String) -> Result<OpenedDay> {
    let journal = state.journal()?;
    require_today(&journal, &date)?;
    let note = runner.add_sections(&journal, &date).await?;
    opened_day(&journal, &runner, &date, note)
}

/// Whether today's sections differ in layout from the active template, so
/// that applying it would change today (after the template was edited).
#[tauri::command(async)]
fn template_differs(state: State<AppState>, runner: State<Runner>, date: &str) -> Result<bool> {
    let journal = state.journal()?;
    require_today(&journal, date)?;
    runner.differs_from_template(&journal, date)
}

/// Gives today the edited template's layout ("Apply to today"); see
/// `Runner::apply_template`. New sections fill through `section-run` events.
#[tauri::command]
async fn apply_template(state: State<'_, AppState>, runner: State<'_, Runner>, date: String) -> Result<OpenedDay> {
    let journal = state.journal()?;
    require_today(&journal, &date)?;
    let note = runner.apply_template(&journal, &date).await?;
    opened_day(&journal, &runner, &date, note)
}

/// Runs a section's tool again, on the pod if the journal has one that
/// answers; returns the run's id.
#[tauri::command]
async fn refresh_section(
    app: AppHandle,
    state: State<'_, AppState>,
    runner: State<'_, Runner>,
    date: String,
    section_id: String,
) -> Result<u64> {
    let journal = state.journal()?;
    require_today(&journal, &date)?;
    if let Some(result) = pod::refresh_on_pod(&app, journal.root(), &date, &section_id).await {
        return result;
    }
    runner.refresh_section(&journal, &date, &section_id)
}

/// Runs again today's sections left `pending` by an earlier session, on
/// the pod if the journal has one that answers.
#[tauri::command]
async fn run_pending(app: AppHandle, state: State<'_, AppState>, runner: State<'_, Runner>, date: String) -> Result<()> {
    let journal = state.journal()?;
    require_today(&journal, &date)?;
    let on_pod = pod::on_pod(&app, journal.root(), |client| {
        let date = date.clone();
        async move { client.run_pending(&date).await }
    });
    if let Some(result) = on_pod.await {
        return result;
    }
    runner.run_pending(&journal, &date)
}

/// Copies image files (dropped on the window) into the attachments of
/// `date`; returns their links and the names of the files that weren't
/// added.
#[tauri::command(async)]
fn add_image_files(state: State<AppState>, date: &str, paths: Vec<PathBuf>) -> Result<attachments::Added> {
    state.journal()?.add_image_files(date, &paths)
}

/// Keeps one image sent from the page, for Android's picker and camera, which
/// give the page a file and no path. Base64 in JSON, since Android's webview
/// can't send a command a raw body: Tauri's IPC goes through `postMessage`.
#[tauri::command(async)]
fn add_image_data(state: State<AppState>, date: &str, name: &str, data: &str) -> Result<attachments::Attachment> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| Error::new("invalid", format!("Bad image data: {e}")))?;
    state.journal()?.add_named_image(date, name, &bytes)
}

/// Shows the native file picker, filtered to images, and adds the chosen
/// files as `add_image_files` does. Nothing chosen (cancelled) gives an
/// empty result.
#[tauri::command(async)]
fn pick_images(app: AppHandle, state: State<AppState>, date: &str) -> Result<attachments::Added> {
    let journal = state.journal()?;
    journal::parse_date(date)?;
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Add images")
        .add_filter("Images", attachments::EXTENSIONS)
        .blocking_pick_files()
    else {
        return Ok(attachments::Added::default());
    };
    let paths = picked
        .into_iter()
        .map(|file| file.into_path().map_err(|e| Error::new("invalid", e.to_string())))
        .collect::<Result<Vec<_>>>()?;
    journal.add_image_files(date, &paths)
}

/// Keeps the image on the clipboard, if there is one, as
/// `pasted-HHMM.png` in the attachments of `date`; `None` if the clipboard
/// holds no image. Read here rather than in the webview because WebKitGTK
/// does not pass clipboard images to the page. The clipboard gives pixels,
/// so the file is always a PNG, whatever the original format was.
#[cfg(desktop)]
#[tauri::command(async)]
fn paste_image(state: State<AppState>, date: &str) -> Result<Option<attachments::Attachment>> {
    let journal = state.journal()?;
    let clipboard_error = |e: arboard::Error| Error::new("io", format!("Could not read the clipboard: {e}"));
    let mut clipboard = arboard::Clipboard::new().map_err(clipboard_error)?;
    let image = match clipboard.get_image() {
        Ok(image) => image,
        Err(arboard::Error::ContentNotAvailable) => return Ok(None),
        Err(e) => return Err(clipboard_error(e)),
    };
    let png = attachments::encode_png(image.width as u32, image.height as u32, &image.bytes)?;
    let now = chrono::Local::now().time();
    journal.add_pasted_image(date, &png, now).map(Some)
}

/// A phone pastes through its keyboard, into the page.
#[cfg(mobile)]
#[tauri::command(async)]
fn paste_image(date: &str) -> Option<attachments::Attachment> {
    let _ = date;
    None
}
/// Opens the right-click menu of an image of the journal at `x`, `y`
/// (menu.rs); the chosen item goes back to the page, which knows the image
/// (`src/viewer.ts`). Not async, and at once: on Wayland the compositor
/// refuses a popup that comes after the click has ended.
#[cfg(desktop)]
#[tauri::command]
fn show_image_menu(window: tauri::Window, x: f64, y: f64, language: &str) -> Result<()> {
    menu::show_image(&window, x, y, language).map_err(|e| Error::new("menu", e.to_string()))
}

/// Asks where, then writes a copy of the journal's image at `path` (as in
/// its link) there, under its own name unless another is given. `false` if
/// the dialog was cancelled. The journal's file is only read.
#[cfg(desktop)]
#[tauri::command(async)]
fn save_image_copy(app: AppHandle, state: State<AppState>, path: &str) -> Result<bool> {
    let (bytes, _) = state.journal()?.image(path)?;
    let name = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("image");
    let Some(to) = app.dialog().file().set_title("Save a copy").set_file_name(name).blocking_save_file() else {
        return Ok(false);
    };
    let to = to.into_path().map_err(|e| Error::new("invalid", e.to_string()))?;
    std::fs::write(&to, bytes).map_err(|e| Error::new("io", format!("Could not save {}: {e}", to.display())))?;
    Ok(true)
}

/// Puts the journal's image at `path` on the clipboard, as pixels (what
/// `arboard` takes), so it pastes into other apps as an image. An SVG has
/// none and is refused.
#[cfg(desktop)]
#[tauri::command(async)]
fn copy_image(state: State<AppState>, path: &str) -> Result<()> {
    let (bytes, _) = state.journal()?.image(path)?;
    let pixels = image::load_from_memory(&bytes)
        .map_err(|e| Error::new("invalid", format!("This image can't be copied: {e}")))?
        .into_rgba8();
    let clipboard_error = |e: arboard::Error| Error::new("io", format!("Could not write the clipboard: {e}"));
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_image(arboard::ImageData { width, height, bytes: pixels.into_raw().into() }))
        .map_err(clipboard_error)
}

/// A phone has no right-click; the page never asks for these there.
#[cfg(mobile)]
#[tauri::command]
fn show_image_menu() {}
#[cfg(mobile)]
#[tauri::command]
fn save_image_copy() -> bool {
    false
}
#[cfg(mobile)]
#[tauri::command]
fn copy_image() {}

/// How many spelling corrections the right-click menu offers.
#[cfg(desktop)]
const MAX_SUGGESTIONS: usize = 5;

/// For each word, whether it is spelled correctly (spelling.rs).
#[cfg(desktop)]
#[tauri::command(async)]
fn check_spelling(words: Vec<String>) -> Vec<bool> {
    spelling::check(&words)
}

/// A phone's keyboard checks spelling (docs/areas/editor.md): nothing is underlined here.
#[cfg(mobile)]
#[tauri::command(async)]
fn check_spelling(words: Vec<String>) -> Vec<bool> {
    vec![true; words.len()]
}

/// Corrections for each misspelled word, best first (about 10 ms a word in
/// a release build, 100 ms in a dev build), worked out before any right-click.
#[cfg(desktop)]
#[tauri::command(async)]
fn suggest_spelling(words: Vec<String>) -> Vec<Vec<String>> {
    words.iter().map(|word| spelling::suggest(word, MAX_SUGGESTIONS)).collect()
}

/// See `check_spelling`.
#[cfg(mobile)]
#[tauri::command(async)]
fn suggest_spelling(words: Vec<String>) -> Vec<Vec<String>> {
    vec![Vec::new(); words.len()]
}

/// Opens a link from a note in the default browser (Ctrl+click). Only web
/// and mail links (links.rs).
#[tauri::command(async)]
fn open_link(app: AppHandle, link: &str) -> Result<()> {
    let url = links::web_url(link).ok_or_else(|| Error::new("not_web_link", format!("Not a web link: {link}")))?;
    open_url(&app, &url)
}

/// The day, entry or section a link's target points at in the journal
/// (`2026-10-12.md#09:12`), or `None` if it isn't a day link.
#[tauri::command]
fn day_link(target: &str) -> Option<daylinks::DayLink> {
    daylinks::parse(target)
}

/// Where a reminder came from, for its preview under it (REM-3).
#[derive(Serialize)]
struct LinkPreview {
    /// The day, as the header has it: `Friday, November 6`.
    title: String,
    /// The entry's own text; `None` if it is gone (or the day is).
    text: Option<String>,
}

/// The entry a reminder's link points at (`2026-11-06.md#09:12`, without
/// the `../`), read from its day for a preview.
#[tauri::command(async)]
fn link_preview(state: State<AppState>, target: &str) -> Result<Option<LinkPreview>> {
    let Some(link) = daylinks::parse(target) else { return Ok(None) };
    let journal = state.journal()?;
    let note = journal.read_day(&link.date)?;
    let text = link.anchor.as_deref().and_then(|anchor| daylinks::entry_text(&note.content, anchor));
    let today = journal::today(settings::read(journal.root()).day_start);
    Ok(Some(LinkPreview { title: journal::day_title(&link.date, &today, language())?, text }))
}

/// The line (1-based) of the entry or section `anchor` points at in a
/// day's text as the editor has it.
#[tauri::command(async)]
fn locate_anchor(text: &str, anchor: &str) -> Option<usize> {
    daylinks::locate(text, anchor)
}

/// The link to the post whose marker is at `line` (1-based) in `date`'s
/// text as the editor has it: its target and words, for Copy link.
#[tauri::command(async)]
fn post_link(date: &str, text: &str, line: usize) -> Option<daylinks::PostLink> {
    daylinks::post_link(date, text, line)
}

fn open_url(app: &AppHandle, url: &str) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| Error::new("io", format!("Could not open {url}: {e}")))
}

fn template_path(journal: &Journal, name: &str) -> Result<PathBuf> {
    template::path(journal.root(), name).map_err(|message| Error::new("invalid", message))
}

/// Reads the template `name` for the editor. A missing file reads as an
/// empty note with no mtime, like a day without a file.
#[tauri::command(async)]
fn read_template(state: State<AppState>, name: &str) -> Result<FileText> {
    journal::read_text(&template_path(&state.journal()?, name)?)
}

/// Saves the template `name` from the editor, like `write_day`. The editor
/// checks the text first (`check_template`) and saves text with problems
/// only when I say so.
#[tauri::command(async)]
fn write_template(
    state: State<AppState>,
    name: &str,
    content: &str,
    seen_mtime: Option<u64>,
    force: bool,
) -> Result<Option<u64>> {
    let journal = state.journal()?;
    let path = template_path(&journal, name)?;
    std::fs::create_dir_all(journal.root().join(template::DIR))?;
    journal::write_text(&path, content, seen_mtime, force)
}

/// Saves a colour picked on today's header bar into the active template
/// too, so the next days keep it. The day's own marker is changed by the
/// editor, as an ordinary edit.
#[tauri::command(async)]
fn set_template_color(state: State<AppState>, section_id: &str, color: &str) -> Result<()> {
    if !template::COLORS.contains(&color) {
        return Err(Error::new("invalid", format!("Unknown colour {color}")));
    }
    let journal = state.journal()?;
    let Some(name) = settings::read(journal.root()).template else {
        return Ok(());
    };
    template::set_color(journal.root(), &name, section_id, color).map_err(|message| Error::new("io", message))
}

/// The problems in a template's text, by line, before it is saved.
#[tauri::command]
fn check_template(state: State<AppState>, content: &str) -> Vec<template::Problem> {
    // With the open journal's own skills as names a section can use.
    match state.journal() {
        Ok(journal) => template::check_in(Some(journal.root()), content),
        Err(_) => template::check(content),
    }
}

/// Creates the template `name`, starting as a copy of the template `from`
/// (the starter's text if there is none). Never overwrites a file.
#[tauri::command(async)]
fn create_template(state: State<AppState>, name: &str, from: Option<String>) -> Result<()> {
    let journal = state.journal()?;
    template_path(&journal, name)?;
    let text = template::new_text(journal.root(), from.as_deref()).map_err(|message| Error::new("invalid", message))?;
    template::create(journal.root(), name, &text).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => Error::new("invalid", format!("A template named {name} exists")),
        _ => e.into(),
    })
}

/// Shows the templates folder in the file manager, creating it if needed.
#[tauri::command(async)]
fn open_templates_folder(app: AppHandle, state: State<AppState>) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let dir = state.journal()?.root().join(template::DIR);
    std::fs::create_dir_all(&dir)?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| Error::new("io", format!("Could not open {}: {e}", dir.display())))
}

#[derive(Serialize)]
struct RunnableName {
    name: &'static str,
    title: &'static str,
    /// A skill, written by the agent on the pod; otherwise a tool.
    skill: bool,
}

/// What a template can name, tools then skills, for the template editor's
/// labels.
#[tauri::command]
fn runnable_names(state: State<AppState>) -> Vec<RunnableName> {
    let names = match state.journal() {
        Ok(journal) => tools::names_in(journal.root()),
        Err(_) => tools::names(),
    };
    names.into_iter().map(|(name, title, skill)| RunnableName { name, title, skill }).collect()
}

/// The open journal's settings (`.todayd.json`); defaults if it has none.
/// The changes that take `theirs`, the open day as now on disk, into the
/// editor's text `ours`, both changed from `base` (the text last saved or
/// loaded): after a sync or another editor wrote the file (SYNC-4). Lines
/// both changed keep the editor's; the disk's wait in a conflicts file
/// (SYNC-5). Texts with `\n` line breaks; positions in UTF-16 units, as
/// CodeMirror counts.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
fn take_in(state: State<AppState>, date: &str, list: Option<&str>, memory: Option<&str>, note: Option<&str>, base: &str, ours: &str, theirs: &str) -> Result<Vec<todayd_core::textdiff::Change>> {
    // A reminder list (REM-2), a memory file (MEM-4) or a note's document
    // (its body: the front matter isn't in the editor) is open in place of
    // a day; a note's threads come with their key as the date.
    let skill = memory.and_then(|name| name.strip_prefix(SKILL_FILE)).filter(|name| todayd_core::skills::is_name(name));
    let plan = memory.and_then(|name| name.strip_prefix(PLAN_FILE));
    let path = match (list, memory.and_then(todayd_core::memory::file_named), note) {
        _ if plan.is_some() => todayd_core::plans::path(plan.unwrap_or_default()),
        _ if skill.is_some() => todayd_core::skills::path(skill.unwrap_or_default()),
        (Some(name), _, _) => reminders::path(name),
        (None, Some(file), _) => todayd_core::memory::path(file),
        (None, None, Some(name)) => todayd_core::notes::path(name),
        (None, None, None) => format!("{date}.md"),
    };
    let taken = todayd_core::textdiff::take_in(&path, base, ours, theirs);
    if !taken.conflicts.is_empty() {
        let conflicts = merge::Conflicts {
            by: None,
            asked_in: None,
            file: path,
            device: merge::ON_DISK.into(),
            at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            conflicts: taken.conflicts,
        };
        merge::save(state.journal()?.root(), &conflicts)?;
    }
    Ok(taken.changes)
}

/// A change from another device (or the day on disk) that met a change
/// here to the same lines, waiting to be accepted or rejected (SYNC-5).
#[derive(Serialize)]
struct PendingConflict {
    /// The conflicts file it is in.
    path: String,
    device: String,
    at: String,
    /// The agent's id, for an edit it suggests (AGT-7).
    #[serde(skip_serializing_if = "Option::is_none")]
    by: Option<String>,
    /// For the agent's suggestions: its request's thread, by its entry's created time.
    #[serde(skip_serializing_if = "Option::is_none")]
    asked_in: Option<String>,
    conflict: merge::Conflict,
}

/// The conflicts waiting for the day `date`, oldest first.
#[tauri::command(async)]
fn day_conflicts(state: State<AppState>, date: &str) -> Result<Vec<PendingConflict>> {
    let pending = merge::pending(state.journal()?.root(), &format!("{date}.md"))?;
    Ok(pending
        .into_iter()
        .flat_map(|(path, file)| {
            let (device, at, by, asked_in) = (file.device, file.at, file.by, file.asked_in);
            file.conflicts.into_iter().map(move |conflict| PendingConflict { path: path.clone(), device: device.clone(), at: at.clone(), by: by.clone(), asked_in: asked_in.clone(), conflict })
        })
        .collect())
}

/// Takes a conflict out of its file, once accepted (the editor changed the
/// day) or rejected.
#[tauri::command]
async fn resolve_conflict(app: AppHandle, state: State<'_, AppState>, path: String, conflict: merge::Conflict) -> Result<()> {
    let journal = state.journal()?;
    merge::resolve(journal.root(), &path, &conflict)?;
    // A plan's step that waited for this goes on, in a local journal (docs/epics/local-agent.md, LOCAL-19); a pod's runner sees the change itself.
    local::workflows_look(&app, journal.root()).await;
    Ok(())
}

#[tauri::command(async)]
fn get_settings(state: State<AppState>) -> Result<settings::Settings> {
    Ok(settings::read(state.journal()?.root()))
}

/// Changes one setting and returns all of them as they now are.
#[tauri::command(async)]
fn set_setting(state: State<AppState>, key: &str, value: serde_json::Value) -> Result<settings::Settings> {
    settings::set(state.journal()?.root(), key, value)
}

/// For each image link path (relative to the journal, percent-decoded),
/// whether there is an image to show. The editor warns about the missing ones.
#[tauri::command(async)]
fn images_exist(state: State<AppState>, paths: Vec<String>) -> Result<Vec<bool>> {
    let journal = state.journal()?;
    Ok(paths.iter().map(|p| journal.image_exists(p)).collect())
}

/// Whether the window may go to `url`: the app's own page, as each system
/// serves it (`tauri://localhost`, `http://tauri.localhost` on Windows and
/// Android), and in a development build the dev server's. Never a web
/// page, a file, or a file of the journal opened as a page (`journal:`:
/// an SVG's script would run with the app's commands in reach); links to
/// the web open in the browser (`open_link`). With the content security
/// policy in tauri.conf.json, which lets no script run but the app's own,
/// this is what keeps a text from outside from becoming code here.
fn own_page(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" | "about" => true,
        "http" | "https" => url.host_str() == Some("tauri.localhost") || cfg!(debug_assertions),
        _ => false,
    }
}

/// Serves images to the editor at `journal://localhost/<path>` (on Windows,
/// `http://journal.localhost/<path>`): the path in an image link, relative to
/// the open journal, percent-encoded (`convertFileSrc` in the UI). Only images
/// inside the journal are served (`Journal::image`); anything else is a 404.
fn serve_image(app: &AppHandle, request: &tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let found = attachments::percent_decode(request.uri().path().trim_start_matches('/'))
        .ok_or_else(|| Error::new("invalid", "Bad path"))
        .and_then(|path| app.state::<AppState>().journal()?.image(&path));
    let response = tauri::http::Response::builder();
    match found {
        // An SVG opened as a page of its own would run its script with the app's commands in reach: as a
        // page it is sandboxed and loads nothing (as an `<img>` it runs none anyway), and no type is guessed.
        Ok((bytes, content_type)) => response
            .header("Content-Type", content_type)
            .header("Content-Security-Policy", "sandbox; default-src 'none'; style-src 'unsafe-inline'")
            .header("X-Content-Type-Options", "nosniff")
            .body(bytes),
        Err(_) => response.status(404).body(Vec::new()),
    }
    .expect("static response parts are valid")
}

/// Called once by `MainActivity` before any networking: gives the certificate
/// check the app's context, which it needs to call into Android.
#[cfg(target_os = "android")]
#[jni::jni_mangle("dev.todayd.app.MainActivity")]
pub fn init_tls<'caller>(mut env: jni::EnvUnowned<'caller>, _this: jni::objects::JObject<'caller>, context: jni::objects::JObject<'caller>) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Ends the webview's own pinch zoom (Linux). A touchpad pinch enlarges the
/// whole app, on any page, and it stays enlarged: seen from the notes' graph,
/// where a pinch is the natural move and the page opened after came up
/// enlarged (the developer, 2026-11-15). WebKitGTK handles the gesture itself,
/// before the page hears of it, and has no setting for it (its bug 273304), so
/// the handlers are taken off the gesture it keeps on the view under
/// `wk-view-zoom-gesture` (Tauri discussion 3843). This reaches into WebKit's
/// own workings: if a later WebKit keeps the gesture elsewhere nothing is
/// found and nothing is done, and the pinch enlarges again.
#[cfg(target_os = "linux")]
fn no_pinch_zoom(webview: &webkit2gtk::WebView) {
    use webkit2gtk::glib::{gobject_ffi, ObjectExt};
    // SAFETY: WebKitGTK stores a `GtkGesture*`, a GObject, under this key and
    // owns it for the view's life; its signal handlers are disconnected, the
    // object itself left as it is. Run on the main thread, by `with_webview`.
    unsafe {
        if let Some(gesture) = webview.data::<gobject_ffi::GObject>("wk-view-zoom-gesture") {
            gobject_ffi::g_signal_handlers_destroy(gesture.as_ptr());
        } else {
            eprintln!("todayd: the webview's zoom gesture was not found: a pinch still enlarges the app");
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    private::app_started();
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    // An image's right-click menu (menu.rs); the note's is the page's own (ContextMenu.tsx).
    let builder = builder.on_menu_event(|app, event| {
        if let Some(item) = event.id().as_ref().strip_prefix(menu::IMAGE) {
            menu::forward_image(app, item);
        }
    });
    // Reminders as notifications (notifications.rs); the phone only so far.
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_notification::init()).plugin(notifications::alarms_plugin()).plugin(private::scanner_plugin());
    builder
        .plugin(tauri_plugin_dialog::init())
        // Rust API only (open_url); the page gets no opener permission.
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .manage(pod::SyncLocks::default())
        .manage(pod::Live::default())
        .manage(pod::RunIds::default())
        .manage(pod::DaysComing::default())
        .manage(pod::Work::default())
        .manage(search::Search::default())
        .manage(meaning::Meaning::default())
        .manage(update::Updates::default())
        .manage(weather::Sky::default())
        // The handler reads from disk, so it runs on its own thread rather
        // than blocking the webview's.
        .register_asynchronous_uri_scheme_protocol("journal", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || responder.respond(serve_image(&app, &request)));
        })
        // The window is made here rather than from tauri.conf.json (where it
        // has `create: false`) because clipboard access for the page can only
        // be turned on in code. It lets the right-click menu's Cut, Copy and
        // Paste use `document.execCommand`.
        .setup(|app| {
            #[cfg(target_os = "android")]
            notifications::set_app(app.handle());
            #[cfg(target_os = "ios")]
            if let (Ok(dir), Ok(home)) = (config_dir(app.handle()), journals_home(app.handle())) {
                // The app's first start on this phone: whatever the Keychain has is a deleted app's.
                if prefs::value(&dir, HOME_WAS).is_none()
                    && let Err(e) = private::keychain::forget_all()
                {
                    eprintln!("todayd: could not let go of an earlier app's secrets: {}", e.message);
                }
                if let Err(e) = follow_home(&dir, &home) {
                    eprintln!("todayd: could not follow the journals to {}: {}", home.display(), e.message);
                }
            }
            share::set_app(app.handle());
            // The network's changes, from the system where it tells them (Android);
            // a computer's wake from sleep counts as one.
            pod::watch_network(app.handle());
            #[cfg(desktop)]
            pod::watch_sleep();
            // A local journal's past days given their subtitles while the app runs (LOCAL-21).
            local::write_subtitles(app.handle().clone());
            let handle = app.handle().clone();
            let emit: runner::Emit = Arc::new(move |event| {
                let _ = handle.emit("section-run", event);
            });
            let config = app.path().app_config_dir().ok();
            if let Some(dir) = &config
                && let Err(e) = todayd_core::registry::move_tool_secrets(dir)
            {
                eprintln!("todayd: could not move the tools' secrets to each journal: {e}");
            }
            // Journals in `local/` or their pod's folder, once (PJ-10).
            pod::arrange_folders(app.handle());
            // The private pod woken at its jobs' times (app-driven jobs, WAKE-4).
            #[cfg(desktop)]
            wake::start(app.handle());
            // The app's own updates (update.rs). Rust API only: the page gets no updater permission.
            #[cfg(desktop)]
            {
                app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
                update::start(app.handle());
            }
            let ctx = tools::Context::per_journal(move |root| Some(todayd_core::registry::secrets_dir(config.as_deref()?, root)));
            app.manage(Runner::new(emit, Arc::new(tools::find_in), runner::Limits::default(), ctx));
            let config = app.config().app.windows.first().cloned().expect("a window in tauri.conf.json");
            let window = WebviewWindowBuilder::from_config(app.handle(), &config)?
                .enable_clipboard_access()
                // The window shows the app's own page and no other: a link in a note's or an answer's
                // text never takes it to a page that isn't the app's (`own_page`).
                .on_navigation(own_page)
                .build()?;
            #[cfg(desktop)]
            if let Ok(dir) = config_dir(app.handle()) {
                system_theme(app.handle(), &prefs::read(&dir).theme);
            }
            // Since WebKitGTK 2.54, a page served over http: (the dev server)
            // has its journal:// image requests refused before they reach
            // serve_image. Allowing the scheme by CORS lets them through;
            // registering it as secure or local does not.
            #[cfg(target_os = "linux")]
            window.with_webview(|webview| {
                use webkit2gtk::WebViewExt;
                webview.inner().set_cors_allowlist(&["journal://*/*"]);
                no_pinch_zoom(&webview.inner());
            })?;
            #[cfg(target_os = "ios")]
            window.with_webview(|webview| ios::fit(&webview))?;
            #[cfg(not(any(target_os = "linux", target_os = "ios")))]
            let _ = window;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            pick_journal,
            restore_journal,
            default_journal,
            create_default_journal,
            create_journal,
            today,
            list_days,
            read_day,
            write_day,
            reminder_lists,
            read_list,
            notifications::take_notification_tap,
            share::take_share,
            share::add_shared_files,
            reminders_just_due,
            notifications::reconcile_notifications,
            read_memory,
            plan_week,
            write_memory,
            memory_room,
            journal_skills,
            skill_problem,
            built_in_skill,
            use_built_in_skill,
            notes,
            recent_notes,
            note_links,
            articles,
            kept_articles,
            web_articles,
            readable_pages,
            read_article,
            article_links,
            set_article_read,
            delete_article,
            never_read_here,
            create_note,
            read_note,
            write_note,
            set_note_field,
            delete_note,
            notes_pane,
            create_index,
            file_in_index,
            move_in_index,
            delete_index,
            note_changes,
            note_seen,
            note_dots,
            read_threads,
            write_threads,
            add_to_note,
            dismiss_from_note,
            skip_note_update,
            force_note_log,
            pod::note_check,
            pod::note_merge,
            pod::note_route,
            pod::note_keep,
            pod::note_drop,
            pod::note_take_out,
            pod::note_undo,
            pod::note_last_merge,
            pod::note_summary,
            pod::keep_article,
            pod::note_line,
            pod::notes_shared,
            pod::notes_shares,
            pod::note_share_state,
            pod::note_share,
            pod::note_share_describe,
            pod::note_share_stop,
            pod::note_plans,
            pod::note_history,
            pod::add_files,
            pod::pick_files,
            pod::add_file_data,
            pod::upload_ids,
            pod::remove_upload,
            pod::note_version,
            note_log,
            pod::workflows_list,
            pod::workflow_act,
            write_list,
            tidy_list,
            clear_completed_list,
            reminder_rows,
            reminder_times,
            reminder_label,
            reminder_add,
            reminder_edit,
            reminder_clear_completed,
            search::search,
            search::search_meaning,
            search::search_answer,
            search::search_hints,
            search::search_locate,
            search::search_spans,
            search::search_ready,
            search::read_date,
            search::recent_searches,
            search::record_search,
            search::forget_search,
            search::clear_searches,
            set_open_day,
            start_day,
            refresh_section,
            add_sections,
            post_quote,
            template_differs,
            apply_template,
            run_pending,
            add_image_files,
            add_image_data,
            pick_images,
            paste_image,
            images_exist,
            get_settings,
            set_setting,
            show_image_menu,
            set_language,
            save_image_copy,
            copy_image,
            open_link,
            day_link,
            link_preview,
            locate_anchor,
            post_link,
            check_spelling,
            suggest_spelling,
            get_prefs,
            set_bars,
            set_foot,
            set_pref,
            weather::set_city,
            weather::weather,
            tool_settings,
            set_tool_setting,
            read_template,
            write_template,
            check_template,
            set_template_color,
            create_template,
            open_templates_folder,
            runnable_names,
            take_in,
            day_conflicts,
            resolve_conflict,
            pod::pod_status,
            pod::pod_room,
            pod::day_synced,
            pod::pod_connect,
            pod::pod_start,
            pod::pod_present,
            pod::pod_sync,
            pod::pod_tick,
            pod::pod_untick,
            pod::pod_local_copy,
            pod::pod_leave,
            arrivals::arrivals,
            arrivals::arrival_let_be,
            arrivals::switch_hint_said,
            pod::report,
            pod::pod_work,
            pod::pod_journal_size,
            pod::pod_busy,
            pod::pod_never_sync,
            pod::pod_show_folder,
            pod::pod_pair,
            pod::pod_device,
            pod::leftover_folders,
            pod::delete_leftover_folders,
            private::pod_load_file,
            pod::device_name,
            private::private_pod_status,
            private::private_pod_new_password,
            private::private_pod_check_password,
            private::private_pod_is_current,
            private::private_pod_reach,
            private::private_pod_set_password,
            private::private_pod_use_password,
            private::private_pod_check_code,
            private::private_pod_join,
            private::private_pod_enter,
            private::pod_device_code,
            private::private_pod_has_password,
            private::pod_check_code,
            private::pod_take_code,
            private::private_pod_scan,
            pod::pod_journals,
            pod::pod_restore,
            pod::pod_open_journal,
            pod::pod_pairing_code,
            pod::known_journals,
            pod::settings_at,
            pod::set_setting_at,
            pod::open_known_journal,
            pod::forget_journal,
            pod::storage_status,
            pod::mail_status,
            pod::mail_connect,
            pod::mail_disconnect,
            pod::storage_connect,
            pod::storage_check,
            pod::storage_export,
            pod::storage_disconnect,
            pod::agent_status,
            pod::agent_change,
            pod::agent_check,
            pod::agent_usage,
            pod::agent_again,
            pod::agent_stop,
            pod::agent_requests,
            local::local_agent,
            local::local_ask,
            local::local_agent_settings,
            local::local_agent_offer,
            local::local_agent_offer_answered,
            local::local_agent_nudge_closed,
            local::local_agent_abilities,
            local::local_python_set,
            local::local_agent_set,
            meaning::meaning_settings,
            meaning::meaning_set,
            meaning::meaning_nudge,
            update::update_status,
            update::update_check,
            update::update_install,
            update::update_restart,
            update::update_notes,
        ])
        .build(context())
        .expect("error while running tauri application")
        // The embedding model, if it runs, ends with the app (meaning.rs).
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                meaning::shutdown(app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A light page under a desktop whose GTK theme is dark by name gets that theme's light one.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_gtk_theme_follows_the_theme_chosen() {
        assert_eq!(gtk_theme("Adwaita-dark", false, "light"), ("Adwaita".to_string(), false));
        assert_eq!(gtk_theme("Adwaita", true, "light"), ("Adwaita".to_string(), false));
        assert_eq!(gtk_theme("Adwaita", false, "dark"), ("Adwaita".to_string(), true));
        // "Same as the desktop": as the desktop had it.
        assert_eq!(gtk_theme("Adwaita-dark", false, "system"), ("Adwaita-dark".to_string(), false));
        assert_eq!(gtk_theme("Adwaita", true, "system"), ("Adwaita".to_string(), true));
    }

    #[test]
    fn a_colour_from_the_page() {
        assert_eq!(rgb("#fbFAf8"), Some((0xfb, 0xfa, 0xf8)));
        for bad in ["fbfaf8", "#fff", "#gggggg", "#+1+1+1", "#ééé", ""] {
            assert_eq!(rgb(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_last_journal_follows_the_apps_folder() {
        let (dir, app) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let real = std::fs::canonicalize(app.path()).unwrap();
        let (first, second) = (real.join("A1/Journals"), real.join("B2/Journals"));
        // The first start, with no journal yet; one is made in that run, and the next start is after an update.
        follow_home(dir.path(), &app.path().join("A1/Journals")).unwrap();
        assert_eq!(prefs::value(dir.path(), HOME_WAS), Some(serde_json::json!(first)));

        let root = first.join("local/My Journal");
        std::fs::create_dir_all(&root).unwrap();
        todayd_core::registry::opened(dir.path(), &root).unwrap();
        prefs::set_value(dir.path(), "last_journal", serde_json::json!(root)).unwrap();

        std::fs::create_dir_all(app.path().join("B2")).unwrap();
        std::fs::rename(&first, &second).unwrap();
        follow_home(dir.path(), &second).unwrap();
        let now = second.join("local/My Journal");
        assert_eq!(prefs::value(dir.path(), "last_journal"), Some(serde_json::json!(now)));
        assert_eq!(todayd_core::registry::list(dir.path())[0].path, now.to_string_lossy());
        assert_eq!(prefs::value(dir.path(), HOME_WAS), Some(serde_json::json!(second)));
    }

    #[test]
    fn a_first_journal_starts_with_the_starter_template() {
        let home = tempfile::TempDir::new().unwrap();
        let path = home.path().join("My Journal");
        Journal::create(&path).unwrap();
        born_here(&path).unwrap();
        let read = settings::read(&path);
        assert_eq!(read.template.as_deref(), Some(template::STARTER));
        assert_eq!(read.template_problem, None);
        let text = std::fs::read_to_string(path.join(template::DIR).join("default.md")).unwrap();
        assert!(text.contains("<!-- section today plugin=plan"), "{text}");
        // Opened again ("Start writing" pressed twice, or the app started again): as I left it.
        let id = settings::identity(&path).unwrap().id;
        settings::set(&path, "template", serde_json::Value::Null).unwrap();
        born_here(&path).unwrap();
        assert_eq!(settings::identity(&path).unwrap().id, id);
        assert_eq!(settings::read(&path).template, None, "a template I turned off stays off");
    }

    #[test]
    fn an_imported_folder_becomes_a_journal_and_a_second_copy_is_refused() {
        let (dir, home) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let notes = home.path().join("Old notes");
        std::fs::create_dir(&notes).unwrap();
        std::fs::write(notes.join("2024-01-02.md"), "a day\n").unwrap();
        import_folder(dir.path(), &notes).unwrap();
        let identity = settings::identity(&notes).unwrap();
        assert_eq!(identity.name, "Old notes");
        assert_eq!(std::fs::read_to_string(notes.join("2024-01-02.md")).unwrap(), "a day\n");
        todayd_core::registry::opened(dir.path(), &notes).unwrap();
        // Imported again: the same journal, nothing changed.
        import_folder(dir.path(), &notes).unwrap();
        assert_eq!(settings::identity(&notes).unwrap().id, identity.id);

        let copy = home.path().join("Old notes 2");
        std::fs::create_dir(&copy).unwrap();
        settings::set_identity(&copy, &identity).unwrap();
        let refused = import_folder(dir.path(), &copy).unwrap_err();
        assert_eq!(refused.kind, "copy");
        assert!(refused.message.contains("Old notes"), "{}", refused.message);
    }
}

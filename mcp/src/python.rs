//! `run_python` for a local journal's agent (docs/epics/local-agent.md):
//! a short Python program the agent writes, run on this computer by this
//! server, shut in a sandbox of the system's.
//!
//! The pod's agent has the same tool (`pod/src/agent/tools/python.rs`),
//! and its limits, its result's wording and its charts are shared
//! (`todayd_core::python`). What differs is where the program runs: here
//! it is my own computer, with my files on it, and the code is written by
//! a model that may have read anything. So the program is started only
//! inside a sandbox, and **never without one**: where there is none, or it
//! can't start, the tool isn't offered and a call says why (`unavailable`).
//!
//! What a program has, on either system:
//! - no network;
//! - none of my files: not my home folder, not the journal;
//! - the system's Python and what it needs, to read only;
//! - one folder to write in, made for the run and removed after: its
//!   working directory and its home, with `main.py` and an empty `output/`;
//! - no input, 30 seconds, 16 KB of output and of errors, and no file
//!   larger than 8 MB.
//!
//! **Linux**: `bwrap` (bubblewrap), every namespace unshared (`sandbox`,
//! below, has each argument's reason). **macOS**: `sandbox-exec` with a
//! profile that denies by default (`profile`), tried on macOS 26 with
//! the Command Line Tools' Python (2026-12-24; the tests at the end run
//! there). The check before the tool is offered (`unavailable` runs a
//! program in the sandbox) keeps a profile too tight for some other Mac
//! from mattering: it starts nothing and the tool stays away.
//!
//! Data goes in only as what the agent writes in the code. A chart
//! (an SVG or PNG left in `output/`) is the one thing that comes out
//! beside what was printed: it is kept in today's attachments, by the
//! pod's rules.

use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

use todayd_core::{journal::Journal, python::{self, Ran}};

/// How long the pipes are waited for once the program has ended: one a
/// process it left behind still holds is given up on.
const PIPES: Duration = Duration::from_secs(2);
/// How long the program of the check may take.
const CHECK_LIMIT: Duration = Duration::from_secs(10);
/// The most memory a program may ask for, in bytes (Linux; a Mac doesn't
/// hold a process to this limit).
#[cfg(target_os = "linux")]
const MAX_MEMORY: u64 = 2 << 30;

/// What a call is answered when the tool wasn't turned on for this
/// computer (the server was started without `--python`).
pub const OFF: &str = "Running Python is turned off on this computer. The user can turn it on in Todayd's settings, under This computer.";

/// Whether a program ran in the sandbox on this computer: kept once it
/// has, tried again while it hasn't (the sandbox may be installed since).
static WORKS: Mutex<bool> = Mutex::new(false);

/// Why Python can't run on this computer, in words for settings and for
/// the model; `None` when it can. A program is run in the sandbox to
/// know: finding the sandbox's program isn't enough, as a system may
/// forbid what it needs.
pub fn unavailable() -> Option<String> {
    let mut works = WORKS.lock().unwrap_or_else(|e| e.into_inner());
    if *works {
        return None;
    }
    let why = check();
    *works = why.is_none();
    why
}

fn check() -> Option<String> {
    let ran = match sandboxed("print(6 * 7)", CHECK_LIMIT, &mut |_| {}) {
        Ok(ran) => ran,
        Err(why) => return Some(why),
    };
    if ran.code == Some(0) && ran.out == "42\n" {
        return None;
    }
    let said = ran.err.lines().find(|line| !line.trim().is_empty()).unwrap_or("it gave no reason");
    Some(format!("Python's sandbox couldn't start on this computer, so no program is run: {}{HINT}", said.trim()))
}

/// Runs `code` for a call and keeps its charts in `today`'s attachments:
/// what the model is given, or why nothing ran.
pub fn run(journal: &Journal, today: &str, code: &str) -> Result<String, String> {
    run_for(journal, today, code, python::TIME_LIMIT)
}

fn run_for(journal: &Journal, today: &str, code: &str, limit: Duration) -> Result<String, String> {
    python::check_code(code)?;
    if let Some(why) = unavailable() {
        return Err(why);
    }
    let mut charts = Vec::new();
    let ran = sandboxed(code, limit, &mut |output: &Path| charts = python::take_charts(output))?;
    let kept = python::keep_charts(charts, Some(&mut |stem: &str, ext: &str, bytes: &[u8]| journal.add_named_image(today, &format!("{stem}.{ext}"), bytes).map(|kept| kept.path).map_err(|e| e.message)));
    Ok(format!("{}{kept}", ran.for_model(limit)))
}

/// Runs `code` in the sandbox, for at most `limit`. `done` is given what
/// the program left in `output/`, once nothing of the run is alive and
/// the folder is out of its reach. An error is why no program was
/// started, in words.
fn sandboxed(code: &str, limit: Duration, done: &mut dyn FnMut(&Path)) -> Result<Ran, String> {
    let python = python3()?;
    let folder = Folder::new().map_err(|e| format!("The folder for the program couldn't be made: {e}"))?;
    let made = std::fs::write(folder.run.join("main.py"), code).and_then(|()| std::fs::create_dir(folder.run.join("output")));
    made.map_err(|e| format!("The folder for the program couldn't be made: {e}"))?;
    let mut command = sandbox(&python, &folder.run)?;
    limited(&mut command);
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Python's sandbox couldn't be started, so no program is run: {e}"))?;
    let out = pipe(child.stdout.take());
    let err = pipe(child.stderr.take());
    let start = Instant::now();
    let timed_out = loop {
        if ended(&mut child) {
            break false;
        }
        if start.elapsed() > limit {
            break true;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // Whatever it started goes with it, ended or not: its process group
    // here, and on Linux everything in its sandbox when `bwrap` goes.
    let status = end(&mut child).filter(|_| !timed_out);
    // `output/` is moved out of the one folder a program could write in
    // before it is read, and must be a folder itself: a link left in its
    // place is never followed to my files.
    let kept = folder.path.join("kept");
    if std::fs::rename(folder.run.join("output"), &kept).is_ok() && std::fs::symlink_metadata(&kept).is_ok_and(|meta| meta.is_dir()) {
        done(&kept);
    }
    let read = |pipe: mpsc::Receiver<String>| pipe.recv_timeout(PIPES).unwrap_or_else(|_| "(its output couldn't be read to the end)\n".to_owned());
    Ok(Ran { code: status.and_then(|status| status.code()), timed_out, out: read(out), err: read(err) })
}

/// Reads a pipe on a thread of its own, cut as the pod cuts it.
fn pipe(pipe: Option<impl io::Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(pipe.map(python::read_cut).unwrap_or_default());
    });
    receive
}

/// A fresh folder in the system's temporary folder, mine alone to open,
/// removed when dropped. `run` inside it is the program's; the rest is
/// out of the sandbox's reach.
struct Folder {
    path: PathBuf,
    run: PathBuf,
}

impl Folder {
    fn new() -> io::Result<Self> {
        let name: String = random()?.iter().map(|b| format!("{b:02x}")).collect();
        // The whole path, links resolved: a Mac's profile names files as the system knows them (`/private/var/…`).
        let path = std::fs::canonicalize(std::env::temp_dir())?.join(format!("todayd-python-{name}"));
        let run = path.join("run");
        private_dir(&path)?;
        private_dir(&run)?;
        Ok(Self { path, run })
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A folder the program closed to everyone is opened again first.
        open_up(&self.path);
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Eight bytes no one can guess, for the folder's name.
fn random() -> io::Result<[u8; 8]> {
    use io::Read;
    let mut bytes = [0u8; 8];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(unix)]
fn private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
fn private_dir(path: &Path) -> io::Result<()> {
    std::fs::create_dir(path)
}

/// Makes every folder under `path` one that can be listed and emptied.
/// Links are not followed.
fn open_up(path: &Path) {
    if !std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()) {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
        open_up(&entry.path());
    }
}

/// The limits the program is started under, set between fork and exec
/// and kept through the sandbox's own exec: the largest file it may
/// write (the pod's), no core file, and on Linux the most memory.
#[cfg(unix)]
fn limited(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // A process group of its own, so that what it leaves running can be ended with it.
    command.process_group(0);
    // SAFETY: only `setrlimit`, safe between fork and exec.
    unsafe {
        command.pre_exec(|| {
            let set = |what, most: u64| {
                let limit = libc::rlimit { rlim_cur: most as libc::rlim_t, rlim_max: most as libc::rlim_t };
                if libc::setrlimit(what, &limit) != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
            };
            set(libc::RLIMIT_FSIZE, python::PLAIN_WRITTEN)?;
            set(libc::RLIMIT_CORE, 0)?;
            #[cfg(target_os = "linux")]
            set(libc::RLIMIT_AS, MAX_MEMORY)?;
            Ok(())
        });
    }
}

#[cfg(not(unix))]
fn limited(_: &mut Command) {}

/// Whether the sandbox's process has ended. It is looked at without
/// being collected, so its id stays its own until `end` has signalled
/// its group: a group's id is never one the system has given away since.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn ended(child: &mut std::process::Child) -> bool {
    // SAFETY: `waitid` fills the zeroed `info` it is given, for a child of this process.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let asked = libc::waitid(libc::P_PID, child.id() as libc::id_t, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT);
        asked != 0 || info.si_pid() != 0
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn ended(child: &mut std::process::Child) -> bool {
    !matches!(child.try_wait(), Ok(None))
}

/// Ends the sandbox and what is still running of the program, and
/// collects it: how it had ended, if it had before this.
fn end(child: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    // SAFETY: a signal to the process group made for this child (`limited`), which is its id.
    #[cfg(unix)]
    unsafe {
        libc::killpg(child.id() as libc::pid_t, libc::SIGKILL);
    }
    let _ = child.kill();
    child.wait().ok()
}

/// The first of `places` that is a file.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn first(places: &[&str]) -> Option<PathBuf> {
    places.iter().map(PathBuf::from).find(|place| place.is_file())
}

// ---------------------------------------------------------------- Linux

/// Where `bwrap` is looked for: the system's own folders, not my `PATH`,
/// which a program that starts this server could have set.
#[cfg(target_os = "linux")]
const BWRAP: [&str; 3] = ["/usr/bin/bwrap", "/bin/bwrap", "/usr/local/bin/bwrap"];
#[cfg(target_os = "linux")]
const HINT: &str = " (this system may not let a program without privileges make a sandbox: unprivileged user namespaces)";
/// Where Python is in the sandbox, whatever file it is outside.
#[cfg(target_os = "linux")]
const PYTHON_INSIDE: &str = "/usr/bin/python3";
/// The system's folders of libraries, beside `/usr/lib`: each is in the
/// sandbox as it is outside, a link or a folder.
#[cfg(target_os = "linux")]
const LIBRARIES: [&str; 3] = ["/usr/lib64", "/lib", "/lib64"];

/// The system's Python: `/usr/bin/python3` as the file it names, which
/// must be under `/usr`. One of my own (in my home folder, on my `PATH`)
/// isn't used: nothing of my home is in the sandbox.
#[cfg(target_os = "linux")]
fn python3() -> Result<PathBuf, String> {
    std::fs::canonicalize(PYTHON_INSIDE).ok().filter(|file| file.is_file() && file.starts_with("/usr")).ok_or_else(|| "Running Python needs python3 in /usr/bin, which isn't on this computer.".to_owned())
}

/// The command that runs `main.py` of the folder `run` under `bwrap`.
#[cfg(target_os = "linux")]
fn sandbox(python: &Path, run: &Path) -> Result<Command, String> {
    let bwrap = first(&BWRAP).ok_or("Running Python needs bubblewrap (the program bwrap), which isn't installed on this computer.")?;
    let mut command = Command::new(bwrap);
    command.args(bwrap_args(python, run));
    // Nothing of this server's environment: only what Python needs to start.
    command.env_clear().env("PATH", "/usr/bin").env("HOME", "/work").env("LANG", "C.UTF-8").env("PYTHONIOENCODING", "utf-8");
    Ok(command)
}

/// `bwrap`'s arguments. The sandbox starts as an empty root with nothing
/// in it: what isn't named here isn't there.
#[cfg(target_os = "linux")]
fn bwrap_args(python: &Path, run: &Path) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    let mut add = |words: &[&std::ffi::OsStr]| args.extend(words.iter().map(|word| word.to_os_string()));
    // Namespaces of its own for everything that has one: no network (only
    // a loopback that is down), no process of mine in sight, no shared
    // memory or queues of mine, and its own user namespace with no rights
    // outside it.
    add(&["--unshare-all".as_ref()]);
    // It ends when this server does, and can't reach the terminal this
    // server may have been started from.
    add(&["--die-with-parent".as_ref(), "--new-session".as_ref()]);
    // The system, to read only, and only Python's part of it: the
    // interpreter, and the libraries (Python's own are among them).
    add(&["--ro-bind".as_ref(), python.as_os_str(), PYTHON_INSIDE.as_ref()]);
    add(&["--ro-bind".as_ref(), "/usr/lib".as_ref(), "/usr/lib".as_ref()]);
    for place in LIBRARIES {
        match (std::fs::read_link(place), Path::new(place).is_dir()) {
            (Ok(to), _) => add(&["--symlink".as_ref(), to.as_os_str(), place.as_ref()]),
            (Err(_), true) => add(&["--ro-bind".as_ref(), place.as_ref(), place.as_ref()]),
            (Err(_), false) => {}
        }
    }
    // What the loader looks libraries up in, and the time zone, so a
    // date is the one I would read off the clock.
    for file in ["/etc/ld.so.cache", "/etc/localtime", "/usr/share/zoneinfo"] {
        add(&["--ro-bind-try".as_ref(), file.as_ref(), file.as_ref()]);
    }
    // The devices a program expects (null, zero, random…), none of the computer's.
    add(&["--dev".as_ref(), "/dev".as_ref()]);
    // The one folder it can write in: its working directory and its home.
    add(&["--bind".as_ref(), run.as_os_str(), "/work".as_ref(), "--chdir".as_ref(), "/work".as_ref()]);
    // And nothing else can be written: not the devices' folder (its `shm` is memory), not the root.
    add(&["--remount-ro".as_ref(), "/dev".as_ref(), "--remount-ro".as_ref(), "/".as_ref()]);
    add(&["--".as_ref(), PYTHON_INSIDE.as_ref(), "-I".as_ref(), "main.py".as_ref()]);
    args
}

// ---------------------------------------------------------------- macOS
//
// If Python doesn't start under it, `unavailable` says so with Python's
// own first line of error, and nothing runs.

#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
#[cfg(target_os = "macos")]
const HINT: &str = "";
/// Where Python is looked for, Apple's own first: the Command Line
/// Tools', Homebrew's, python.org's. Not `/usr/bin/python3`, which only
/// looks for one of these, with more of the system than the profile gives.
#[cfg(target_os = "macos")]
const PYTHONS: [&str; 4] = ["/Library/Developer/CommandLineTools/usr/bin/python3", "/opt/homebrew/bin/python3", "/usr/local/bin/python3", "/Library/Frameworks/Python.framework/Versions/Current/bin/python3"];
/// What of the system a program may read and start: the system's
/// libraries and time zones, and the places a Python is installed in.
/// Nothing under `/Users`, and nothing that holds settings or keys.
#[cfg(target_os = "macos")]
const SYSTEM: [&str; 19] = [
    "/usr/lib",
    "/usr/share",
    "/System/Library",
    "/System/Cryptexes",
    "/System/Volumes/Preboot/Cryptexes",
    "/private/var/db/dyld",
    "/private/var/db/timezone",
    "/Library/Developer/CommandLineTools",
    "/Library/Frameworks/Python.framework",
    "/opt/homebrew/bin",
    "/opt/homebrew/lib",
    "/opt/homebrew/opt",
    "/opt/homebrew/Cellar",
    "/opt/homebrew/Frameworks",
    "/usr/local/bin",
    "/usr/local/lib",
    "/usr/local/opt",
    "/usr/local/Cellar",
    "/usr/local/Frameworks",
];

#[cfg(target_os = "macos")]
fn python3() -> Result<PathBuf, String> {
    first(&PYTHONS).ok_or_else(|| "Running Python needs python3, which isn't on this computer: Apple's Command Line Tools or Homebrew install it.".to_owned())
}

/// The command that runs `main.py` of the folder `run` under `sandbox-exec`.
#[cfg(target_os = "macos")]
fn sandbox(python: &Path, run: &Path) -> Result<Command, String> {
    let sandbox = first(&[SANDBOX_EXEC]).ok_or("Running Python needs the Mac's sandbox (sandbox-exec), which isn't on this computer.")?;
    let run = run.to_str().filter(|path| !path.contains(['"', '\\'])).ok_or("The folder for the program has a name the sandbox can't be told.")?;
    let mut command = Command::new(sandbox);
    command.arg("-p").arg(profile(run)).arg(python).args(["-I", "main.py"]);
    command.current_dir(run).env_clear().env("PATH", "/usr/bin:/bin").env("HOME", run).env("LANG", "en_US.UTF-8").env("PYTHONIOENCODING", "utf-8");
    Ok(command)
}

/// The sandbox's profile for a program whose folder is `run`. Everything
/// is refused but what is allowed here, the network with the rest: no
/// rule allows it.
#[cfg(target_os = "macos")]
fn profile(run: &str) -> String {
    let system: String = SYSTEM.iter().map(|path| format!(" (subpath \"{path}\")")).collect();
    // To reach a file a program looks at each folder above it, without
    // reading what else is in them: those of the system's places and of
    // its own folder, by name. No other file's existence can be asked.
    let mut above: Vec<String> = vec!["/".to_owned(), "/etc".to_owned(), "/tmp".to_owned(), "/var".to_owned()];
    for path in SYSTEM.iter().copied().chain([run]) {
        for folder in Path::new(path).ancestors().skip(1).filter_map(Path::to_str) {
            if !above.iter().any(|known| known == folder) {
                above.push(folder.to_owned());
            }
        }
    }
    let above: String = above.iter().map(|path| format!(" (literal \"{path}\")")).collect();
    format!(
        "(version 1)\n\
         (deny default)\n\
         ; Python, and what it starts: under these same rules, whatever it is.\n\
         (allow process-fork)\n\
         (allow process-exec{system})\n\
         (allow signal (target same-sandbox))\n\
         (allow sysctl-read)\n\
         ; The system's Python and libraries, to read and to load.\n\
         (allow file-read* file-map-executable{system})\n\
         (allow file-read* (literal \"/private/etc/localtime\") (literal \"/dev/null\") (literal \"/dev/urandom\") (literal \"/dev/random\"))\n\
         (allow file-write-data (literal \"/dev/null\"))\n\
         (allow file-read-metadata{above})\n\
         ; The root folder itself, read as a folder: the names in it and no more. Without it Python is\n\
         ; aborted as it starts, with no word of error (macOS 26).\n\
         (allow file-read-data (literal \"/\"))\n\
         ; The one folder it can write in.\n\
         (allow file-read* file-write* (subpath \"{run}\"))\n"
    )
}

// ------------------------------------------------------- anywhere else

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
const HINT: &str = "";

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn python3() -> Result<PathBuf, String> {
    Err("Running Python needs a Mac or a Linux computer: there is no sandbox to run it in here.".to_owned())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn sandbox(_: &Path, _: &Path) -> Result<Command, String> {
    Err("Running Python needs a Mac or a Linux computer: there is no sandbox to run it in here.".to_owned())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg>";

    /// Whether the sandbox starts here; a computer where it can't (no
    /// `bwrap`, no user namespaces) can't run these, and says so.
    fn here() -> bool {
        match unavailable() {
            None => true,
            Some(why) => {
                eprintln!("skipped, no sandbox here: {why}");
                false
            }
        }
    }

    fn ran(code: &str) -> Ran {
        sandboxed(code, python::TIME_LIMIT, &mut |_| {}).unwrap()
    }

    /// A journal in a folder of its own, under my real home folder when
    /// there is one to write in: where a real journal is.
    fn journal() -> (tempfile::TempDir, Journal) {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_dir());
        let dir = home.and_then(|home| tempfile::Builder::new().prefix(".todayd-test-").tempdir_in(home).ok()).unwrap_or_else(|| tempfile::tempdir().unwrap());
        std::fs::create_dir(dir.path().join("journal")).unwrap();
        let journal = Journal::open(&dir.path().join("journal")).unwrap();
        (dir, journal)
    }

    /// What a program tries, each answered `true` or the error's name.
    const CAN: &str = "import json, os, socket, subprocess, sys\ndef can(f):\n    try:\n        f()\n        return True\n    except Exception as e:\n        return type(e).__name__\n";

    fn seen(code: &str) -> serde_json::Value {
        let ran = ran(&format!("{CAN}{code}"));
        serde_json::from_str(ran.out.trim()).unwrap_or_else(|_| panic!("{ran:?}"))
    }

    #[test]
    fn the_arguments_name_all_that_is_in_the_sandbox() {
        let args: Vec<String> = bwrap_args(Path::new("/usr/bin/python3.99"), Path::new("/tmp/todayd-python-0/run")).iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
        let line = args.join(" ");
        assert!(line.starts_with("--unshare-all --die-with-parent --new-session --ro-bind /usr/bin/python3.99 /usr/bin/python3 --ro-bind /usr/lib /usr/lib "), "{line}");
        assert!(line.ends_with(" --dev /dev --bind /tmp/todayd-python-0/run /work --chdir /work --remount-ro /dev --remount-ro / -- /usr/bin/python3 -I main.py"), "{line}");
        // One folder is bound to write in, and nothing of the system but Python's part.
        assert_eq!(args.iter().filter(|arg| *arg == "--bind" || *arg == "--dev-bind").count(), 1);
        let sources: Vec<&str> = args.windows(2).filter(|pair| pair[0].starts_with("--ro-bind")).map(|pair| pair[1].as_str()).collect();
        assert!(sources.iter().all(|source| ["/usr/bin/python3.99", "/usr/lib", "/usr/lib64", "/lib", "/lib64", "/etc/ld.so.cache", "/etc/localtime", "/usr/share/zoneinfo"].contains(source)), "{sources:?}");
        assert!(!args.iter().any(|arg| arg == "--share-net" || arg == "--proc" || arg.contains("home")), "{line}");
    }

    #[test]
    fn a_program_prints_and_its_output_comes_back() {
        if !here() {
            return;
        }
        let (_dir, journal) = journal();
        let said = run(&journal, "2026-03-04", "import statistics\nprint('mean:', statistics.mean([2, 4, 9]))\nprint('한글')").unwrap();
        assert_eq!(said, "It ran to the end.\n<output>\nmean: 5\n한글\n</output>\n");
        let failed = run(&journal, "2026-03-04", "print('before')\n1 / 0").unwrap();
        assert!(failed.starts_with("It failed, with exit code 1.\n<output>\nbefore\n</output>\n<errors>\n") && failed.contains("ZeroDivisionError"), "{failed}");
        assert_eq!(run(&journal, "2026-03-04", "  "), Err("Give the program to run".to_owned()));
        // Nothing was written in the journal for either.
        assert_eq!(std::fs::read_dir(journal.root()).unwrap().count(), 0);
    }

    #[test]
    fn it_has_a_folder_of_its_own_almost_no_environment_and_no_input() {
        if !here() {
            return;
        }
        let seen = seen("print(json.dumps({'cwd': os.getcwd(), 'home': os.environ.get('HOME'), 'env': sorted(os.environ), 'files': sorted(os.listdir('.')), 'root': sorted(os.listdir('/')), 'stdin': sys.stdin.read(), 'pid': os.getpid(), 'sh': can(lambda: subprocess.run(['sh', '-c', 'true']))}))");
        assert_eq!((seen["cwd"].as_str(), seen["home"].as_str()), (Some("/work"), Some("/work")));
        assert_eq!(seen["files"], serde_json::json!(["main.py", "output"]));
        assert!(seen["env"].as_array().unwrap().iter().all(|key| ["HOME", "LANG", "LC_CTYPE", "PATH", "PWD", "PYTHONIOENCODING"].contains(&key.as_str().unwrap())), "{seen}");
        // The root holds only what the sandbox was given, and no process of mine is in sight; no shell to start.
        assert!(seen["root"].as_array().unwrap().iter().all(|name| ["dev", "etc", "lib", "lib64", "usr", "work"].contains(&name.as_str().unwrap())), "{seen}");
        assert_eq!((seen["stdin"].as_str(), seen["sh"].as_str()), (Some(""), Some("FileNotFoundError")));
        assert!(seen["pid"].as_u64().unwrap() <= 3, "{seen}");
    }

    #[test]
    fn it_has_no_network() {
        if !here() {
            return;
        }
        // A port of this computer's own that answers, and an address outside it.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = seen(&format!("print(json.dumps({{'local': can(lambda: socket.create_connection(('127.0.0.1', {port}), 3)), 'outside': can(lambda: socket.create_connection(('192.0.2.1', 443), 3)), 'name': can(lambda: socket.getaddrinfo('example.com', 443)), 'interfaces': [name for _, name in socket.if_nameindex()]}}))"));
        assert!(seen["local"] != true && seen["outside"] != true && seen["name"] != true, "{seen}");
        assert_eq!(seen["interfaces"], serde_json::json!(["lo"]));
    }

    #[test]
    fn it_reads_nothing_of_my_home_folder_or_the_journal() {
        if !here() {
            return;
        }
        let (dir, journal) = journal();
        std::fs::write(journal.root().join("2026-03-04.md"), "<!-- entry 09:00 -->\nThe kiln is booked for Friday.\n").unwrap();
        let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_owned());
        let day = journal.root().join("2026-03-04.md");
        let tried = serde_json::json!({ "home": home, "journal": journal.root(), "day": day, "above": dir.path().parent() });
        let seen = seen(&format!("p = json.loads({:?})\nprint(json.dumps({{'home': can(lambda: os.listdir(p['home'])), 'journal': can(lambda: os.listdir(p['journal'])), 'day': can(lambda: open(p['day']).read()), 'above': can(lambda: os.listdir(p['above'])), 'exists': os.path.exists(p['day']), 'homes': can(lambda: os.listdir('/home')), 'passwd': can(lambda: open('/etc/passwd').read()), 'proc': can(lambda: os.listdir('/proc/1'))}}))", tried.to_string()));
        for what in ["home", "journal", "day", "above", "homes", "passwd", "proc"] {
            assert_eq!(seen[what], "FileNotFoundError", "{what}: {seen}");
        }
        assert_eq!(seen["exists"], false);
    }

    #[test]
    fn it_writes_nowhere_but_its_folder() {
        if !here() {
            return;
        }
        let (dir, journal) = journal();
        let outside = dir.path().join("written.txt");
        let places = serde_json::json!([outside, journal.root().join("2026-03-04.md"), "/written.txt", "/tmp/written.txt", "/dev/shm/written.txt", "/usr/lib/written.txt", "/etc/written.txt", "/work/../written.txt"]);
        let seen = seen(&format!("places = json.loads({:?})\nprint(json.dumps({{'outside': [can(lambda: open(p, 'w').write('x')) for p in places], 'inside': can(lambda: open('more.txt', 'w').write('x')), 'output': can(lambda: open('output/more.txt', 'w').write('x'))}}))", places.to_string()));
        assert!(seen["outside"].as_array().unwrap().iter().all(|wrote| wrote != true), "{seen}");
        assert_eq!((&seen["inside"], &seen["output"]), (&serde_json::json!(true), &serde_json::json!(true)));
        assert!(!outside.exists() && std::fs::read_dir(journal.root()).unwrap().count() == 0);
        assert!(!Path::new("/tmp/written.txt").exists() && !Path::new("/dev/shm/written.txt").exists());
    }

    /// Whether a process whose command line holds `mark` is running.
    fn running(mark: &str) -> bool {
        std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|entry| std::fs::read(entry.path().join("cmdline")).is_ok_and(|line| String::from_utf8_lossy(&line).contains(mark)))
    }

    #[test]
    fn a_program_past_its_limit_is_killed_and_leaves_no_process() {
        if !here() {
            return;
        }
        let start = Instant::now();
        // It starts another of itself, in a session of its own, before it overstays.
        let code = "import subprocess, sys, time\nsubprocess.Popen([sys.executable, '-c', 'import time; time.sleep(600) # todayd-test-python-late-child'], start_new_session=True)\nprint('started', flush=True)\ntime.sleep(600) # todayd-test-python-late";
        let ran = sandboxed(code, Duration::from_millis(700), &mut |_| {}).unwrap();
        assert!(ran.timed_out && ran.code.is_none() && ran.out == "started\n" && start.elapsed() < Duration::from_secs(8), "{ran:?}");
        assert!(ran.for_model(Duration::from_secs(30)).starts_with("It was stopped after 30 seconds, unfinished."));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!running("todayd-test-python-late"));
        // One a program left running when it ended in time goes too, and its folder with it.
        let ran = ran_leaving("import subprocess, sys, os\nsubprocess.Popen([sys.executable, '-c', 'import time; time.sleep(600) # todayd-test-python-left'], start_new_session=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)\nos.makedirs('output/deep/er')\nos.chmod('output/deep', 0)\nprint('done')");
        assert_eq!((ran.0.code, ran.0.out.as_str()), (Some(0), "done\n"), "{ran:?}");
        std::thread::sleep(Duration::from_millis(300));
        assert!(!running("todayd-test-python-left") && !ran.1.exists(), "{ran:?}");
    }

    /// A run, and the folder it had (outside the sandbox).
    fn ran_leaving(code: &str) -> (Ran, PathBuf) {
        let mut folder = PathBuf::new();
        let ran = sandboxed(code, python::TIME_LIMIT, &mut |kept: &Path| folder = kept.parent().unwrap().to_owned()).unwrap();
        assert!(folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with("todayd-python-")));
        (ran, folder)
    }

    #[test]
    fn output_beyond_the_cut_is_cut_and_a_large_file_or_much_memory_stops_it() {
        if !here() {
            return;
        }
        let long = ran("import sys\nprint('x' * 100_000)\nprint('y' * 100_000, file=sys.stderr)");
        assert!(long.out.len() < python::MAX_OUTPUT + 100 && long.out.ends_with("x\n(the rest is left out)\n"), "{}", long.out.len());
        assert!(long.err.len() < python::MAX_OUTPUT + 100 && long.err.ends_with("y\n(the rest is left out)\n"), "{}", long.err.len());
        let large = ran("f = open('output/big', 'wb')\nfor _ in range(12):\n    f.write(b'x' * (1 << 20))\n    f.flush()\nprint('done')");
        assert!(large.code != Some(0) && !large.out.contains("done"), "{large:?}");
        let much = ran("try:\n    b = bytearray(3 << 30)\n    print('had it')\nexcept MemoryError:\n    print('refused')");
        assert_eq!(much.out, "refused\n", "{much:?}");
    }

    #[test]
    fn a_chart_is_kept_in_the_days_attachments_and_nothing_else_is() {
        if !here() {
            return;
        }
        let (_dir, journal) = journal();
        let code = format!("svg = {SVG:?}\nopen('output/rain by month.svg', 'w').write(svg)\nopen('output/words.png', 'w').write('only words')\nopen('output/huge.svg', 'w').write(svg + ' ' * (3 << 20))\nopen('output/notes.txt', 'w').write('kept nowhere')\nprint('drawn')");
        let said = run(&journal, "2026-03-04", &code).unwrap();
        assert!(said.starts_with("It ran to the end.\n<output>\ndrawn\n</output>\n"), "{said}");
        assert!(said.contains("output/rain by month.svg is kept: put this line in your answer where the chart goes, as it is: ![rain-by-month](attachments/2026-03-04/rain-by-month.svg) <!-- shown -->\n"), "{said}");
        assert!(said.contains("output/words.png isn't kept: it isn't an SVG or a PNG by its content.\n") && said.contains("output/huge.svg isn't kept: a chart of at most 2 MB, please.\n") && !said.contains("notes.txt"), "{said}");
        let kept: Vec<String> = std::fs::read_dir(journal.root().join("attachments/2026-03-04")).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(kept, ["rain-by-month.svg"]);
        assert_eq!(std::fs::read_to_string(journal.root().join("attachments/2026-03-04/rain-by-month.svg")).unwrap(), SVG);
        // Another of the same name is kept beside the first.
        let again = run(&journal, "2026-03-04", &format!("open('output/rain by month.svg', 'w').write({SVG:?} + '<!-- april -->')")).unwrap();
        assert!(again.contains("(attachments/2026-03-04/rain-by-month-2.svg)"), "{again}");
    }

    /// `output/` is the program's to write, so it may be anything by the
    /// time it is read: a link in its place, or in it, to a picture of
    /// mine is not followed into the journal.
    #[test]
    fn a_link_left_for_output_is_not_followed() {
        if !here() {
            return;
        }
        let (dir, journal) = journal();
        let mine = dir.path().join("mine");
        std::fs::create_dir(&mine).unwrap();
        std::fs::write(mine.join("portrait.svg"), SVG).unwrap();
        let said = run(&journal, "2026-03-04", &format!("import os\nos.rmdir('output')\nos.symlink({:?}, 'output')\nprint('linked')", mine.to_str().unwrap())).unwrap();
        assert_eq!(said, "It ran to the end.\n<output>\nlinked\n</output>\n");
        let said = run(&journal, "2026-03-04", &format!("import os\nos.symlink({:?}, 'output/portrait.svg')\nprint('linked')", mine.join("portrait.svg").to_str().unwrap())).unwrap();
        assert!(said.contains("output/portrait.svg isn't kept: it isn't a file.\n"), "{said}");
        assert!(!journal.root().join("attachments").exists() && mine.join("portrait.svg").exists());
    }
}

/// The Mac's sandbox as it is on this computer: these start Apple's
/// `sandbox-exec` and a Python, and say so and pass where there is none.
#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;

    fn here() -> bool {
        match unavailable() {
            None => true,
            Some(why) => {
                eprintln!("skipped, no sandbox here: {why}");
                false
            }
        }
    }

    /// What a program tries, each answered `true` or the error's name.
    const CAN: &str = "import json, os, socket, subprocess, sys\ndef can(f):\n    try:\n        f()\n        return True\n    except Exception as e:\n        return type(e).__name__\n";

    fn seen(code: &str) -> serde_json::Value {
        let ran = sandboxed(&format!("{CAN}{code}"), python::TIME_LIMIT, &mut |_| {}).unwrap();
        serde_json::from_str(ran.out.trim()).unwrap_or_else(|_| panic!("{ran:?}"))
    }

    /// A journal under my real home folder, where a real one is.
    fn journal() -> (tempfile::TempDir, Journal) {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_dir());
        let dir = home.and_then(|home| tempfile::Builder::new().prefix(".todayd-test-").tempdir_in(home).ok()).unwrap_or_else(|| tempfile::tempdir().unwrap());
        std::fs::create_dir(dir.path().join("journal")).unwrap();
        let journal = Journal::open(&dir.path().join("journal")).unwrap();
        (dir, journal)
    }

    #[test]
    fn the_profile_refuses_all_but_what_it_names() {
        let profile = profile("/private/var/folders/x/T/todayd-python-0/run");
        assert!(profile.starts_with("(version 1)\n(deny default)\n"), "{profile}");
        assert!(profile.contains("(allow file-read* file-write* (subpath \"/private/var/folders/x/T/todayd-python-0/run\"))\n"));
        // No rule for the network, and nothing of mine by name: the one folder it reads whole outside the system's is its own.
        assert!(!profile.contains("network") && !profile.contains("/Users") && !profile.contains("(allow default)"), "{profile}");
        assert!(profile.contains("(allow file-read-data (literal \"/\"))\n"));
    }

    #[test]
    fn a_program_runs_in_a_folder_of_its_own_with_no_input() {
        if !here() {
            return;
        }
        let (_dir, journal) = journal();
        let said = run(&journal, "2026-03-04", "import statistics\nprint('mean:', statistics.mean([2, 4, 9]))\nprint('한글')").unwrap();
        assert_eq!(said, "It ran to the end.\n<output>\nmean: 5\n한글\n</output>\n");
        assert_eq!(std::fs::read_dir(journal.root()).unwrap().count(), 0);
        let seen = seen("print(json.dumps({'cwd': os.getcwd(), 'home': os.environ.get('HOME'), 'env': sorted(os.environ), 'files': sorted(os.listdir('.')), 'stdin': sys.stdin.read(), 'sh': can(lambda: subprocess.run(['/bin/sh', '-c', 'true'], check=True))}))");
        let cwd = seen["cwd"].as_str().unwrap();
        assert!(cwd.ends_with("/run") && cwd.contains("/todayd-python-") && seen["home"] == cwd, "{seen}");
        assert_eq!(seen["files"], serde_json::json!(["main.py", "output"]));
        assert!(seen["env"].as_array().unwrap().iter().all(|key| ["HOME", "LANG", "LC_CTYPE", "PATH", "PWD", "PYTHONIOENCODING", "__CF_USER_TEXT_ENCODING"].contains(&key.as_str().unwrap())), "{seen}");
        // No input, and no shell to start.
        assert_eq!((seen["stdin"].as_str(), seen["sh"].as_str()), (Some(""), Some("PermissionError")));
    }

    #[test]
    fn it_has_no_network() {
        if !here() {
            return;
        }
        // A port of this computer's own that answers, and an address outside it.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = seen(&format!("print(json.dumps({{'local': can(lambda: socket.create_connection(('127.0.0.1', {port}), 3)), 'outside': can(lambda: socket.create_connection(('192.0.2.1', 443), 3)), 'name': can(lambda: socket.getaddrinfo('example.com', 443)), 'listen': can(lambda: socket.socket().bind(('127.0.0.1', 0))), 'curl': can(lambda: subprocess.run(['/usr/bin/curl', '-s', 'http://127.0.0.1:{port}/'], check=True))}}))"));
        for what in ["local", "outside", "name", "listen", "curl"] {
            assert!(seen[what] != true, "{what}: {seen}");
        }
    }

    #[test]
    fn it_reads_nothing_of_my_home_folder_or_the_journal_and_writes_nowhere_but_its_folder() {
        if !here() {
            return;
        }
        let (dir, journal) = journal();
        let day = journal.root().join("2026-03-04.md");
        std::fs::write(&day, "<!-- entry 09:00 -->\nThe kiln is booked for Friday.\n").unwrap();
        let home = std::env::var("HOME").unwrap();
        let outside = dir.path().join("written.txt");
        let tried = serde_json::json!({ "home": home, "journal": journal.root(), "day": day, "above": dir.path().parent(), "places": [outside, journal.root().join("2026-03-05.md"), "/written.txt", "/tmp/todayd-test-written.txt", "/usr/local/todayd-test-written.txt", "../written.txt"] });
        let seen = seen(&format!("p = json.loads({:?})\nprint(json.dumps({{'home': can(lambda: os.listdir(p['home'])), 'journal': can(lambda: os.listdir(p['journal'])), 'day': can(lambda: open(p['day']).read()), 'known': can(lambda: os.stat(p['day'])), 'above': can(lambda: os.listdir('..')), 'users': can(lambda: os.listdir('/Users')), 'tmp': can(lambda: os.listdir('/tmp')), 'passwd': can(lambda: open('/etc/passwd').read()), 'wrote': [can(lambda: open(place, 'w').write('x')) for place in p['places']], 'inside': can(lambda: open('more.txt', 'w').write('x')), 'output': can(lambda: open('output/more.txt', 'w').write('x'))}}))", tried.to_string()));
        for what in ["home", "journal", "day", "known", "above", "users", "tmp", "passwd"] {
            assert_eq!(seen[what], "PermissionError", "{what}: {seen}");
        }
        assert!(seen["wrote"].as_array().unwrap().iter().all(|wrote| wrote != true), "{seen}");
        assert_eq!((&seen["inside"], &seen["output"]), (&serde_json::json!(true), &serde_json::json!(true)));
        assert!(!outside.exists() && std::fs::read_dir(journal.root()).unwrap().count() == 1 && !Path::new("/tmp/todayd-test-written.txt").exists());
    }

    /// Whether a process whose command line holds `mark` is running.
    fn running(mark: &str) -> bool {
        Command::new("/usr/bin/pgrep").args(["-f", mark]).output().is_ok_and(|found| found.status.success())
    }

    #[test]
    fn a_program_past_its_limit_is_killed_with_what_it_started() {
        if !here() {
            return;
        }
        let start = Instant::now();
        let code = "import subprocess, sys, time\nsubprocess.Popen([sys.executable, '-c', 'import time; time.sleep(600) # todayd-test-python-mac-child'])\nprint('started', flush=True)\ntime.sleep(600) # todayd-test-python-mac-late";
        let ran = sandboxed(code, Duration::from_millis(1500), &mut |_| {}).unwrap();
        assert!(ran.timed_out && ran.code.is_none() && ran.out == "started\n" && start.elapsed() < Duration::from_secs(8), "{ran:?}");
        // What it started is no child of ours to wait for: the system takes a moment to end it.
        let gone = || !running("todayd-test-python-mac-late") && !running("todayd-test-python-mac-child");
        let waited = Instant::now();
        while !gone() && waited.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(gone(), "left running after {:?}", waited.elapsed());
    }
}

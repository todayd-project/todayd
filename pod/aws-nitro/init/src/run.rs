//! `todayd-run-python`: runs the agent's Python program as a user of its own
//! with no network, in a private pod's guest (docs/areas/private-pod.md,
//! "The agent's Python, as built"; docs/epics/private-pod-sessions.md, Q1).
//!
//! The pod holds my key and my journal in plain text, and the program is
//! written by a model that has read the web. So the pod doesn't run it
//! itself: it runs this, which is root's with the setuid bit and the pod's
//! group alone may start (`pod/aws-nitro/build-image.sh` sets both; in Docker
//! it is an ordinary file and refuses). The boundary is the guest's kernel:
//!
//! - **another user** (`UID`): the journal and the pod's data are the pod's
//!   user's alone (the init mounts the volumes 0700), so are the pod's
//!   memory and its attestation device;
//! - **no network**: a network namespace of its own, with nothing in it, not
//!   even a loopback that is up. The pod's own ports aren't in reach either;
//! - **no other process in sight**: a PID namespace with its own `/proc`.
//!   When the program ends, or the pod kills this at the time limit, the
//!   kernel ends whatever it started;
//! - **nowhere else to write**: `/tmp` is a small tmpfs of its own that goes
//!   with the run, holding only the run's folder. In that folder it may
//!   write under `output/`, which the pod made for it;
//! - `input/`, the file I added as the pod laid it out, is bound there
//!   read-only: the folder it is in can't be entered by this user.
//!
//!   todayd-run-python <folder> [<input>]   runs <folder>/main.py
//!   todayd-run-python --clear <folder>     removes what a run left in <folder>/output
//!
//! The second is because the program's files are its user's, and the pod
//! can't remove a folder of them: it is done as that user.

use std::{
    ffi::{CString, OsString},
    fs, io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt, fs::PermissionsExt},
    path::{Path, PathBuf},
};

/// The program's user and group in the guest. The pod's is 1000 and the
/// embedding service's 1001; `pod/Dockerfile` names it `todayd-python`.
const UID: libc::uid_t = 1002;
const GID: libc::gid_t = 1002;
const PYTHON: &str = "/usr/bin/python3";
/// Where the pod makes a run's folder: the only place this works on.
const TMP: &str = "/tmp";
/// The run's own `/tmp`. In memory, so small.
const TMP_OPTIONS: &str = "size=16m,mode=1777";

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [flag, folder] if flag == "--clear" => clear(Path::new(folder)),
        [folder] if folder != "--clear" => run(Path::new(folder), None),
        [folder, input] => run(Path::new(folder), Some(Path::new(input))),
        _ => Err(io::Error::other("todayd-run-python <folder> [<input>] | --clear <folder>")),
    };
    // `run` ends the process itself; only a failure comes back.
    if let Err(e) = result {
        eprintln!("todayd-run-python: {e}");
        std::process::exit(125);
    }
}

fn sys(result: libc::c_int, what: &str) -> io::Result<()> {
    if result == -1 {
        let e = io::Error::last_os_error();
        return Err(io::Error::new(e.kind(), format!("{what}: {e}")));
    }
    Ok(())
}

fn cstring(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| io::Error::other("a NUL in a path"))
}

fn mount(source: &Path, target: &Path, fstype: &str, flags: libc::c_ulong, data: &str) -> io::Result<()> {
    let (source, target_c) = (cstring(source)?, cstring(target)?);
    let (fstype, data) = (cstring(Path::new(fstype))?, cstring(Path::new(data))?);
    let result = unsafe { libc::mount(source.as_ptr(), target_c.as_ptr(), fstype.as_ptr(), flags, data.as_ptr().cast()) };
    sys(result, &format!("mount {}", target.display()))
}

/// A run's folder is a folder right under `/tmp`, made by whoever started
/// this: nothing else is worked on with root's rights.
fn checked(folder: &Path) -> io::Result<PathBuf> {
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::Error::other("it isn't root's with the setuid bit here, so it can't run a program as another user"));
    }
    let meta = fs::symlink_metadata(folder)?;
    if folder.parent() != Some(Path::new(TMP)) || !meta.is_dir() || meta.uid() != unsafe { libc::getuid() } {
        return Err(io::Error::other(format!("{} isn't a folder of yours in {TMP}", folder.display())));
    }
    Ok(folder.to_path_buf())
}

/// Root's rights given up for good, for the program's user.
fn become_the_user() -> io::Result<()> {
    sys(unsafe { libc::setgroups(0, std::ptr::null()) }, "setgroups")?;
    sys(unsafe { libc::setgid(GID) }, "setgid")?;
    sys(unsafe { libc::setuid(UID) }, "setuid")?;
    sys(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }, "no new privileges")
}

fn run(folder: &Path, input: Option<&Path>) -> io::Result<()> {
    let folder = checked(folder)?;
    if let Some(input) = input {
        if !input.is_absolute() || !fs::metadata(input)?.is_dir() {
            return Err(io::Error::other(format!("{} isn't a folder", input.display())));
        }
    }
    sys(unsafe { libc::unshare(libc::CLONE_NEWNS | libc::CLONE_NEWNET | libc::CLONE_NEWPID | libc::CLONE_NEWIPC) }, "unshare")?;
    // What is mounted from here on is this run's alone.
    mount(Path::new(""), Path::new("/"), "", libc::MS_REC | libc::MS_PRIVATE, "")?;
    let held = fs::File::open(&folder)?;
    mount(Path::new("tmpfs"), Path::new(TMP), "tmpfs", libc::MS_NOSUID | libc::MS_NODEV, TMP_OPTIONS)?;
    fs::create_dir(&folder)?;
    let through = PathBuf::from(format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&held)));
    mount(&through, &folder, "", libc::MS_BIND, "")?;
    drop(held);
    if let Some(input) = input {
        let at = folder.join("input");
        mount(input, &at, "", libc::MS_BIND, "")?;
        let read_only = libc::MS_BIND | libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC;
        mount(Path::new(""), &at, "", read_only, "")?;
    }

    // The child reads its end to learn whether this process is still there.
    let mut alive = [0 as libc::c_int; 2];
    sys(unsafe { libc::pipe2(alive.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) }, "pipe")?;
    let child = unsafe { libc::fork() };
    sys(child, "fork")?;
    if child == 0 {
        unsafe { libc::close(alive[1]) };
        let e = first_of_its_namespace(&folder, alive[0]).unwrap_err();
        eprintln!("todayd-run-python: {e}");
        std::process::exit(125);
    }
    // This one only waits, with root given up. It stays whoever started it
    // by its real user, so the pod can kill it at the time limit; and it is
    // the program's user in effect, since the kernel lets the signal of its
    // death through to the child only between processes of one user.
    unsafe { libc::close(alive[0]) };
    sys(unsafe { libc::setgroups(0, std::ptr::null()) }, "setgroups")?;
    sys(unsafe { libc::setresgid(GID, GID, GID) }, "setresgid")?;
    sys(unsafe { libc::setresuid(libc::getuid(), UID, UID) }, "setresuid")?;
    std::process::exit(wait_for(child, false));
}

/// PID 1 of the run's namespace: gives up root, starts Python and waits for
/// it. When this exits the kernel kills everything else in the namespace,
/// so nothing the program started outlives it.
fn first_of_its_namespace(folder: &Path, alive: libc::c_int) -> io::Result<()> {
    // The namespace's own: the guest's other processes aren't in it.
    mount(Path::new("proc"), Path::new("/proc"), "proc", libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, "")?;
    // Short of memory, the kernel ends the program before the pod.
    let _ = fs::write("/proc/self/oom_score_adj", "1000");
    become_the_user()?;
    // Set after the change of user, which clears it; and the parent may
    // have gone before it was set.
    sys(unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) }, "parent death signal")?;
    let mut byte = 0u8;
    if unsafe { libc::read(alive, (&mut byte as *mut u8).cast(), 1) } == 0 {
        std::process::exit(125);
    }
    std::env::set_current_dir(folder)?;
    let python = unsafe { libc::fork() };
    sys(python, "fork")?;
    if python == 0 {
        let program = cstring(Path::new(PYTHON))?;
        let args = [program.clone(), cstring(Path::new("-I"))?, cstring(Path::new("main.py"))?];
        let argv = [args[0].as_ptr(), args[1].as_ptr(), args[2].as_ptr(), std::ptr::null()];
        // The environment is the pod's for the run: PATH, HOME and LANG.
        unsafe { libc::execv(program.as_ptr(), argv.as_ptr()) };
        return Err(io::Error::other(format!("{PYTHON}: {}", io::Error::last_os_error())));
    }
    std::process::exit(wait_for(python, true));
}

/// Waits for `pid` and gives its exit code, or 128 and its signal's number.
/// With `any`, reaps the others that end meanwhile (PID 1's work).
fn wait_for(pid: libc::pid_t, any: bool) -> i32 {
    loop {
        let mut status = 0;
        let reaped = unsafe { libc::waitpid(if any { -1 } else { pid }, &mut status, 0) };
        if reaped == -1 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return 125;
        }
        if reaped == pid {
            return if libc::WIFEXITED(status) { libc::WEXITSTATUS(status) } else { 128 + libc::WTERMSIG(status) };
        }
    }
}

/// Removes what a run left under `<folder>/output`, as the program's user.
fn clear(folder: &Path) -> io::Result<()> {
    let folder = checked(folder)?;
    become_the_user()?;
    for entry in fs::read_dir(folder.join("output"))?.flatten() {
        remove(&entry.path());
    }
    Ok(())
}

fn remove(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    if !meta.is_dir() {
        let _ = fs::remove_file(path);
        return;
    }
    // A folder the program closed to itself.
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        remove(&entry.path());
    }
    let _ = fs::remove_dir(path);
}

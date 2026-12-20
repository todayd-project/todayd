//! PID 1 of a pod's AWS Nitro Sandbox (docs/areas/private-pod.md). The
//! guest runs Amazon's kernel, which has its drivers as modules, and boots
//! from a small initrd that holds this init and those drivers. The image's
//! files are on a read-only disk checked by dm-verity: only the kernel, the
//! initrd and the command line are measured, so the disk's root hash is on
//! the command line, and a block the parent changed is refused when it is
//! read. The init:
//!
//! - loads the drivers the initrd lists in `/modules/order`, opens
//!   `/dev/vda` through dm-verity, mounts it and makes it the root;
//! - mounts `/proc`, `/sys`, `/dev`, and a tmpfs for `/tmp` and `/run` (the
//!   root filesystem is read-only);
//! - brings up `lo` and `eth0` (address, default route, MTU) and the
//!   resolvers;
//! - makes each of the image's volumes (`/journal`, `/data`) a tmpfs: a
//!   sandbox has no lasting disk, and what must last goes to the store;
//! - runs the image's entrypoint and command as its user, with its env,
//!   from the image's own config, which `pod/aws-nitro/build-image.sh` puts
//!   at `/etc/todayd-image.json` (what Docker would do for a container);
//! - reaps every process, and on SIGINT or SIGTERM sends the pod SIGTERM and
//!   waits;
//! - when the pod has exited, powers the guest off, which ends Firecracker.
//!
//! Settings come from the kernel's command line, which the kernel hands to
//! PID 1 as environment variables (`build-image.sh` writes them):
//!
//! - `todayd_verity` (`<data blocks>,<root hash>,<salt>`): what dm-verity
//!   needs to open the image's disk;
//! - `todayd_ip` (`192.0.2.2/24`) and `todayd_gw`: `eth0`'s address and the
//!   default route, which that kernel's own `ip=` can't set (the network
//!   driver isn't loaded yet when it would);
//! - `todayd_cmd`: a command to run instead of the image's, words split on
//!   commas (`nitro-pod check` boots with `todayd_cmd=check-network`);
//! - `todayd_memory=<seconds>`: a line on the console that often with the
//!   guest's memory and each process's share. Nothing can be run in a
//!   sandbox to look, so this is how its memory is measured.
//!
//! And if the image has `/etc/todayd-beside.json`, the image config of a
//! second service with the folder it lives in, that service runs beside the
//! pod, in that folder as its root (the model for search by meaning). It
//! runs only while it is used (docs/epics/private-pod-memory.md, PM-2): the
//! pod touches `WAKE_FILE` before each call, the init starts the service
//! when the file is newer than its last start or end, and stops it three
//! minutes after the file was last touched. Killed for memory, it starts
//! again at the next thing to embed, not at once.

use std::{
    collections::BTreeMap,
    ffi::CString,
    fs, io,
    net::Ipv4Addr,
    os::fd::AsRawFd,
    os::unix::process::CommandExt,
    path::Path,
    process::Command,
    time::{Duration, Instant, SystemTime},
};

use serde::Deserialize;

const IMAGE_CONFIG: &str = "/etc/todayd-image.json";
const BESIDE_CONFIG: &str = "/etc/todayd-beside.json";
/// In the sandbox's initrd: the drivers, and `order`, their file names in
/// the order to load them.
const MODULES: &str = "/modules";
/// The image's disk in a sandbox, and where it is mounted before it is the root.
const IMAGE_DISK: &str = "/dev/vda";
const IMAGE_MOUNT: &str = "/sysroot";
const ATTESTATION_DEVICE: &str = "/dev/nsm";
const VERITY_BLOCK: u64 = 4096;
/// Public resolvers: the guest can't reach the host's (the metadata
/// server's address is closed to it).
const RESOLVERS: [&str; 2] = ["1.1.1.1", "8.8.8.8"];
/// As the host's tap device (`nitro-pod`).
const MTU: i32 = 1380;
/// Between SIGTERM and SIGKILL; the pod takes up to 5 s to sync its storage.
const STOP_GRACE: Duration = Duration::from_secs(10);
const DEFAULT_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
/// The pod touches this before it calls the service beside it (its
/// `TODAYD_EMBED_WAKE`); a folder of the pod's own under `/run`.
const WAKE_DIR: &str = "/run/todayd-embed";
const WAKE_FILE: &str = "/run/todayd-embed/wanted";
/// How long the service beside stays up after it was last wanted, or
/// `None`: started at boot and never stopped for being unused (PM-17). At
/// 1 GB a sandbox holds it awake (PM-15) and costs the same either way,
/// while a search after a sleep was answered by words alone. The sleep
/// (PM-2) is kept for a smaller sandbox: `Some(3 minutes)` was its time (a
/// sandbox idle for ten minutes is ended by its host; a cold start is about
/// a second, PM-1).
const AWAKE_FOR: Option<Duration> = None;
/// How often the init looks at `WAKE_FILE` while the pod runs.
const TICK: Duration = Duration::from_millis(250);

/// The fields of `docker inspect`'s `.Config` the init uses.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ImageConfig {
    env: Option<Vec<String>>,
    user: Option<String>,
    entrypoint: Option<Vec<String>>,
    cmd: Option<Vec<String>>,
    working_dir: Option<String>,
    volumes: Option<BTreeMap<String, serde_json::Value>>,
}

/// A second service, run beside the pod with `root` as its root folder.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Beside {
    root: String,
    config: ImageConfig,
}

#[derive(Debug, PartialEq)]
struct User {
    uid: u32,
    gid: u32,
    home: String,
    groups: Vec<u32>,
}

fn log(message: &str) {
    eprintln!("todayd-init: {message}");
}

fn main() {
    if std::process::id() != 1 {
        eprintln!("todayd-init is the init of a pod's Nitro Sandbox; it runs as PID 1 only.");
        std::process::exit(2);
    }
    // Signals are taken with sigwaitinfo below, so they stay blocked here;
    // the pod is given an empty mask before it starts (`setup`).
    let signals = block_signals();
    // Ctrl+Alt+Del becomes a SIGINT to PID 1 instead of an instant reboot.
    unsafe { libc::reboot(libc::RB_DISABLE_CAD) };

    let (pid, beside) = match setup() {
        Ok(started) => started,
        Err(e) => {
            log(&format!("can't start the pod: {e}"));
            power_off();
        }
    };
    wait_for(pid, beside, &signals);
    power_off();
}

/// The service beside the pod, and whether it runs (PM-2).
struct Asleep {
    config: ImageConfig,
    user: User,
    root: String,
    tz: Option<String>,
    /// Its pid while it runs, and whether the init asked it to stop.
    pid: Option<(i32, bool)>,
    /// When it was last started, and when it last ended.
    started: Option<SystemTime>,
    ended: Option<SystemTime>,
}

/// What to do with the service beside, from when it was last wanted (the
/// wake file's time), now, and its last start and end; `awake_for` as
/// `AWAKE_FOR`.
#[derive(Debug, PartialEq)]
enum Next {
    Start,
    Stop,
    Leave,
}

fn next(awake_for: Option<Duration>, wanted: Option<SystemTime>, now: SystemTime, running: bool, started: Option<SystemTime>, ended: Option<SystemTime>) -> Next {
    let since = started.max(ended);
    match (running, awake_for) {
        // Up a while, and not wanted for a while.
        (true, Some(awake_for)) => {
            let older = |at: Option<SystemTime>| at.is_none_or(|at| now.duration_since(at).is_ok_and(|d| d >= awake_for));
            if older(started) && older(wanted) { Next::Stop } else { Next::Leave }
        }
        // Never stopped for being unused.
        (true, None) => Next::Leave,
        // Always up: started at boot, before anything wants it.
        (false, None) if since.is_none() => Next::Start,
        // Wanted since it last started or ended: a kill isn't answered by
        // starting it at once, only when something is to embed again.
        (false, _) => {
            if wanted.is_some_and(|w| since.is_none_or(|s| w > s)) { Next::Start } else { Next::Leave }
        }
    }
}

impl Asleep {
    fn look(&mut self) {
        let wanted = fs::metadata(WAKE_FILE).and_then(|m| m.modified()).ok();
        let now = SystemTime::now();
        match next(AWAKE_FOR, wanted, now, self.pid.is_some(), self.started, self.ended) {
            Next::Start => match start(&self.config, &self.user, Some(&self.root), None, self.tz.clone()) {
                Ok(pid) => {
                    self.pid = Some((pid, false));
                    self.started = Some(now);
                }
                Err(e) => {
                    log(&format!("can't start the service beside the pod: {e}"));
                    self.ended = Some(now);
                }
            },
            Next::Stop => {
                if let Some((pid, stopping)) = self.pid.as_mut()
                    && !*stopping
                {
                    log(&format!("the service beside the pod unused for {} s: stopping it", AWAKE_FOR.unwrap_or_default().as_secs()));
                    // Its own session (`start`): the group is its pid.
                    unsafe { libc::kill(-*pid, libc::SIGTERM) };
                    *stopping = true;
                }
            }
            Next::Leave => {}
        }
    }

    /// `pid` has ended with `status`; whether it was this service.
    fn ended(&mut self, pid: i32, status: libc::c_int) -> bool {
        let Some((running, stopping)) = self.pid else { return false };
        if running != pid {
            return false;
        }
        if !stopping {
            log(&format!("the service beside the pod ended by itself ({}): started again at the next thing to embed", describe(status).trim_start_matches("the pod ")));
        }
        self.pid = None;
        self.ended = Some(SystemTime::now());
        true
    }
}

/// Everything up to the pod running; returns its pid, and the service
/// beside it, which the first look starts (`next`).
fn setup() -> io::Result<(i32, Option<Asleep>)> {
    let verity = std::env::var("todayd_verity").map_err(|_| io::Error::other("no todayd_verity on the command line"))?;
    root_from_disk(&parse_verity(&verity).map_err(io::Error::other)?)?;
    mount_system()?;
    console();
    let config: ImageConfig = serde_json::from_str(&fs::read_to_string(IMAGE_CONFIG)?)
        .map_err(|e| io::Error::other(format!("{IMAGE_CONFIG}: {e}")))?;
    let user = user_of(&config, "")?;

    // A confidential sandbox's attestation device is root's as it comes;
    // the pod asks it for its documents (pod/src/nsm.rs). Nobody else in
    // the guest gets to.
    if Path::new(ATTESTATION_DEVICE).exists() {
        std::os::unix::fs::chown(ATTESTATION_DEVICE, Some(user.uid), Some(user.gid))?;
        fs::set_permissions(ATTESTATION_DEVICE, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    }

    let name = "pod";
    sys(unsafe { libc::sethostname(name.as_ptr().cast(), name.len()) }, "sethostname")?;
    let address = match std::env::var("todayd_ip") {
        Ok(ip) => Some(parse_address(&ip).map_err(io::Error::other)?),
        Err(_) => None,
    };
    let gateway = match std::env::var("todayd_gw") {
        Ok(gw) => Some(gw.parse::<Ipv4Addr>().map_err(|_| io::Error::other(format!("todayd_gw: {gw} isn't an address")))?),
        Err(_) => None,
    };
    network(MTU, address, gateway)?;
    resolvers()?;
    let paths = config.volumes.as_ref().map(|v| v.keys().cloned().collect()).unwrap_or_default();
    volumes_in_memory(paths, &user)?;
    let mut config = config;

    let tz = std::env::var("TZ").ok();
    let mut asleep = None;
    if Path::new(BESIDE_CONFIG).exists() {
        let beside: Beside = serde_json::from_str(&fs::read_to_string(BESIDE_CONFIG)?)
            .map_err(|e| io::Error::other(format!("{BESIDE_CONFIG}: {e}")))?;
        // The folders are the image's: its root may be read-only.
        for dir in ["proc", "sys", "dev"] {
            let target = format!("{}/{dir}", beside.root);
            mount(&format!("/{dir}"), &target, "", libc::MS_BIND, "")?;
        }
        let beside_user = user_of(&beside.config, &beside.root)?;
        // Where the pod says it wants the service: its own folder.
        fs::create_dir_all(WAKE_DIR)?;
        std::os::unix::fs::chown(WAKE_DIR, Some(user.uid), Some(user.gid))?;
        fs::set_permissions(WAKE_DIR, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        config.env.get_or_insert_with(Vec::new).push(format!("TODAYD_EMBED_WAKE={WAKE_FILE}"));
        asleep = Some(Asleep { config: beside.config, user: beside_user, root: beside.root, tz: tz.clone(), pid: None, started: None, ended: None });
    }
    let command_override = std::env::var("todayd_cmd").ok();
    let pid = start(&config, &user, None, command_override.as_deref(), tz)?;
    if let Some(seconds) = std::env::var("todayd_memory").ok().and_then(|s| s.parse::<u64>().ok()).filter(|s| *s > 0) {
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(seconds));
            log(&memory_line());
        });
    }
    Ok((pid, asleep))
}

/// The guest's memory now, from `/proc`.
fn memory_line() -> String {
    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut processes = Vec::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(status) = fs::read_to_string(entry.path().join("status")) {
                processes.push(status);
            }
        }
    }
    memory_summary(&meminfo, &processes)
}

/// One line from `/proc/meminfo` and each process's `/proc/<pid>/status`:
/// the whole, what is free to use, what the tmpfs volumes hold, then the
/// processes, largest first. Kernel threads have no memory of their own
/// and are left out.
fn memory_summary(meminfo: &str, processes: &[String]) -> String {
    let field = |text: &str, name: &str| -> Option<u64> {
        text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(':')?.split_whitespace().next()?.parse().ok())
    };
    let megabytes = |kilobytes: u64| (kilobytes + 512) / 1024;
    let of = |name: &str| megabytes(field(meminfo, name).unwrap_or(0));
    let mut sizes: Vec<(u64, String)> = processes
        .iter()
        .filter_map(|status| {
            let name = status.lines().find_map(|line| line.strip_prefix("Name:"))?.trim().to_string();
            Some((field(status, "VmRSS")?, name))
        })
        .collect();
    sizes.sort_by(|a, b| b.cmp(a));
    let sizes: Vec<String> = sizes.iter().map(|(kilobytes, name)| format!("{name} {}", megabytes(*kilobytes))).collect();
    format!(
        "memory in MB: {} in all, {} available, {} in volumes; {}",
        of("MemTotal"), of("MemAvailable"), of("Shmem"), sizes.join(", ")
    )
}

/// The image's user, from the `passwd` and `group` under `root`.
fn user_of(config: &ImageConfig, root: &str) -> io::Result<User> {
    resolve_user(
        config.user.as_deref().unwrap_or(""),
        &fs::read_to_string(format!("{root}/etc/passwd")).unwrap_or_default(),
        &fs::read_to_string(format!("{root}/etc/group")).unwrap_or_default(),
    )
    .map_err(io::Error::other)
}

/// Runs an image's entrypoint and command as its user, with its env, in
/// `root` as its root folder if given; returns its pid.
fn start(config: &ImageConfig, user: &User, root: Option<&str>, command_override: Option<&str>, tz: Option<String>) -> io::Result<i32> {
    let argv = argv(config, command_override);
    let Some((program, args)) = argv.split_first() else {
        return Err(io::Error::other("the image has no entrypoint or command"));
    };
    let env = environment(config, user, tz);
    log(&format!("starting {} as uid {}{}", argv.join(" "), user.uid, root.map(|r| format!(" in {r}")).unwrap_or_default()));
    let dir = config.working_dir.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| "/".into());
    let mut command = Command::new(program);
    command.args(args).env_clear().envs(env);
    // With a root of its own, the folder is entered after the chroot below.
    if root.is_none() {
        command.current_dir(&dir);
    }
    let (uid, gid, groups) = (user.uid, user.gid, user.groups.clone());
    let (root, dir) = (root.map(cstring), cstring(&dir));
    unsafe {
        command.pre_exec(move || {
            // A child inherits the blocked signals, and std's Command doesn't
            // reset them: with SIGTERM blocked, the pod would never stop.
            let mut none: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut none);
            sys(libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut()), "sigprocmask")?;
            sys(libc::setsid(), "setsid")?;
            if let Some(root) = &root {
                sys(libc::chroot(root.as_ptr()), "chroot")?;
                sys(libc::chdir(dir.as_ptr()), "chdir")?;
            }
            sys(libc::setgroups(groups.len(), groups.as_ptr()), "setgroups")?;
            sys(libc::setgid(gid), "setgid")?;
            sys(libc::setuid(uid), "setuid")?;
            Ok(())
        });
    }
    let child = command.spawn()?;
    Ok(child.id() as i32)
}

/// The kernel opens `/dev/console` for PID 1 before any `/dev` is mounted,
/// and in an initrd finds none: what the init and the pod print would go
/// nowhere. Opened again once `/dev` is there.
fn console() {
    let console = cstring("/dev/console");
    let fd = unsafe { libc::open(console.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
    if fd >= 0 {
        for standard in 0..3 {
            unsafe { libc::dup2(fd, standard) };
        }
        if fd > 2 {
            unsafe { libc::close(fd) };
        }
    }
}

/// What dm-verity needs to open the image's disk, from the measured command
/// line: the count of data blocks (the hash tree follows them on the same
/// disk), the root hash and the salt, both in hex.
#[derive(Debug, PartialEq)]
struct Verity {
    blocks: u64,
    root_hash: String,
    salt: String,
}

fn parse_verity(text: &str) -> Result<Verity, String> {
    let bad = || format!("todayd_verity: {text} isn't <data blocks>,<root hash>,<salt>");
    let hex = |s: &str| !s.is_empty() && s.len() % 2 == 0 && s.bytes().all(|b| b.is_ascii_hexdigit());
    let mut parts = text.split(',');
    let (Some(blocks), Some(root_hash), Some(salt), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(bad());
    };
    let blocks: u64 = blocks.parse().ok().filter(|b| *b > 0).ok_or_else(bad)?;
    if root_hash.len() != 64 || !hex(root_hash) || !hex(salt) {
        return Err(bad());
    }
    Ok(Verity { blocks, root_hash: root_hash.into(), salt: salt.into() })
}

/// The table line of a dm-verity target (the kernel's
/// Documentation/admin-guide/device-mapper/verity.rst): version 1, the data
/// and the hash tree on the same device, the tree right after the data.
fn verity_table(verity: &Verity) -> String {
    format!(
        "1 {IMAGE_DISK} {IMAGE_DISK} {VERITY_BLOCK} {VERITY_BLOCK} {} {} sha256 {} {}",
        verity.blocks, verity.blocks, verity.root_hash, verity.salt
    )
}

/// In the initrd: loads the drivers, opens the image's disk through
/// dm-verity, mounts it read-only and makes it the root. What is left of the
/// initrd stays in memory, a few MB.
fn root_from_disk(verity: &Verity) -> io::Result<()> {
    fs::create_dir_all("/dev")?;
    mount("devtmpfs", "/dev", "devtmpfs", libc::MS_NOSUID, "mode=0755")?;
    console();
    load_modules()?;
    wait_for_path(IMAGE_DISK)?;
    let device = open_verity(verity)?;
    wait_for_path(&device)?;
    fs::create_dir_all(IMAGE_MOUNT)?;
    mount(&device, IMAGE_MOUNT, "ext4", libc::MS_RDONLY | libc::MS_NOATIME, "")?;
    let dev = cstring("/dev");
    sys(unsafe { libc::umount2(dev.as_ptr(), libc::MNT_DETACH) }, "umount /dev")?;
    std::env::set_current_dir(IMAGE_MOUNT)?;
    mount(".", "/", "", libc::MS_MOVE, "")?;
    let here = cstring(".");
    sys(unsafe { libc::chroot(here.as_ptr()) }, "chroot")?;
    std::env::set_current_dir("/")
}

/// Loads each driver `/modules/order` names, in its order. A driver the
/// kernel already has is passed over.
fn load_modules() -> io::Result<()> {
    let no_parameters = cstring("");
    for name in fs::read_to_string(format!("{MODULES}/order"))?.lines().filter(|l| !l.is_empty()) {
        let file = fs::File::open(format!("{MODULES}/{name}"))?;
        let result = unsafe { libc::syscall(libc::SYS_finit_module, file.as_raw_fd(), no_parameters.as_ptr(), 0) };
        if result == -1 && io::Error::last_os_error().raw_os_error() != Some(libc::EEXIST) {
            let e = io::Error::last_os_error();
            return Err(io::Error::new(e.kind(), format!("loading {name}: {e}")));
        }
    }
    Ok(())
}

/// A device shows up a moment after its driver is loaded.
fn wait_for_path(path: &str) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !Path::new(path).exists() {
        if Instant::now() > deadline {
            return Err(io::Error::other(format!("{path} didn't show up")));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

/// The header of every device-mapper ioctl (`struct dm_ioctl` in the
/// kernel's include/uapi/linux/dm-ioctl.h), 312 bytes.
#[repr(C)]
struct DmIoctl {
    version: [u32; 3],
    data_size: u32,
    data_start: u32,
    target_count: u32,
    open_count: i32,
    flags: u32,
    event_nr: u32,
    padding: u32,
    dev: u64,
    name: [u8; 128],
    uuid: [u8; 129],
    data: [u8; 7],
}

/// One target of a table (`struct dm_target_spec`), followed by its
/// parameters as text.
#[repr(C)]
struct DmTargetSpec {
    sector_start: u64,
    length: u64,
    status: i32,
    next: u32,
    target_type: [u8; 16],
}

const DM_NAME: &str = "image";
const DM_READONLY_FLAG: u32 = 1;
const DM_DEV_CREATE: u32 = 3;
const DM_DEV_SUSPEND: u32 = 6;
const DM_TABLE_LOAD: u32 = 9;

/// `_IOWR(0xfd, command, struct dm_ioctl)`.
fn dm_request(command: u32) -> libc::c_ulong {
    ((3u32 << 30) | ((std::mem::size_of::<DmIoctl>() as u32) << 16) | (0xfd << 8) | command) as libc::c_ulong
}

/// A device-mapper request: the header, then `payload`.
fn dm_buffer(flags: u32, target_count: u32, payload: &[u8]) -> Vec<u8> {
    let header = std::mem::size_of::<DmIoctl>();
    let mut dm: DmIoctl = unsafe { std::mem::zeroed() };
    dm.version = [4, 0, 0];
    dm.data_size = (header + payload.len()) as u32;
    dm.data_start = header as u32;
    dm.target_count = target_count;
    dm.flags = flags;
    dm.name[..DM_NAME.len()].copy_from_slice(DM_NAME.as_bytes());
    let mut buffer = vec![0u8; header + payload.len()];
    unsafe { std::ptr::copy_nonoverlapping((&dm as *const DmIoctl).cast::<u8>(), buffer.as_mut_ptr(), header) };
    buffer[header..].copy_from_slice(payload);
    buffer
}

/// A table of one target, as the payload of a table load: the target's
/// spec, then its parameters ended by a NUL and filled to 8 bytes.
fn dm_table(target: &str, sectors: u64, parameters: &str) -> Vec<u8> {
    let spec_size = std::mem::size_of::<DmTargetSpec>();
    let size = (spec_size + parameters.len() + 1).next_multiple_of(8);
    let mut spec: DmTargetSpec = unsafe { std::mem::zeroed() };
    spec.length = sectors;
    spec.next = size as u32;
    spec.target_type[..target.len()].copy_from_slice(target.as_bytes());
    let mut payload = vec![0u8; size];
    unsafe { std::ptr::copy_nonoverlapping((&spec as *const DmTargetSpec).cast::<u8>(), payload.as_mut_ptr(), spec_size) };
    payload[spec_size..spec_size + parameters.len()].copy_from_slice(parameters.as_bytes());
    payload
}

/// Makes the dm-verity device over the image's disk, as `veritysetup open`
/// would: create, load the table read-only, resume. Returns its path.
fn open_verity(verity: &Verity) -> io::Result<String> {
    let control = fs::OpenOptions::new().read(true).write(true).open("/dev/mapper/control")?;
    let request = |command: u32, mut buffer: Vec<u8>, what: &str| -> io::Result<Vec<u8>> {
        sys(unsafe { libc::ioctl(control.as_raw_fd(), dm_request(command) as _, buffer.as_mut_ptr()) }, what)?;
        Ok(buffer)
    };
    request(DM_DEV_CREATE, dm_buffer(0, 0, &[]), "dm create")?;
    let table = dm_table("verity", verity.blocks * (VERITY_BLOCK / 512), &verity_table(verity));
    request(DM_TABLE_LOAD, dm_buffer(DM_READONLY_FLAG, 1, &table), "dm-verity table")?;
    let resumed = request(DM_DEV_SUSPEND, dm_buffer(0, 0, &[]), "dm resume")?;
    // The answer's `dev` is the device's number; its minor names it in /dev.
    let dev = u64::from_ne_bytes(resumed[40..48].try_into().expect("8 bytes"));
    Ok(format!("/dev/dm-{}", libc::minor(dev)))
}

/// `192.0.2.2/24` as the address and its netmask.
fn parse_address(text: &str) -> Result<(Ipv4Addr, Ipv4Addr), String> {
    let bad = || format!("todayd_ip: {text} isn't an address and a prefix length");
    let (ip, length) = text.split_once('/').ok_or_else(bad)?;
    let ip: Ipv4Addr = ip.parse().map_err(|_| bad())?;
    let length: u32 = length.parse().ok().filter(|l| *l <= 32).ok_or_else(bad)?;
    let mask = if length == 0 { 0 } else { u32::MAX << (32 - length) };
    Ok((ip, Ipv4Addr::from(mask)))
}

fn sockaddr(ip: Ipv4Addr) -> libc::sockaddr {
    let address = libc::sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: 0,
        sin_addr: libc::in_addr { s_addr: u32::from(ip).to_be() },
        sin_zero: [0; 8],
    };
    // Both are 16 bytes; the kernel reads the family first.
    unsafe { std::mem::transmute(address) }
}

fn sys(result: libc::c_int, what: &str) -> io::Result<()> {
    if result == -1 {
        let e = io::Error::last_os_error();
        return Err(io::Error::new(e.kind(), format!("{what}: {e}")));
    }
    Ok(())
}

fn cstring(s: &str) -> CString {
    CString::new(s).expect("no NUL in a path")
}

fn mount(source: &str, target: &str, fstype: &str, flags: libc::c_ulong, data: &str) -> io::Result<()> {
    let (source, target_c, fstype, data) = (cstring(source), cstring(target), cstring(fstype), cstring(data));
    let result = unsafe { libc::mount(source.as_ptr(), target_c.as_ptr(), fstype.as_ptr(), flags, data.as_ptr().cast()) };
    sys(result, &format!("mount {target}"))
}

fn mount_system() -> io::Result<()> {
    let hardened = libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC;
    mount("proc", "/proc", "proc", hardened, "")?;
    mount("sysfs", "/sys", "sysfs", hardened, "")?;
    // The kernel mounts it itself when built with DEVTMPFS_MOUNT.
    if !fs::read_to_string("/proc/self/mounts")?.lines().any(|l| l.split(' ').nth(1) == Some("/dev")) {
        mount("devtmpfs", "/dev", "devtmpfs", libc::MS_NOSUID, "mode=0755")?;
    }
    mount("tmpfs", "/tmp", "tmpfs", libc::MS_NOSUID | libc::MS_NODEV, "mode=1777")?;
    mount("tmpfs", "/run", "tmpfs", libc::MS_NOSUID | libc::MS_NODEV, "mode=0755")
}

/// `lo` up (the kernel's `ip=` brings up `eth0` only) and `eth0`'s MTU;
/// its address and the default route too, when the kernel didn't set them.
fn network(mtu: i32, address: Option<(Ipv4Addr, Ipv4Addr)>, gateway: Option<Ipv4Addr>) -> io::Result<()> {
    let socket = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
    sys(socket, "socket")?;
    let request = |name: &str| {
        let mut ifreq: libc::ifreq = unsafe { std::mem::zeroed() };
        for (to, from) in ifreq.ifr_name.iter_mut().zip(name.bytes()) {
            *to = from as libc::c_char;
        }
        ifreq
    };
    let result = (|| {
        let mut lo = request("lo");
        sys(unsafe { libc::ioctl(socket, libc::SIOCGIFFLAGS, &mut lo as *mut libc::ifreq) }, "lo flags")?;
        unsafe { lo.ifr_ifru.ifru_flags |= libc::IFF_UP as libc::c_short };
        sys(unsafe { libc::ioctl(socket, libc::SIOCSIFFLAGS, &lo as *const libc::ifreq) }, "lo up")?;
        // Its driver may have been loaded a moment ago.
        let deadline = Instant::now() + Duration::from_secs(2);
        while address.is_some() && !Path::new("/sys/class/net/eth0").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if !Path::new("/sys/class/net/eth0").exists() {
            log("no eth0: the guest has no network");
            return Ok(());
        }
        let mut eth0 = request("eth0");
        eth0.ifr_ifru.ifru_mtu = mtu;
        sys(unsafe { libc::ioctl(socket, libc::SIOCSIFMTU, &eth0 as *const libc::ifreq) }, "eth0 mtu")?;
        if let Some((ip, mask)) = address {
            let mut eth0 = request("eth0");
            eth0.ifr_ifru.ifru_addr = sockaddr(ip);
            sys(unsafe { libc::ioctl(socket, libc::SIOCSIFADDR, &eth0 as *const libc::ifreq) }, "eth0 address")?;
            eth0.ifr_ifru.ifru_netmask = sockaddr(mask);
            sys(unsafe { libc::ioctl(socket, libc::SIOCSIFNETMASK, &eth0 as *const libc::ifreq) }, "eth0 netmask")?;
            let mut eth0 = request("eth0");
            sys(unsafe { libc::ioctl(socket, libc::SIOCGIFFLAGS, &mut eth0 as *mut libc::ifreq) }, "eth0 flags")?;
            unsafe { eth0.ifr_ifru.ifru_flags |= libc::IFF_UP as libc::c_short };
            sys(unsafe { libc::ioctl(socket, libc::SIOCSIFFLAGS, &eth0 as *const libc::ifreq) }, "eth0 up")?;
        }
        if let Some(gateway) = gateway {
            let mut route: libc::rtentry = unsafe { std::mem::zeroed() };
            route.rt_dst = sockaddr(Ipv4Addr::UNSPECIFIED);
            route.rt_genmask = sockaddr(Ipv4Addr::UNSPECIFIED);
            route.rt_gateway = sockaddr(gateway);
            route.rt_flags = libc::RTF_UP | libc::RTF_GATEWAY;
            sys(unsafe { libc::ioctl(socket, libc::SIOCADDRT, &route as *const libc::rtentry) }, "default route")?;
        }
        Ok(())
    })();
    unsafe { libc::close(socket) };
    result
}

/// `/etc/resolv.conf` is on the read-only root: a file in `/run` is bound
/// over it (`build.sh` makes sure it exists).
fn resolvers() -> io::Result<()> {
    let text: String = RESOLVERS.iter().map(|r| format!("nameserver {r}\n")).collect();
    fs::write("/run/resolv.conf", text)?;
    mount("/run/resolv.conf", "/etc/resolv.conf", "", libc::MS_BIND, "")
}

/// Each volume a tmpfs of the image's user: a sandbox has no lasting disk,
/// and what must last goes to the store. That user's alone: the agent's
/// Python runs in the guest as another (`run.rs`).
fn volumes_in_memory(paths: Vec<String>, user: &User) -> io::Result<()> {
    for path in paths {
        fs::create_dir_all(&path)?;
        let options = format!("mode=0700,uid={},gid={}", user.uid, user.gid);
        mount("tmpfs", &path, "tmpfs", libc::MS_NOSUID | libc::MS_NODEV, &options)?;
    }
    Ok(())
}

/// Docker's `User`: a name or uid, optionally with `:group` or `:gid`;
/// empty is root. Supplementary groups are the user's in `/etc/group`.
fn resolve_user(spec: &str, passwd: &str, group: &str) -> Result<User, String> {
    let (user, group_spec) = spec.split_once(':').map_or((spec, None), |(u, g)| (u, Some(g)));
    let user = if user.is_empty() { "0" } else { user };
    let entry = passwd
        .lines()
        .map(|line| line.split(':').collect::<Vec<_>>())
        .filter(|f| f.len() >= 7)
        .find(|f| f[0] == user || f[2] == user);
    let (name, uid, mut gid, home) = match entry {
        Some(f) => (
            f[0].to_string(),
            f[2].parse().map_err(|_| format!("bad uid for {user}"))?,
            f[3].parse().map_err(|_| format!("bad gid for {user}"))?,
            f[5].to_string(),
        ),
        // A numeric user the image doesn't list, as Docker allows.
        None => {
            let uid: u32 = user.parse().map_err(|_| format!("no user {user} in /etc/passwd"))?;
            (String::new(), uid, uid, "/".to_string())
        }
    };
    let groups: Vec<(&str, u32, Vec<&str>)> = group
        .lines()
        .map(|line| line.split(':').collect::<Vec<_>>())
        .filter(|f| f.len() >= 4)
        .filter_map(|f| Some((f[0], f[2].parse().ok()?, f[3].split(',').filter(|m| !m.is_empty()).collect())))
        .collect();
    if let Some(g) = group_spec {
        gid = match groups.iter().find(|(n, id, _)| *n == g || id.to_string() == g) {
            Some((_, id, _)) => *id,
            None => g.parse().map_err(|_| format!("no group {g} in /etc/group"))?,
        };
    }
    let mut ids: Vec<u32> = vec![gid];
    ids.extend(groups.iter().filter(|(_, _, members)| !name.is_empty() && members.contains(&name.as_str())).map(|(_, id, _)| *id));
    ids.dedup();
    Ok(User { uid, gid, home, groups: ids })
}

/// The entrypoint and then the command, or the override in its place (as
/// `docker run <image> <command>`).
fn argv(config: &ImageConfig, command_override: Option<&str>) -> Vec<String> {
    let mut argv = config.entrypoint.clone().unwrap_or_default();
    match command_override {
        Some(words) => argv.extend(words.split(',').filter(|w| !w.is_empty()).map(String::from)),
        None => argv.extend(config.cmd.clone().unwrap_or_default()),
    }
    argv
}

/// The image's env, with `PATH` and `HOME` filled in as Docker does, and
/// `TZ` from the kernel's command line.
fn environment(config: &ImageConfig, user: &User, tz: Option<String>) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = config
        .env
        .iter()
        .flatten()
        .filter_map(|kv| kv.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
        .collect();
    let mut set = |key: &str, value: String, replace: bool| match env.iter_mut().find(|(k, _)| k == key) {
        Some(entry) if replace => entry.1 = value,
        Some(_) => {}
        None => env.push((key.to_string(), value)),
    };
    set("PATH", DEFAULT_PATH.into(), false);
    set("HOME", user.home.clone(), false);
    if let Some(tz) = tz {
        set("TZ", tz, true);
    }
    env
}

fn block_signals() -> libc::sigset_t {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for signal in [libc::SIGCHLD, libc::SIGINT, libc::SIGTERM] {
            libc::sigaddset(&mut set, signal);
        }
        libc::sigprocmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    }
}

/// Reaps every child until the pod (`pid`) exits, and starts and stops
/// the service beside it as it is wanted. SIGINT or SIGTERM sends the pod
/// SIGTERM, and SIGKILL after `STOP_GRACE`.
fn wait_for(pid: i32, mut beside: Option<Asleep>, signals: &libc::sigset_t) {
    let mut deadline: Option<Instant> = None;
    loop {
        // While stopping, the grace; otherwise a tick to look at the wake
        // file, if there is a service beside.
        let wait = match (deadline, &beside) {
            (Some(deadline), _) => Some(deadline.saturating_duration_since(Instant::now())),
            (None, Some(_)) => Some(TICK),
            (None, None) => None,
        };
        let signal = match wait {
            Some(left) => {
                let timeout = libc::timespec { tv_sec: left.as_secs() as libc::time_t, tv_nsec: left.subsec_nanos() as libc::c_long };
                unsafe { libc::sigtimedwait(signals, std::ptr::null_mut(), &timeout) }
            }
            None => unsafe { libc::sigwaitinfo(signals, std::ptr::null_mut()) },
        };
        match signal {
            libc::SIGCHLD => {
                for (reaped, status) in reap_all() {
                    if reaped == pid {
                        log(&describe(status));
                        return;
                    }
                    if let Some(beside) = beside.as_mut() {
                        beside.ended(reaped, status);
                    }
                }
            }
            libc::SIGINT | libc::SIGTERM if deadline.is_none() => {
                log("stopping: sending the pod SIGTERM");
                unsafe { libc::kill(pid, libc::SIGTERM) };
                deadline = Some(Instant::now() + STOP_GRACE);
            }
            -1 if io::Error::last_os_error().raw_os_error() == Some(libc::EAGAIN) => match deadline {
                Some(at) if Instant::now() >= at => {
                    log(&format!("the pod didn't stop within {} s: SIGKILL", STOP_GRACE.as_secs()));
                    unsafe { libc::kill(pid, libc::SIGKILL) };
                    deadline = None;
                }
                Some(_) => {}
                None => {
                    if let Some(beside) = beside.as_mut() {
                        beside.look();
                    }
                }
            },
            _ => {}
        }
    }
}

/// Reaps every exited child: each pid with its status.
fn reap_all() -> Vec<(i32, libc::c_int)> {
    let mut reaped = Vec::new();
    loop {
        let mut status = 0;
        let pid = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
        if pid <= 0 {
            return reaped;
        }
        reaped.push((pid, status));
    }
}

/// Reaps every exited child; returns the status of `pid` if it was one.
fn reap(pid: Option<i32>) -> Option<libc::c_int> {
    reap_all().into_iter().find(|(reaped, _)| Some(*reaped) == pid).map(|(_, status)| status)
}

fn describe(status: libc::c_int) -> String {
    if libc::WIFEXITED(status) {
        format!("the pod exited with code {}", libc::WEXITSTATUS(status))
    } else if libc::WIFSIGNALED(status) {
        format!("the pod was ended by signal {}", libc::WTERMSIG(status))
    } else {
        format!("the pod ended (status {status})")
    }
}

/// Ends what is left, unmounts what it can and powers off, which ends
/// Firecracker. PID 1 never returns.
fn power_off() -> ! {
    unsafe { libc::kill(-1, libc::SIGTERM) };
    std::thread::sleep(Duration::from_millis(500));
    unsafe { libc::kill(-1, libc::SIGKILL) };
    reap(None);
    unsafe { libc::sync() };
    let mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mut targets: Vec<&str> = mounts.lines().filter_map(|l| l.split(' ').nth(1)).collect();
    targets.reverse();
    for target in targets.into_iter().filter(|t| !["/", "/proc", "/sys", "/dev"].contains(t)) {
        let target = cstring(target);
        unsafe { libc::umount2(target.as_ptr(), 0) };
    }
    log("powering off");
    // A sandbox's Firecracker ends when the guest powers off, and stays,
    // with the sandbox's memory, when it reboots (seen on Firecracker 1.18,
    // arm64).
    unsafe { libc::reboot(libc::RB_POWER_OFF) };
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\ntodayd:x:1000:1000::/home/todayd:/bin/sh\n";
    const GROUP: &str = "root:x:0:\ntodayd:x:1000:\nkvm:x:992:todayd,other\n";

    #[test]
    fn resolves_users_as_docker_does() {
        let todayd = resolve_user("todayd", PASSWD, GROUP).unwrap();
        assert_eq!(todayd, User { uid: 1000, gid: 1000, home: "/home/todayd".into(), groups: vec![1000, 992] });
        assert_eq!(resolve_user("", PASSWD, GROUP).unwrap().home, "/root");
        assert_eq!(resolve_user("1000:kvm", PASSWD, GROUP).unwrap().gid, 992);
        let unknown = resolve_user("4242:4243", PASSWD, GROUP).unwrap();
        assert_eq!((unknown.uid, unknown.gid, unknown.home.as_str()), (4242, 4243, "/"));
        assert!(resolve_user("nobody", PASSWD, GROUP).is_err());
    }

    #[test]
    fn reads_the_image_config_from_docker_inspect() {
        let config: ImageConfig = serde_json::from_str(
            r#"{"User":"todayd","Env":["PATH=/usr/bin","TODAYD_DATA=/data"],"Entrypoint":["todayd-pod"],"Cmd":["serve"],
                "WorkingDir":"","Volumes":{"/data":{},"/journal":{}},"Labels":null,"Tty":false}"#,
        )
        .unwrap();
        assert_eq!(argv(&config, None), ["todayd-pod", "serve"]);
        assert_eq!(argv(&config, Some("check-network")), ["todayd-pod", "check-network"]);
        assert_eq!(argv(&config, Some("journal,list")), ["todayd-pod", "journal", "list"]);
        let user = resolve_user("todayd", PASSWD, GROUP).unwrap();
        let env = environment(&config, &user, Some("Asia/Seoul".into()));
        assert_eq!(
            env,
            [("PATH", "/usr/bin"), ("TODAYD_DATA", "/data"), ("HOME", "/home/todayd"), ("TZ", "Asia/Seoul")]
                .map(|(k, v)| (k.to_string(), v.to_string()))
        );
        let nulls: ImageConfig = serde_json::from_str(r#"{"Env":null,"Entrypoint":null,"Cmd":["sh"],"Volumes":null}"#).unwrap();
        assert_eq!(argv(&nulls, None), ["sh"]);
    }

    #[test]
    fn reads_an_address_and_its_prefix() {
        assert_eq!(parse_address("192.0.2.2/24").unwrap(), (Ipv4Addr::new(192, 0, 2, 2), Ipv4Addr::new(255, 255, 255, 0)));
        assert_eq!(parse_address("10.0.0.1/30").unwrap().1, Ipv4Addr::new(255, 255, 255, 252));
        assert_eq!(parse_address("10.0.0.1/0").unwrap().1, Ipv4Addr::UNSPECIFIED);
        assert!(parse_address("192.0.2.2").is_err());
        assert!(parse_address("192.0.2.2/33").is_err());
        let address = sockaddr(Ipv4Addr::new(192, 0, 2, 2));
        assert_eq!(address.sa_family, libc::AF_INET as libc::sa_family_t);
        assert_eq!(&address.sa_data[2..6], &[192u8 as _, 0, 2, 2]);
    }

    #[test]
    fn reads_what_dm_verity_needs_and_writes_its_table() {
        let root = "ab".repeat(32);
        let verity = parse_verity(&format!("1000,{root},00ff")).unwrap();
        assert_eq!(verity, Verity { blocks: 1000, root_hash: root.clone(), salt: "00ff".into() });
        assert_eq!(verity_table(&verity), format!("1 /dev/vda /dev/vda 4096 4096 1000 1000 sha256 {root} 00ff"));
        for bad in ["1000", "0,ab,00", &format!("x,{root},00"), &format!("1000,{root},zz"), &format!("1000,{root},00,more"), "1000,abcd,00"] {
            assert!(parse_verity(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn device_mapper_requests_are_laid_out_as_the_kernel_reads_them() {
        assert_eq!(std::mem::size_of::<DmIoctl>(), 312);
        assert_eq!(std::mem::size_of::<DmTargetSpec>(), 40);
        assert_eq!(dm_request(DM_TABLE_LOAD), 0xc138_fd09);
        let table = dm_table("verity", 8000, "1 a b");
        assert_eq!(table.len(), 48);
        assert_eq!(u64::from_ne_bytes(table[8..16].try_into().unwrap()), 8000);
        assert_eq!(u32::from_ne_bytes(table[20..24].try_into().unwrap()), 48);
        assert_eq!(&table[24..30], b"verity");
        assert_eq!(&table[40..46], b"1 a b\0");
        let buffer = dm_buffer(DM_READONLY_FLAG, 1, &table);
        assert_eq!(buffer.len(), 360);
        assert_eq!(u32::from_ne_bytes(buffer[12..16].try_into().unwrap()), 360);
        assert_eq!(u32::from_ne_bytes(buffer[16..20].try_into().unwrap()), 312);
        assert_eq!(u32::from_ne_bytes(buffer[28..32].try_into().unwrap()), DM_READONLY_FLAG);
        assert_eq!(&buffer[48..53], b"image");
    }

    #[test]
    fn reads_a_service_to_run_beside_the_pod() {
        let beside: Beside = serde_json::from_str(r#"{"Root":"/embed","Config":{"Entrypoint":["/app/llama-server"],"Cmd":["--embeddings"],"User":""}}"#).unwrap();
        assert_eq!(beside.root, "/embed");
        assert_eq!(argv(&beside.config, None), ["/app/llama-server", "--embeddings"]);
    }

    /// With a time given, the service beside the pod runs only while it is
    /// wanted (PM-2).
    #[test]
    fn starts_the_service_beside_when_wanted_and_stops_it_after_three_minutes_unused() {
        let next = |wanted, now, running, started, ended| next(Some(Duration::from_secs(180)), wanted, now, running, started, ended);
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let at = |s: u64| Some(t0 + Duration::from_secs(s));
        // Never wanted: left asleep, from the start.
        assert_eq!(next(None, t0, false, None, None), Next::Leave);
        // Wanted: started.
        assert_eq!(next(at(0), t0 + Duration::from_secs(1), false, None, None), Next::Start);
        // Running, wanted a minute ago: left.
        assert_eq!(next(at(60), t0 + Duration::from_secs(120), true, at(0), None), Next::Leave);
        // Running, wanted last three minutes ago: stopped.
        assert_eq!(next(at(60), t0 + Duration::from_secs(240), true, at(0), None), Next::Stop);
        // Started less than three minutes ago, by a want older than that: left.
        assert_eq!(next(at(0), t0 + Duration::from_secs(200), true, at(100), None), Next::Leave);
        // Asleep, the want older than its end: left; a new want starts it.
        assert_eq!(next(at(60), t0 + Duration::from_secs(300), false, at(0), at(240)), Next::Leave);
        assert_eq!(next(at(301), t0 + Duration::from_secs(302), false, at(0), at(240)), Next::Start);
        // Killed while in use: not started again at once, though wanted
        // since it started; the next want does.
        assert_eq!(next(at(50), t0 + Duration::from_secs(61), false, at(0), at(60)), Next::Leave);
        assert_eq!(next(at(62), t0 + Duration::from_secs(63), false, at(0), at(60)), Next::Start);
        // A clock that went back is no reason to stop it.
        assert_eq!(next(at(500), t0 + Duration::from_secs(400), true, at(450), None), Next::Leave);
    }

    /// With no time given, the default, it runs all the time (PM-17).
    #[test]
    fn starts_the_service_beside_at_boot_and_leaves_it_up() {
        assert_eq!(AWAKE_FOR, None);
        let next = |wanted, now, running, started, ended| next(None, wanted, now, running, started, ended);
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let at = |s: u64| Some(t0 + Duration::from_secs(s));
        // At boot, wanted by nothing yet: started.
        assert_eq!(next(None, t0, false, None, None), Next::Start);
        // Unused for an hour, or never wanted: left.
        assert_eq!(next(None, t0 + Duration::from_secs(3600), true, at(0), None), Next::Leave);
        assert_eq!(next(at(10), t0 + Duration::from_secs(3610), true, at(0), None), Next::Leave);
        // Killed: not started again at once; the next want does.
        assert_eq!(next(at(10), t0 + Duration::from_secs(3700), false, at(0), at(3650)), Next::Leave);
        assert_eq!(next(at(3701), t0 + Duration::from_secs(3702), false, at(0), at(3650)), Next::Start);
        // Its start at boot failed: tried again at the first want.
        assert_eq!(next(None, t0 + Duration::from_secs(5), false, None, at(0)), Next::Leave);
        assert_eq!(next(at(6), t0 + Duration::from_secs(7), false, None, at(0)), Next::Start);
    }

    #[test]
    fn sums_up_memory_with_the_largest_process_first() {
        let meminfo = "MemTotal:         448900 kB\nMemFree:  1000 kB\nMemAvailable:     102400 kB\nShmem:              6708 kB\n";
        let processes = [
            "Name:\ttodayd-pod\nVmRSS:\t    2748 kB\n".to_string(),
            "Name:\tkthreadd\nState:\tS (sleeping)\n".to_string(),
            "Name:\tllama-server\nVmRSS:\t  337740 kB\n".to_string(),
        ];
        assert_eq!(
            memory_summary(meminfo, &processes),
            "memory in MB: 438 in all, 100 available, 7 in volumes; llama-server 330, todayd-pod 3"
        );
    }
}

//! Where a pod's memory is (docs/epics/done/private-pod-stress.md, PP-D1): the
//! answer of `GET /memory` on the pod's plain port, read by the stress
//! harness once a second. Sizes and times only: a journal is named by its
//! id, and no file's name or word is in it. Beside `unlock::Memory`, which
//! is the short form an unlock answers with.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Readings {
    pub at_ms: u64,
    pub guest: Guest,
    /// Each process with memory of its own, largest first.
    pub processes: Vec<Process>,
    pub pod: PodAccount,
}

/// The guest's whole, from `/proc/meminfo`, `/proc/vmstat` and
/// `/proc/pressure/memory`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Guest {
    pub total_kb: u64,
    pub available_kb: u64,
    pub free_kb: u64,
    pub anon_kb: u64,
    pub cached_kb: u64,
    /// The folders in memory (tmpfs) and shared pages.
    pub shmem_kb: u64,
    pub mapped_kb: u64,
    pub slab_kb: u64,
    /// The kernel's kills for memory since boot.
    pub oom_kills: u64,
    /// Pages read back from a file since boot: a squeezed program's code and
    /// the embedding model's pages, taken back and read again.
    pub major_faults: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_some_avg10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_full_avg10: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Process {
    pub name: String,
    pub pid: u32,
    pub rss_kb: u64,
    /// The highest it has been (`VmHWM`), so a spike between two readings
    /// is still seen.
    pub peak_kb: u64,
    pub anon_kb: u64,
    pub file_kb: u64,
    pub shmem_kb: u64,
    /// Seconds after the guest's boot that it started: a restarted process
    /// starts later than its first.
    pub started_s: u64,
}

/// What the pod itself counts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PodAccount {
    /// The allocator's: in use, and freed but not given back to the system.
    pub heap_used_kb: u64,
    pub heap_freed_kept_kb: u64,
    /// The bodies of requests in flight, by their stated length.
    pub bodies_kb: u64,
    pub bodies_peak_kb: u64,
    /// The pod's open files and connections (`/proc/self/fd`): an unlock
    /// that asked for every object at once ran out of them (PM-9).
    #[serde(default)]
    pub open_files: u64,
    pub folders: Vec<Folder>,
}

/// One journal's folders, by kind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    /// The journal's id, never its name.
    pub journal: String,
    /// Days, notes and other text in the journal's folder.
    pub text_kb: u64,
    pub attachments_kb: u64,
    /// The journal's own `.todayd` folder.
    pub settings_kb: u64,
    /// Past versions (`history`), in the pod's data.
    pub history_kb: u64,
    /// The search index and the vectors.
    pub index_kb: u64,
    /// Files for the agent and what was laid out from them (`uploads`).
    pub laid_out_kb: u64,
    /// A storage's clone (git).
    pub clone_kb: u64,
    pub other_kb: u64,
}

/// A field of `/proc/meminfo` or `/proc/<pid>/status`, in kB.
fn field(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(':')?.split_whitespace().next()?.parse().ok())
}

/// A field of `/proc/vmstat` ("name value").
fn counter(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(' ')?;
        (key == name).then(|| value.trim().parse().ok()).flatten()
    })
}

/// `avg10` of the line starting with `kind` in `/proc/pressure/memory`.
fn pressure(text: &str, kind: &str) -> Option<f64> {
    let line = text.lines().find(|line| line.starts_with(kind))?;
    line.split_whitespace().find_map(|part| part.strip_prefix("avg10=")?.parse().ok())
}

impl Guest {
    pub fn from_proc(meminfo: &str, vmstat: &str, pressure_text: Option<&str>) -> Self {
        let of = |name: &str| field(meminfo, name).unwrap_or(0);
        Self {
            total_kb: of("MemTotal"),
            available_kb: of("MemAvailable"),
            free_kb: of("MemFree"),
            anon_kb: of("AnonPages"),
            cached_kb: of("Cached"),
            shmem_kb: of("Shmem"),
            mapped_kb: of("Mapped"),
            slab_kb: of("Slab"),
            oom_kills: counter(vmstat, "oom_kill").unwrap_or(0),
            major_faults: counter(vmstat, "pgmajfault").unwrap_or(0),
            pressure_some_avg10: pressure_text.and_then(|t| pressure(t, "some")),
            pressure_full_avg10: pressure_text.and_then(|t| pressure(t, "full")),
        }
    }

    /// Used, as the guest counts it: what isn't available.
    pub fn used_kb(&self) -> u64 {
        self.total_kb.saturating_sub(self.available_kb)
    }
}

impl Process {
    /// From `/proc/<pid>/status` and `/proc/<pid>/stat`; none for a kernel
    /// thread, which has no memory of its own. `ticks` is the clock's
    /// ticks a second.
    pub fn from_proc(status: &str, stat: &str, ticks: u64) -> Option<Self> {
        let name = status.lines().find_map(|line| line.strip_prefix("Name:"))?.trim().to_owned();
        let pid = field(status, "Pid")? as u32;
        let rss_kb = field(status, "VmRSS")?;
        // The 22nd field of `stat`, after the name in parentheses (which can
        // hold spaces): the start, in ticks after boot.
        let started = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(19)?.parse::<u64>().ok()).unwrap_or(0);
        Some(Self {
            name,
            pid,
            rss_kb,
            peak_kb: field(status, "VmHWM").unwrap_or(rss_kb),
            anon_kb: field(status, "RssAnon").unwrap_or(0),
            file_kb: field(status, "RssFile").unwrap_or(0),
            shmem_kb: field(status, "RssShmem").unwrap_or(0),
            started_s: started / ticks.max(1),
        })
    }
}

impl Readings {
    /// The guest and its processes, as this system's `/proc` has them now;
    /// the pod's own account is the caller's.
    pub fn now(pod: PodAccount) -> Self {
        let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
        let pressure_text = std::fs::read_to_string("/proc/pressure/memory").ok();
        let guest = Guest::from_proc(&read("/proc/meminfo"), &read("/proc/vmstat"), pressure_text.as_deref());
        let mut processes = Vec::new();
        for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            if !entry.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let status = std::fs::read_to_string(entry.path().join("status")).unwrap_or_default();
            let stat = std::fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
            if let Some(process) = Process::from_proc(&status, &stat, 100) {
                processes.push(process);
            }
        }
        processes.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb));
        let at_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        Self { at_ms, guest, processes, pod }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEMINFO: &str = "MemTotal:        961556 kB\nMemFree:          80000 kB\nMemAvailable:    418816 kB\nBuffers:              0 kB\nCached:          300000 kB\nSwapCached:           0 kB\nAnonPages:       400000 kB\nMapped:          120000 kB\nShmem:            11264 kB\nShmemHugePages:       0 kB\nSlab:             20000 kB\n";
    const VMSTAT: &str = "nr_free_pages 20000\npgmajfault 1234\noom_kill 2\noom_kill_x 9\n";
    const PRESSURE: &str = "some avg10=1.50 avg60=0.20 avg300=0.00 total=100\nfull avg10=0.25 avg60=0.00 avg300=0.00 total=10\n";

    #[test]
    fn the_guest_is_read_from_made_up_proc_text() {
        let guest = Guest::from_proc(MEMINFO, VMSTAT, Some(PRESSURE));
        assert_eq!((guest.total_kb, guest.available_kb, guest.free_kb, guest.anon_kb), (961556, 418816, 80000, 400000));
        assert_eq!((guest.cached_kb, guest.shmem_kb, guest.mapped_kb, guest.slab_kb), (300000, 11264, 120000, 20000));
        assert_eq!((guest.oom_kills, guest.major_faults), (2, 1234));
        assert_eq!((guest.pressure_some_avg10, guest.pressure_full_avg10), (Some(1.5), Some(0.25)));
        assert_eq!(guest.used_kb(), 961556 - 418816);
        // A kernel without pressure files.
        assert_eq!(Guest::from_proc(MEMINFO, VMSTAT, None).pressure_some_avg10, None);
    }

    #[test]
    fn a_process_is_read_and_a_kernel_thread_left_out() {
        let status = "Name:\ttodayd-embed\nUmask:\t0022\nPid:\t42\nVmHWM:\t  250000 kB\nVmRSS:\t  200000 kB\nRssAnon:\t  50000 kB\nRssFile:\t  149000 kB\nRssShmem:\t  1000 kB\n";
        // A name with spaces and parentheses; the start is 22nd: 1500 ticks.
        let stat = "42 (embed (a b)) S 1 42 42 0 -1 4194560 100 0 0 0 5 5 0 0 20 0 3 0 1500 1000 50";
        let process = Process::from_proc(status, stat, 100).unwrap();
        assert_eq!(process, Process { name: "todayd-embed".into(), pid: 42, rss_kb: 200000, peak_kb: 250000, anon_kb: 50000, file_kb: 149000, shmem_kb: 1000, started_s: 15 });
        assert_eq!(Process::from_proc("Name:\tkworker/0:1\nPid:\t7\n", "7 (kworker/0:1) I 2", 100), None);
    }

    // Linux's `/proc`: a Mac has none, and the readings are a sandbox's.
    #[cfg(target_os = "linux")]
    #[test]
    fn this_computer_reads_too() {
        let readings = Readings::now(PodAccount::default());
        assert!(readings.guest.total_kb > 0 && !readings.processes.is_empty());
    }
}

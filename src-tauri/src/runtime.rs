//! The embedding model on this computer, for search by meaning in a local
//! journal (meaning.rs): the files it takes, got from where their makers
//! publish them, and the program run on them.
//!
//! The same as a pod runs (`pod/embed/Dockerfile`): llama.cpp's
//! `llama-server`, build b12063, with EmbeddingGemma-300m in 8 bits, so the
//! vectors and the cutoff for related results (`core/src/search/meaning.rs`,
//! `PROFILES`) are the pod's. Neither is in the installer. Each is one exact
//! file, named here with its SHA-256: what is downloaded is hashed before
//! it is kept under its name, and a file that differs is deleted, never
//! unpacked and never run.
//!
//! The program listens on 127.0.0.1 only, on a port free at its start, and
//! is started under a small shell that ends it when the app is gone,
//! however the app went (`start`).

use std::{
    fs,
    io::{self, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};

/// One file to download: where it is published, its size and its SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pin {
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// llama.cpp's build, the pod's (`pod/embed/Dockerfile`, `server-b12063`):
/// its release's folder name, in the archive and on this computer.
pub const BUILD: &str = "llama-b12063";

/// The model: EmbeddingGemma-300m, 8-bit, at the revision the pod's image
/// pins and with the hash it checks.
pub const MODEL: Pin = Pin {
    url: "https://huggingface.co/ggml-org/embeddinggemma-300M-GGUF/resolve/0f741b5a6585bd53aeb15cd1372c56f2a0f65e12/embeddinggemma-300M-Q8_0.gguf",
    size: 333_590_944,
    sha256: "b5ce9d77a3fc4b3b39ccb5643c36777911cc4eb46a66962eadfa3f5f60490d63",
};
const MODEL_FILE: &str = "embeddinggemma-300M-Q8_0.gguf";

/// The program for a 64-bit Intel or AMD Linux: llama.cpp's own release
/// (CPU only), with the hash its release page gives, checked on 2026-12-24.
pub const LINUX_X64: Pin = Pin {
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12063/llama-b12063-bin-ubuntu-x64.tar.gz",
    size: 22_934_753,
    sha256: "b57e6b6df9b5af6a6ace2a0648bceda447ad95eca36b1cb2cef4a944b0ab4a76",
};

/// The program for a Mac with Apple silicon, from the same release. Not
/// tried: no Mac was at hand when this was written.
pub const MACOS_ARM64: Pin = Pin {
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12063/llama-b12063-bin-macos-arm64.tar.gz",
    size: 16_548_497,
    sha256: "892b2823184bedbba35c7cbc52a368e2d83310631d25ebd950f5a5a48bfa131e",
};

/// The program for this computer; `None` where search by meaning isn't
/// offered (Windows, a phone, another processor).
pub fn program() -> Option<Pin> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(LINUX_X64)
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(MACOS_ARM64)
    } else {
        None
    }
}

/// What went wrong, in words short enough for settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The download couldn't be reached or broke off; what came is kept,
    /// and the next try goes on from it.
    Network(String),
    /// The file isn't the one named here. It was deleted.
    Different,
    /// This computer's disk: no room, no permission.
    Disk(String),
    /// The program didn't start, or didn't answer in time.
    Start(String),
}

impl Trouble {
    /// What settings says. The detail is for the log (`detail`).
    pub fn said(&self) -> &'static str {
        match self {
            Trouble::Network(_) => "The download couldn't be reached.",
            Trouble::Different => "The download wasn't the expected file, so it was deleted.",
            Trouble::Disk(_) => "The download couldn't be saved on this computer.",
            Trouble::Start(_) => "The model didn't start.",
        }
    }

    pub fn detail(&self) -> &str {
        match self {
            Trouble::Network(e) | Trouble::Disk(e) | Trouble::Start(e) => e,
            Trouble::Different => "the SHA-256 or the size differs",
        }
    }
}

fn disk(e: io::Error) -> Trouble {
    Trouble::Disk(e.to_string())
}

/// The files the model runs from, in the folder `dir`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub server: PathBuf,
    pub model: PathBuf,
}

/// The files in `dir`, if both are there: each was hashed before it got
/// its name, so being there under it, at its size, is having been checked.
pub fn present(dir: &Path) -> Option<Files> {
    let files = Files { server: dir.join(BUILD).join("llama-server"), model: dir.join(MODEL_FILE) };
    let whole = fs::metadata(&files.model).is_ok_and(|meta| meta.is_file() && meta.len() == MODEL.size);
    (whole && files.server.is_file()).then_some(files)
}

/// The client the files are downloaded with: it says nothing of who asks
/// beyond a plain name.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder().user_agent("file-download").connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(60)).build().expect("a plain client")
}

/// Which file a download's progress is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Program,
    Model,
}

/// Has both files in `dir`, downloading what is missing: the program
/// first (small), then the model. `progress` hears how far each download
/// is, in bytes of its whole.
pub async fn ensure(dir: &Path, mut progress: impl FnMut(What, u64, u64)) -> Result<Files, Trouble> {
    if let Some(files) = present(dir) {
        return Ok(files);
    }
    let pin = program().ok_or_else(|| Trouble::Start("no llama.cpp release is named for this kind of computer".to_owned()))?;
    fs::create_dir_all(dir).map_err(disk)?;
    let http = client();
    let server = dir.join(BUILD).join("llama-server");
    if !server.is_file() {
        let archive = dir.join(format!("{BUILD}.tar.gz"));
        fetch(&http, &pin, &archive, |done, total| progress(What::Program, done, total)).await?;
        let (from, into) = (archive.clone(), dir.to_owned());
        let unpacked = tokio::task::spawn_blocking(move || unpack(&from, &into)).await.map_err(|e| Trouble::Disk(e.to_string()))?;
        // Kept only unpacked: the archive is hashed again if it is ever downloaded again.
        let _ = fs::remove_file(&archive);
        unpacked.map_err(disk)?;
    }
    fetch(&http, &MODEL, &dir.join(MODEL_FILE), |done, total| progress(What::Model, done, total)).await?;
    present(dir).ok_or_else(|| Trouble::Disk("the files aren't there after their download".to_owned()))
}

/// Downloads `pin` to `dest`, unless it is there. What comes is written
/// beside it as `<dest>.part` and takes the name only once all of it is
/// there and its SHA-256 is `pin`'s. A download that broke off leaves its
/// part, and the next goes on from its end (a `Range` request; a server
/// that sends the whole file again is written from the start). A part
/// whose hash or size differs is deleted.
pub async fn fetch(http: &reqwest::Client, pin: &Pin, dest: &Path, mut progress: impl FnMut(u64, u64)) -> Result<(), Trouble> {
    if dest.is_file() {
        return Ok(());
    }
    let part = part_of(dest);
    let mut have = fs::metadata(&part).map_or(0, |meta| meta.len());
    if have > pin.size {
        // More than the file: not a part of it.
        fs::remove_file(&part).map_err(disk)?;
        have = 0;
    }
    if have < pin.size {
        let mut request = http.get(pin.url);
        if have > 0 {
            request = request.header("range", format!("bytes={have}-"));
        }
        let network = |e: reqwest::Error| Trouble::Network(e.without_url().to_string());
        let mut answer = request.send().await.map_err(network)?;
        let mut file = match answer.status() {
            reqwest::StatusCode::PARTIAL_CONTENT if have > 0 => fs::OpenOptions::new().append(true).open(&part).map_err(disk)?,
            reqwest::StatusCode::OK => {
                have = 0;
                fs::File::create(&part).map_err(disk)?
            }
            status => return Err(Trouble::Network(format!("the download answered {status}"))),
        };
        progress(have, pin.size);
        let mut said = Instant::now();
        while let Some(chunk) = answer.chunk().await.map_err(network)? {
            have += chunk.len() as u64;
            if have > pin.size {
                drop(file);
                let _ = fs::remove_file(&part);
                return Err(Trouble::Different);
            }
            file.write_all(&chunk).map_err(disk)?;
            if said.elapsed() >= Duration::from_millis(500) {
                progress(have, pin.size);
                said = Instant::now();
            }
        }
        file.flush().map_err(disk)?;
        progress(have, pin.size);
        if have < pin.size {
            return Err(Trouble::Network("the download ended early".to_owned()));
        }
    }
    let (checked, sha256) = (part.clone(), pin.sha256);
    let same = tokio::task::spawn_blocking(move || is(&checked, sha256)).await.map_err(|e| Trouble::Disk(e.to_string()))?.map_err(disk)?;
    if !same {
        let _ = fs::remove_file(&part);
        return Err(Trouble::Different);
    }
    fs::rename(&part, dest).map_err(disk)
}

/// Where a download of `dest` is written until it is whole and checked.
pub fn part_of(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    dest.with_file_name(name)
}

/// Whether the file at `path` has the SHA-256 `sha256` (hex).
pub fn is(path: &Path, sha256: &str) -> io::Result<bool> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(hex.eq_ignore_ascii_case(sha256))
}

/// Unpacks the release's archive (checked already) into `dir`, as
/// `<dir>/llama-b12063/`: into a folder beside it first, renamed once
/// whole, so a half-unpacked program is never found and run.
fn unpack(archive: &Path, dir: &Path) -> io::Result<()> {
    let tmp = dir.join(format!("{BUILD}.unpacking"));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp)?;
    // `unpack` writes nothing outside `tmp`, whatever the archive's paths say.
    tar::Archive::new(flate2::read::GzDecoder::new(fs::File::open(archive)?)).unpack(&tmp)?;
    if !tmp.join(BUILD).join("llama-server").is_file() {
        let _ = fs::remove_dir_all(&tmp);
        return Err(io::Error::other("the archive has no llama-server"));
    }
    let _ = fs::remove_dir_all(dir.join(BUILD));
    fs::rename(tmp.join(BUILD), dir.join(BUILD))?;
    fs::remove_dir_all(&tmp)
}

/// The model, running: `llama-server` under its watching shell.
pub struct Running {
    shell: Child,
    /// The pipe whose closing ends the program (`start`). Closed when this
    /// is dropped, and by the system when the app dies.
    alive: Option<ChildStdin>,
    /// Its address: `http://127.0.0.1:<port>`.
    pub url: String,
}

/// What the shell runs: the program in the background (its own stdin is
/// then /dev/null), and a read of the shell's stdin, the pipe the app
/// holds. The read ends when the pipe closes: the app stopped the model,
/// quit, crashed or was killed, and the program is ended then.
const WATCH: &str = r#""$@" & pid=$!; read -r _; kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null"#;

/// The pod's flags for it (`pod/embed/Dockerfile`), and this computer's:
/// its address, nothing offloaded to a GPU (the pod has none: the same
/// arithmetic), no web page of its own and nothing fetched by itself.
fn arguments(files: &Files, port: u16) -> Vec<String> {
    let mut args: Vec<String> = vec![files.server.to_string_lossy().into_owned(), "--model".into(), files.model.to_string_lossy().into_owned()];
    args.extend(["--embeddings", "--ctx-size", "2048", "--ubatch-size", "2048", "--batch-size", "2048", "--parallel", "1", "--threads", "2"].map(String::from));
    args.extend(["--host", "127.0.0.1", "--port", &port.to_string(), "--gpu-layers", "0", "--no-webui", "--offline"].map(String::from));
    args
}

/// Starts the model on a port of 127.0.0.1 that is free now; other
/// computers can't reach it. It isn't ready yet: its `/health` says when.
///
/// It can't outlive the app. It is the child of a shell whose stdin is a
/// pipe only the app holds the other end of (`WATCH`): when that end
/// closes, which the system does for a process that ended in any way, the
/// shell ends the program. What it prints goes to `log`, written anew at
/// each start: its start-up and each request's path and status, never a
/// text it was given.
#[cfg(unix)]
pub fn start(files: &Files, log: &Path) -> Result<Running, Trouble> {
    let failed = |e: io::Error| Trouble::Start(e.to_string());
    let port = TcpListener::bind(("127.0.0.1", 0)).and_then(|listener| listener.local_addr()).map_err(failed)?.port();
    let out = fs::File::create(log).map_err(failed)?;
    let mut shell = Command::new("/bin/sh")
        .arg("-c")
        .arg(WATCH)
        .arg("todayd-model")
        .args(arguments(files, port))
        // The libraries it was built with are beside it.
        .current_dir(files.server.parent().unwrap_or(Path::new("/")))
        .stdin(Stdio::piped())
        .stdout(out.try_clone().map_err(failed)?)
        .stderr(out)
        .spawn()
        .map_err(failed)?;
    let alive = shell.stdin.take();
    Ok(Running { shell, alive, url: format!("http://127.0.0.1:{port}") })
}

#[cfg(not(unix))]
pub fn start(_files: &Files, _log: &Path) -> Result<Running, Trouble> {
    Err(Trouble::Start("the model isn't run on this kind of computer".to_owned()))
}

impl Running {
    /// Whether the shell, and so the program under it, is still there.
    pub fn alive(&mut self) -> bool {
        matches!(self.shell.try_wait(), Ok(None))
    }

    /// Ends the program: the pipe is closed, the shell ends it and itself.
    /// Waits a few seconds for that, off the caller's thread.
    pub fn stop(mut self) {
        self.alive = None;
        std::thread::spawn(move || {
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(5) {
                if !matches!(self.shell.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            // It didn't go: the shell is killed. The program under it has had its signal.
            let _ = self.shell.kill();
            let _ = self.shell.wait();
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn sha256(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A pin for `bytes` at a made-up server; leaked, as a `Pin`'s words are the program's own.
    fn pin(url: &str, bytes: &[u8]) -> Pin {
        Pin { url: Box::leak(url.to_owned().into_boxed_str()), size: bytes.len() as u64, sha256: Box::leak(sha256(bytes).into_boxed_str()) }
    }

    /// How a made-up download server answers.
    #[derive(Clone, Copy, PartialEq)]
    enum Serves {
        /// The file, or the rest of it when asked from a byte on.
        Whole,
        /// The whole file whatever was asked: no `Range`.
        NoRanges,
        /// Only the first bytes, then the connection is closed.
        CutAt(usize),
    }

    /// Serves `body` on a port of this computer; the `Range` headers asked with are kept.
    async fn serve(body: Vec<u8>, how: Serves) -> (String, Arc<Mutex<Vec<Option<String>>>>, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let (ranges, asked) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicUsize::new(0)));
        let (seen, count) = (ranges.clone(), asked.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && socket.read(&mut byte).await.unwrap_or(0) == 1 {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let range = head.lines().find_map(|line| line.strip_prefix("range: bytes=")).map(|r| r.trim().to_owned());
                // Nothing of who asks beyond a plain name.
                assert!(head.contains("user-agent: file-download\r\n"), "{head}");
                seen.lock().unwrap().push(range.clone());
                count.fetch_add(1, Ordering::SeqCst);
                let from = range.as_deref().filter(|_| how != Serves::NoRanges).and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
                let (status, sent) = match from {
                    Some(from) => (format!("206 Partial Content\r\ncontent-range: bytes {from}-{}/{}", body.len() - 1, body.len()), &body[from.min(body.len())..]),
                    None => ("200 OK".to_owned(), &body[..]),
                };
                let _ = socket.write_all(format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", sent.len()).as_bytes()).await;
                let sent = if let Serves::CutAt(at) = how { &sent[..at.min(sent.len())] } else { sent };
                let _ = socket.write_all(sent).await;
                let _ = socket.shutdown().await;
            }
        });
        (url, ranges, asked)
    }

    fn body() -> Vec<u8> {
        (0..200_000u32).flat_map(|i| i.to_le_bytes()).collect()
    }

    #[tokio::test]
    async fn a_download_is_kept_under_its_name_only_with_the_hash_named() {
        let dir = tempfile::tempdir().unwrap();
        let body = body();
        let (url, _, asked) = serve(body.clone(), Serves::Whole).await;
        let dest = dir.path().join("model.gguf");
        let mut heard = Vec::new();
        fetch(&client(), &pin(&url, &body), &dest, |done, total| heard.push((done, total))).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body);
        assert!(!part_of(&dest).exists());
        assert_eq!(heard.last(), Some(&(body.len() as u64, body.len() as u64)));
        // There already: nothing is asked for again.
        fetch(&client(), &pin(&url, &body), &dest, |_, _| {}).await.unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    /// The file published isn't the one named in the code: another's hash,
    /// or more or fewer bytes. Nothing is kept, under the name or as a part.
    #[tokio::test]
    async fn a_file_with_another_hash_is_deleted_and_never_kept() {
        let dir = tempfile::tempdir().unwrap();
        let body = body();
        let mut other = body.clone();
        other[1234] ^= 1;
        let (url, _, _) = serve(other.clone(), Serves::Whole).await;
        let dest = dir.path().join("llama.tar.gz");
        assert_eq!(fetch(&client(), &pin(&url, &body), &dest, |_, _| {}).await, Err(Trouble::Different));
        assert!(!dest.exists() && !part_of(&dest).exists());
        assert_eq!(Trouble::Different.said(), "The download wasn't the expected file, so it was deleted.");

        // Longer than the file named: stopped as soon as it is.
        let mut longer = body.clone();
        longer.extend_from_slice(b"more");
        let (url, _, _) = serve(longer, Serves::Whole).await;
        assert_eq!(fetch(&client(), &pin(&url, &body), &dest, |_, _| {}).await, Err(Trouble::Different));
        assert!(!dest.exists() && !part_of(&dest).exists());

        // A part left by hand with the right size and the wrong bytes: hashed, deleted, nothing asked.
        fs::write(part_of(&dest), &other).unwrap();
        let (url, _, asked) = serve(body.clone(), Serves::Whole).await;
        assert_eq!(fetch(&client(), &pin(&url, &body), &dest, |_, _| {}).await, Err(Trouble::Different));
        assert!(!dest.exists() && !part_of(&dest).exists());
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        // The next try starts over, and takes the right file.
        fetch(&client(), &pin(&url, &body), &dest, |_, _| {}).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body);

        assert!(is(&dest, &sha256(&body)).unwrap() && !is(&dest, &sha256(&other)).unwrap());
    }

    #[tokio::test]
    async fn a_download_that_broke_off_goes_on_from_its_part() {
        let dir = tempfile::tempdir().unwrap();
        let body = body();
        let dest = dir.path().join("model.gguf");
        // The connection ends after 300,000 bytes: they are kept as the part, and nothing has the name.
        let (url, _, _) = serve(body.clone(), Serves::CutAt(300_000)).await;
        assert!(matches!(fetch(&client(), &pin(&url, &body), &dest, |_, _| {}).await, Err(Trouble::Network(_))));
        assert!(!dest.exists());
        assert_eq!(fs::read(part_of(&dest)).unwrap(), &body[..300_000]);

        // The next try asks for the rest only.
        let (url, ranges, _) = serve(body.clone(), Serves::Whole).await;
        let mut heard = Vec::new();
        fetch(&client(), &pin(&url, &body), &dest, |done, _| heard.push(done)).await.unwrap();
        assert_eq!(*ranges.lock().unwrap(), [Some("300000-".to_owned())]);
        assert_eq!(heard.first(), Some(&300_000));
        assert_eq!(fs::read(&dest).unwrap(), body);
        assert!(!part_of(&dest).exists());
    }

    #[tokio::test]
    async fn a_server_without_ranges_is_written_from_the_start_and_too_long_a_part_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let body = body();
        let dest = dir.path().join("model.gguf");
        fs::write(part_of(&dest), &body[..1000]).unwrap();
        let (url, ranges, _) = serve(body.clone(), Serves::NoRanges).await;
        fetch(&client(), &pin(&url, &body), &dest, |_, _| {}).await.unwrap();
        assert_eq!(*ranges.lock().unwrap(), [Some("1000-".to_owned())]);
        assert_eq!(fs::read(&dest).unwrap(), body);

        // A part longer than the file isn't one of it: dropped, and the file asked for whole.
        let dest = dir.path().join("again.gguf");
        fs::write(part_of(&dest), [body.clone(), vec![0; 10]].concat()).unwrap();
        let (url, ranges, _) = serve(body.clone(), Serves::Whole).await;
        fetch(&client(), &pin(&url, &body), &dest, |_, _| {}).await.unwrap();
        assert_eq!(*ranges.lock().unwrap(), [None]);
        assert_eq!(fs::read(&dest).unwrap(), body);
    }

    #[tokio::test]
    async fn a_download_that_cannot_be_reached_says_so_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let dest = dir.path().join("model.gguf");
        let got = fetch(&client(), &pin(&format!("http://{closed}/file"), b"x"), &dest, |_, _| {}).await.unwrap_err();
        assert_eq!(got.said(), "The download couldn't be reached.");
        // The address asked isn't in the words kept for the log.
        assert!(!got.detail().contains("http://"), "{}", got.detail());
        assert!(!dest.exists() && !part_of(&dest).exists());
    }

    /// An archive as the release's: a folder with the program and a link beside it.
    #[cfg(unix)]
    fn archive(dir: &Path, with_server: bool) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let from = dir.join("from").join(BUILD);
        fs::create_dir_all(&from).unwrap();
        if with_server {
            fs::write(from.join("llama-server"), "#!/bin/sh\n").unwrap();
            fs::set_permissions(from.join("llama-server"), fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::write(from.join("libllama.so.0.8.0"), "lib").unwrap();
        std::os::unix::fs::symlink("libllama.so.0.8.0", from.join("libllama.so.0")).unwrap();
        let path = dir.join("release.tar.gz");
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(fs::File::create(&path).unwrap(), flate2::Compression::fast()));
        tar.follow_symlinks(false);
        tar.append_dir_all(BUILD, &from).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn the_release_is_unpacked_whole_or_not_at_all() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let into = dir.path().join("meaning");
        fs::create_dir_all(&into).unwrap();
        unpack(&archive(dir.path(), true), &into).unwrap();
        let server = into.join(BUILD).join("llama-server");
        assert!(fs::metadata(&server).unwrap().permissions().mode() & 0o100 != 0, "it can be run");
        assert_eq!(fs::read_link(into.join(BUILD).join("libllama.so.0")).unwrap(), Path::new("libllama.so.0.8.0"));
        assert!(!into.join(format!("{BUILD}.unpacking")).exists());
        // The model isn't there yet, so the files aren't.
        assert_eq!(present(&into), None);

        // An archive without the program leaves nothing to find.
        let other = tempfile::tempdir().unwrap();
        let into = other.path().join("meaning");
        fs::create_dir_all(&into).unwrap();
        assert!(unpack(&archive(other.path(), false), &into).is_err());
        assert!(!into.join(BUILD).exists() && !into.join(format!("{BUILD}.unpacking")).exists());
    }

    #[test]
    fn the_files_are_there_only_whole() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(BUILD)).unwrap();
        fs::write(dir.path().join(BUILD).join("llama-server"), "").unwrap();
        // A model of another size isn't the one named.
        fs::write(dir.path().join(MODEL_FILE), "short").unwrap();
        assert_eq!(present(dir.path()), None);
        let file = fs::File::create(dir.path().join(MODEL_FILE)).unwrap();
        file.set_len(MODEL.size).unwrap();
        assert_eq!(present(dir.path()).unwrap().model, dir.path().join(MODEL_FILE));
    }

    #[test]
    fn the_model_is_started_for_this_computer_only_with_the_pods_flags() {
        let files = Files { server: "/data/meaning/llama-b12063/llama-server".into(), model: "/data/meaning/model.gguf".into() };
        let args = arguments(&files, 41873);
        let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap_or_else(|| panic!("{flag}")) + 1].as_str();
        assert_eq!((after("--host"), after("--port")), ("127.0.0.1", "41873"));
        // As pod/embed/Dockerfile has them.
        assert_eq!((after("--ctx-size"), after("--ubatch-size"), after("--batch-size"), after("--parallel"), after("--threads")), ("2048", "2048", "2048", "1", "2"));
        assert!(args.contains(&"--embeddings".to_owned()) && args.contains(&"--offline".to_owned()));
        // The files are the release the pod's image is built from, and each is pinned to a whole SHA-256.
        for pin in [MODEL, LINUX_X64, MACOS_ARM64] {
            assert!(pin.url.starts_with("https://") && pin.sha256.len() == 64 && pin.size > 0, "{pin:?}");
        }
        assert!(LINUX_X64.url.contains("/b12063/") && MACOS_ARM64.url.contains("/b12063/") && MODEL.url.contains("/resolve/0f741b5a6585bd53aeb15cd1372c56f2a0f65e12/"));
    }

    /// The watching shell ends what it started when the pipe closes, which
    /// is what happens when the app is gone: here a `sleep` in the model's place.
    #[cfg(unix)]
    #[test]
    fn what_the_shell_started_ends_when_the_pipe_closes() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        // The program writes its own pid, then waits as the model does.
        let script = format!("echo $$ > '{}'; exec sleep 300", pid_file.display());
        let mut shell = Command::new("/bin/sh").arg("-c").arg(WATCH).arg("todayd-model").args(["/bin/sh", "-c", &script]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let began = Instant::now();
        while !fs::read_to_string(&pid_file).is_ok_and(|pid| pid.ends_with('\n')) {
            assert!(began.elapsed() < Duration::from_secs(10), "the program started");
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid = fs::read_to_string(&pid_file).unwrap().trim().to_owned();
        let there = || Path::new("/proc").join(&pid).exists() || Command::new("kill").args(["-0", &pid]).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        assert!(there());
        // The app's end of the pipe closes, as it does when the app ends in any way.
        let running = Running { alive: shell.stdin.take(), shell, url: String::new() };
        running.stop();
        let began = Instant::now();
        while there() {
            assert!(began.elapsed() < Duration::from_secs(10), "the program ended with the pipe");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The real thing, by hand: the pinned program and model downloaded
    /// from GitHub and Hugging Face into the folder named by
    /// `TODAYD_MEANING_TRY` (kept between tries, never in the repository),
    /// the model started, a made-up journal in two languages embedded, and
    /// each entry found by a query in other words, above the profile's cutoff.
    ///
    /// ```text
    /// TODAYD_MEANING_TRY=/some/scratch/folder nice -n 19 cargo test -p todayd --lib -- --ignored --nocapture the_real_model
    /// ```
    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "downloads about 360 MB and runs the model: see its comment"]
    async fn the_real_model_is_downloaded_started_and_finds_by_meaning() {
        use todayd_core::search::{
            embed::{self, Embedder},
            meaning::{self, Vectors},
        };
        let dir = PathBuf::from(std::env::var_os("TODAYD_MEANING_TRY").expect("TODAYD_MEANING_TRY names the folder to download into"));
        let pin = program().expect("a program is named for this kind of computer");

        // Downloaded, hashed, unpacked.
        let began = Instant::now();
        let mut heard: Vec<(What, u64, u64)> = Vec::new();
        let files = ensure(&dir, |what, done, total| heard.push((what, done, total))).await.unwrap();
        let downloaded = |what| heard.iter().filter(|h| h.0 == what).map(|h| h.1).max().unwrap_or(0) - heard.iter().filter(|h| h.0 == what).map(|h| h.1).min().unwrap_or(0);
        println!("files ready in {:.1} s: downloaded now {} bytes of the program ({} in all) and {} of the model ({} in all)", began.elapsed().as_secs_f32(), downloaded(What::Program), pin.size, downloaded(What::Model), MODEL.size);
        assert!(is(&files.model, MODEL.sha256).unwrap());
        assert_eq!(present(&dir), Some(files.clone()));

        // Started, on this computer only.
        let log = dir.join("llama-server.log");
        let began = Instant::now();
        let mut running = start(&files, &log).unwrap();
        let profile = meaning::profile(meaning::DEFAULT_MODEL).unwrap();
        let model = embed::Server::local(&running.url, profile);
        model.until_healthy(Duration::from_secs(120)).await.unwrap_or_else(|e| panic!("{e}: {}", fs::read_to_string(&log).unwrap_or_default()));
        println!("the model answered /health {:.2} s after its start, at {}", began.elapsed().as_secs_f32(), running.url);
        assert!(embed::on_this_computer(&running.url) && running.alive());
        let port: u16 = running.url.rsplit(':').next().unwrap().parse().unwrap();
        // This computer's address on its network, if it has one (nothing is sent to find it): the model doesn't listen there.
        let outside = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|socket| socket.connect("192.0.2.1:9").and_then(|()| socket.local_addr())).ok().filter(|addr| !addr.ip().is_loopback() && !addr.ip().is_unspecified());
        match outside {
            Some(addr) => {
                let reached = std::net::TcpStream::connect_timeout(&std::net::SocketAddr::new(addr.ip(), port), Duration::from_secs(2));
                println!("from this computer's network address {}: {}", addr.ip(), if reached.is_ok() { "REACHED" } else { "refused" });
                assert!(reached.is_err(), "the model listens on 127.0.0.1 only");
            }
            None => println!("no network address to try the model from"),
        }

        // A made-up journal, English and Korean, embedded as the app does it.
        let journal = tempfile::tempdir().unwrap();
        let root = journal.path().join("journal");
        fs::create_dir_all(root.join("notes")).unwrap();
        let entries = [
            ("08:10", "Took Miso to the animal clinic. The doctor says her paw is healing well."),
            ("09:30", "회사 근처에 새로 생긴 국수집에서 점심을 먹었다. 국물이 진하고 맛있었다."),
            ("11:00", "Renewed the car insurance. The premium went up a little this year."),
            ("14:20", "주말에 강변을 따라 자전거를 두 시간 탔다."),
            ("16:45", "Finished the quarterly report and sent it to the whole team."),
            ("19:05", "할머니 생신 선물로 목도리를 샀다."),
        ];
        let day: String = entries.iter().map(|(time, text)| format!("<!-- entry {time} -->\n{text}\n\n")).collect();
        fs::write(root.join("2026-11-18.md"), day).unwrap();
        fs::write(root.join("notes/Recipes.md"), "---\nstatus: active\n---\n> What we cook at home.\n\n## Soup\nSimmer the anchovy stock for twenty minutes before the radish goes in.\n").unwrap();
        let vectors = Arc::new(Vectors::open(&journal.path().join("vectors"), &root, profile).unwrap());
        let began = Instant::now();
        assert_eq!(embed::catch_up(&model, &vectors).await.unwrap(), 2);
        let (_, chunks) = vectors.counts();
        println!("embedded the day's {chunks} entries and the note in {:.2} s", began.elapsed().as_secs_f32());
        assert_eq!(chunks, entries.len());
        // Nothing changed: nothing is embedded again.
        assert_eq!(embed::catch_up(&model, &vectors).await.unwrap(), 0);

        // Each found by a query in other words or the other language, first and above the cutoff (`search` drops what is under it).
        let asked = [("my pet at the vet", "08:10"), ("noodles for lunch", "09:30"), ("자동차 보험 갱신", "11:00"), ("cycling by the river", "14:20"), ("분기 보고서 제출", "16:45"), ("a birthday present for grandma", "19:05")];
        let mut took = Duration::ZERO;
        for (query, entry) in asked {
            let began = Instant::now();
            let vector = model.embed_query(query).await.unwrap();
            took += began.elapsed();
            let found = vectors.search(&vector, "2026-11-18", None, 10).unwrap();
            println!("{query:?}: {}", found.iter().map(|hit| format!("{} {:.3}", hit.label, hit.score)).collect::<Vec<_>>().join(", "));
            let first = found.first().unwrap_or_else(|| panic!("{query:?} found nothing above {:?}", profile.related));
            assert_eq!(first.label, entry, "{query:?}");
            assert!(first.score >= profile.related.unwrap());
        }
        println!("a query's vector took {:.0} ms on average", took.as_secs_f64() * 1000.0 / asked.len() as f64);
        let vector = model.embed_query("how long to cook the broth").await.unwrap();
        let notes = vectors.search_notes(&vector, 3);
        println!("the note: {:?}", notes.iter().map(|n| (n.heading.as_str(), n.score)).collect::<Vec<_>>());
        assert_eq!(notes.first().map(|n| (n.note.as_str(), n.heading.as_str())), Some(("Recipes", "Soup")));

        // What it printed holds none of the journal's text.
        let printed = fs::read_to_string(&log).unwrap();
        assert!(!printed.contains("Miso") && !printed.contains("국수집") && !printed.contains("my pet"), "the log holds a text it was given");

        // Stopped: the pipe closes, the shell ends the program, nothing answers.
        running.stop();
        let began = Instant::now();
        while model.healthy().await {
            assert!(began.elapsed() < Duration::from_secs(10), "the model ended with its pipe");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        println!("the model was gone {:.2} s after its stop", began.elapsed().as_secs_f32());
    }
}

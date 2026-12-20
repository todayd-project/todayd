//! A git repo as storage (STOR-2), written for a private repo on GitHub and
//! likely to work with any git host over SSH. Driven through the `git` and
//! `git-lfs` commands (the epic's Q2), in a bare clone in the pod's data
//! (`storage/repo.git`), never in the journal's folder.
//!
//! - A snapshot asks the remote where its branch is (`ls-remote`, one small
//!   request), fetches only if it moved, and lists the branch's tree. A
//!   file's version is its blob id; a file's content hash is worked out once
//!   per blob, and for an LFS pointer is the one it names.
//! - A write is one commit made without a working tree (a temporary index,
//!   `write-tree`, `commit-tree`) on the snapshot's commit, pushed without
//!   force. A push refused because the branch moved refuses the whole batch,
//!   and the engine plans it again from a new snapshot.
//! - Attachments go through Git LFS when `.gitattributes` says so; a repo
//!   without one gets ours with the first commit. The pod writes LFS objects
//!   into the bare repo itself (named by the sha256 it already has) and
//!   uploads them with `git lfs push --object-id` before the push.
//! - SSH uses the journal's deploy key only, and GitHub's host keys, pinned
//!   here; another host's key is learned on first use.
//! - Before each push to GitHub, the repo is read without the key over
//!   HTTPS: if that works, the repo is public and nothing is pushed.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};

use todayd_core::{
    attachments, journal,
    sync::{paths, sha256_hex},
};

use super::{Batch, Change, Snapshot, Storage, Stored, Version, Written};

/// GitHub's SSH host keys, from https://api.github.com/meta (checked
/// against `ssh-keyscan github.com` on 2026-10-28).
const GITHUB_HOST_KEYS: &str = "\
github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl
github.com ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBEmKSENjQEezOmxkZMy7opKgwFB9nkt5YRrYMjNuG5N87uRgg6CLrbo5wAdT/y6v0mKV0U2w0WZ2YB/++Tpockg=
github.com ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgQCj7ndNxQowgcQnjshcLrqPEiiphnt+VTTvDP6mHBL9j1aNUkY4Ue1gvwnGLVlOhGeYrnZaMgRK6+PKCUXaDbC7qtbW8gIkhL7aGCsOr/C56SJMy/BCZfxd1nWzAOxSDPgVsmerOBYfNqltV9/hWCqBywINIR+5dIg6JTJ72pcEpEjcYgXkE2YEFXV1JHnsKgbLWNlhScqb2UmyRkQyytRLtL+38TGxkxCflmO+5Z8CSSNY7GidjMIZ7Q4zMjA2n1nGrlTDkzwDCsw+wqFPGQA179cnfGWOWRVruj16z6XyvxvjJwbz0wQZ75XK5tKSb7FNyeIEs4TT4jk+S4dhPeAUC5y+bDYirYgM4GC7uEnztnZyaVWQ7B381AK4Qdrwt51ZqExKbQpTUNn+EjqoTwvqNj4kqx5QUCI0ThS/YkOxJCXmPUWZbhjpCg56i+2aB6CmK2JGhn57K5mj0MNdBXA4/WnwH6XoPWJzK5Nyu2zB3nAZp+S5hpQs+p1vN1/wsjk=
";

/// The `.gitattributes` a repo without one gets: attachments through LFS.
const ATTRIBUTES: &str = "attachments/** filter=lfs diff=lfs merge=lfs -text\n";
const LFS_SPEC: &str = "version https://git-lfs.github.com/spec/v1\n";
const KEY: &str = "deploy_key";
const AUTHOR: (&str, &str) = ("todayd pod", "pod@todayd.invalid");
const NO_OBJECT: &str = "0000000000000000000000000000000000000000";

pub struct Git {
    url: String,
    branch: String,
    /// The journal's storage folder in the pod's data.
    dir: PathBuf,
    /// Check the repo isn't public before pushing (`false` in tests, whose
    /// repos are on disk).
    refuse_public: bool,
    /// Each blob's content hash, by blob id.
    blobs: Mutex<HashMap<String, Blob>>,
    /// The last snapshot's tree, which the next write commits on.
    last: Mutex<Option<Tree>>,
}

#[derive(Clone)]
struct Blob {
    sha256: String,
    /// An LFS pointer: the object's sha256.
    lfs: Option<String>,
}

#[derive(Clone)]
struct Tree {
    commit: Option<String>,
    /// The journal's files, by path: their blob ids.
    files: BTreeMap<String, String>,
    /// Attachments go through LFS.
    lfs: bool,
    /// The repo has a `.gitattributes`.
    attributes: bool,
}

impl Git {
    pub fn new(dir: &Path, url: &str, branch: &str) -> Self {
        Self {
            url: url.to_owned(),
            branch: branch.to_owned(),
            dir: dir.to_owned(),
            refuse_public: github_https(url).is_some(),
            blobs: Mutex::default(),
            last: Mutex::default(),
        }
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo.git")
    }

    fn branch_ref(&self) -> String {
        format!("refs/heads/{}", self.branch)
    }

    /// `git` in the bare repo, apart from any git settings of the machine's
    /// and with this journal's key and known hosts.
    fn command(&self) -> Command {
        let mut command = Command::new("git");
        let quote = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"));
        let strict = if self.url.contains("github.com") { "yes" } else { "accept-new" };
        let ssh = format!(
            "ssh -F /dev/null -i {} -o IdentitiesOnly=yes -o UserKnownHostsFile={} -o StrictHostKeyChecking={strict} -o BatchMode=yes -o ConnectTimeout=20",
            quote(&self.dir.join(KEY)),
            quote(&self.dir.join("known_hosts")),
        );
        command
            .env("GIT_DIR", self.repo())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_SSH_COMMAND", ssh)
            .env("LC_ALL", "C")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_WORK_TREE");
        command
    }

    /// Runs `git args`, with `input` on its stdin; its output, or an error
    /// in plain words.
    fn git(&self, args: &[&str], input: Option<&[u8]>) -> io::Result<Vec<u8>> {
        self.run(self.command().args(args), input)
    }

    fn run(&self, command: &mut Command, input: Option<&[u8]>) -> io::Result<Vec<u8>> {
        let output = run(command, input)?;
        if !output.status.success() {
            return Err(io::Error::other(plain(&String::from_utf8_lossy(&output.stderr))));
        }
        Ok(output.stdout)
    }

    /// Makes the bare repo if it is missing, and points it at the remote.
    /// Writes its settings only when they differ, so a check running beside
    /// a sync (they don't wait for each other) doesn't trip on git's lock.
    fn prepare(&self) -> io::Result<()> {
        if !self.repo().join("HEAD").exists() {
            fs::create_dir_all(self.repo())?;
            self.git(&["init", "--bare", "-q", "-b", &self.branch], None)?;
        }
        for (key, value) in [("remote.origin.url", self.url.as_str()), ("lfs.locksverify", "false")] {
            let now = self.git(&["config", "--get", key], None).unwrap_or_default();
            if String::from_utf8_lossy(&now).trim() != value {
                self.git(&["config", key, value], None)?;
            }
        }
        // A key written back from the pod's lasting copy has an ordinary
        // file's mode, and ssh ignores a private key others can read: the
        // repo then refuses the pod, as if the key weren't added there.
        let key = self.dir.join(KEY);
        if let Ok(meta) = fs::metadata(&key)
            && meta.permissions().mode() & 0o077 != 0
        {
            fs::set_permissions(&key, fs::Permissions::from_mode(0o600))?;
        }
        // Ours, then any host learned on first use.
        let known = self.dir.join("known_hosts");
        let learned = fs::read_to_string(&known).unwrap_or_default();
        let others: String = learned.lines().filter(|l| !l.starts_with("github.com ")).map(|l| format!("{l}\n")).collect();
        let text = format!("{GITHUB_HOST_KEYS}{others}");
        if text != learned {
            journal::atomic_write(&known, text.as_bytes())?;
        }
        Ok(())
    }

    /// The remote branch's commit; `None` for an empty repo or no branch.
    fn remote_head(&self) -> io::Result<Option<String>> {
        let out = self.git(&["ls-remote", "origin", &self.branch_ref()], None)?;
        Ok(String::from_utf8_lossy(&out).split_whitespace().next().map(str::to_owned))
    }

    fn local_head(&self) -> Option<String> {
        let out = self.git(&["rev-parse", "--verify", "-q", &self.branch_ref()], None).ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|s| !s.is_empty())
    }

    /// Hashes of the blobs not seen before, read in one `cat-file --batch`.
    fn learn(&self, ids: &[&str]) -> io::Result<()> {
        let mut blobs = self.blobs.lock().unwrap();
        let new: Vec<&str> = ids.iter().copied().filter(|id| !blobs.contains_key(*id)).collect();
        if new.is_empty() {
            return Ok(());
        }
        let input: String = new.iter().map(|id| format!("{id}\n")).collect();
        let out = self.git(&["cat-file", "--batch"], Some(input.as_bytes()))?;
        let mut rest = &out[..];
        for id in new {
            let end = rest.iter().position(|b| *b == b'\n').ok_or_else(|| io::Error::other("git cat-file: short output"))?;
            let header = String::from_utf8_lossy(&rest[..end]).into_owned();
            let size: usize = header.rsplit(' ').next().and_then(|s| s.parse().ok()).ok_or_else(|| io::Error::other(format!("git cat-file: {header}")))?;
            let content = &rest[end + 1..end + 1 + size];
            blobs.insert(id.to_owned(), Blob { sha256: sha256_hex(content), lfs: pointer(content) });
            rest = &rest[end + 1 + size + 1..];
        }
        Ok(())
    }

    /// Where the LFS object with hash `oid` is kept in the bare repo.
    fn lfs_object(&self, oid: &str) -> PathBuf {
        self.repo().join("lfs/objects").join(&oid[..2]).join(&oid[2..4]).join(oid)
    }

    /// Whether the repo can be read without the key: then it is public.
    fn is_public(&self) -> bool {
        let Some(https) = github_https(&self.url) else {
            return false;
        };
        let mut command = self.command();
        command.env_remove("GIT_SSH_COMMAND").args(["ls-remote", "-q", &https]);
        run(&mut command, None).is_ok_and(|out| out.status.success())
    }

    /// Checks the pod can read the repo and push to it, and that it is
    /// private. A plain reason if not.
    pub fn check(&self) -> io::Result<()> {
        self.prepare()?;
        self.remote_head()?;
        if self.refuse_public && self.is_public() {
            return Err(io::Error::other(PUBLIC));
        }
        // Deleting a branch that isn't there: refused for a read-only key
        // before anything is sent.
        self.git(&["push", "--dry-run", "--porcelain", "origin", ":refs/heads/todayd-check"], None).map(|_| ())
    }

    /// The branch's tree at `commit`: the journal's files by their blob
    /// ids, and whether attachments go through LFS.
    fn tree(&self, commit: Option<String>) -> io::Result<Tree> {
        let mut tree = Tree { commit, files: BTreeMap::new(), lfs: true, attributes: false };
        let mut attributes = None;
        if let Some(commit) = &tree.commit {
            let out = self.git(&["ls-tree", "-r", "-z", "--full-tree", commit], None)?;
            for entry in out.split(|b| *b == 0).filter(|e| !e.is_empty()) {
                let entry = String::from_utf8_lossy(entry);
                let Some((meta, path)) = entry.split_once('\t') else { continue };
                let meta: Vec<&str> = meta.split(' ').collect();
                // Regular files only: not links, folders of other repos.
                if meta.len() != 3 || meta[1] != "blob" || !matches!(meta[0], "100644" | "100755") {
                    continue;
                }
                if path == ".gitattributes" {
                    attributes = Some(meta[2].to_owned());
                } else if paths::check(path).is_ok() {
                    tree.files.insert(path.to_owned(), meta[2].to_owned());
                }
            }
        }
        if let Some(id) = &attributes {
            tree.attributes = true;
            // Ours is known by its id, without reading it: an export's
            // clone has no file's content (`export_once`).
            if *id != blob_id(ATTRIBUTES.as_bytes()) {
                let text = self.git(&["cat-file", "blob", id], None)?;
                let text = String::from_utf8_lossy(&text);
                tree.lfs = text.lines().any(|l| l.trim_start().starts_with("attachments/") && l.contains("filter=lfs"));
            }
        }
        Ok(tree)
    }

    /// Commits `lines` (`update-index --index-info`) on `tree`, without a
    /// working tree, and pushes it without force. The commit, or `None` if
    /// the push was refused because the branch moved on.
    fn commit(&self, tree: &Tree, lines: &str, message: &str) -> io::Result<Option<String>> {
        let index = self.dir.join("index.tmp");
        let _ = fs::remove_file(&index);
        let with_index = |args: &[&str], input: Option<&[u8]>| {
            let mut command = self.command();
            command.env("GIT_INDEX_FILE", &index).args(args);
            self.run(&mut command, input)
        };
        match &tree.commit {
            Some(commit) => with_index(&["read-tree", commit], None)?,
            None => with_index(&["read-tree", "--empty"], None)?,
        };
        let mut lines = lines.to_owned();
        if !tree.attributes {
            let id = String::from_utf8_lossy(&self.git(&["hash-object", "-w", "--stdin"], Some(ATTRIBUTES.as_bytes()))?).trim().to_owned();
            lines.push_str(&format!("100644 {id}\t.gitattributes\n"));
        }
        with_index(&["update-index", "--add", "--index-info"], Some(lines.as_bytes()))?;
        // An export's clone doesn't have the files it leaves as they are.
        let new_tree = String::from_utf8_lossy(&with_index(&["write-tree", "--missing-ok"], None)?).trim().to_owned();
        let _ = fs::remove_file(&index);

        let mut command = self.command();
        command
            .env("GIT_AUTHOR_NAME", AUTHOR.0)
            .env("GIT_AUTHOR_EMAIL", AUTHOR.1)
            .env("GIT_COMMITTER_NAME", AUTHOR.0)
            .env("GIT_COMMITTER_EMAIL", AUTHOR.1)
            .args(["commit-tree", &new_tree, "-F", "-"]);
        if let Some(parent) = &tree.commit {
            command.args(["-p", parent]);
        }
        let commit = String::from_utf8_lossy(&self.run(&mut command, Some(message.as_bytes()))?).trim().to_owned();
        let refspec = format!("{commit}:{}", self.branch_ref());
        let output = run(self.command().args(["push", "--porcelain", "origin", &refspec]), None)?;
        if !output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if stdout.lines().any(|l| l.starts_with('!') && l.contains("[rejected]")) {
                return Ok(None);
            }
            return Err(io::Error::other(plain(&String::from_utf8_lossy(&output.stderr))));
        }
        self.git(&["update-ref", &self.branch_ref(), &commit], None)?;
        Ok(Some(commit))
    }

    /// Brings the repo's journal files to `files`, the journal as the pod
    /// has it, in one commit (docs/epics/private-pod-store.md, PP-B2):
    /// changed and new files written, files the journal doesn't have
    /// removed, a file changed in the repo written over, everything else in
    /// the repo left alone. Nothing comes from the repo. `read` gives a
    /// file's bytes.
    ///
    /// The repo is compared by git's own ids, which need no content from
    /// it: a text file's id is worked out from the pod's bytes, and an
    /// attachment's from its pointer, which its hash and size give. So the
    /// clone is the branch's last commit without its files, an attachment
    /// already there is neither read nor sent, and nothing is kept between
    /// exports: one cut short starts over, and sends no object LFS has.
    /// `progress` hears how far it is (`api::Progress`).
    pub fn export(&self, files: &BTreeMap<String, Have>, read: &dyn Fn(&str) -> io::Result<Vec<u8>>, progress: &dyn Fn(&str, usize, usize)) -> io::Result<Exported> {
        for _ in 0..3 {
            if let Some(exported) = self.export_once(files, read, progress)? {
                return Ok(exported);
            }
        }
        Err(io::Error::other("The repo kept changing while the export ran: try again"))
    }

    /// One try at an export; `None` if the branch moved on meanwhile.
    fn export_once(&self, files: &BTreeMap<String, Have>, read: &dyn Fn(&str) -> io::Result<Vec<u8>>, progress: &dyn Fn(&str, usize, usize)) -> io::Result<Option<Exported>> {
        progress("checking", 0, files.len());
        self.prepare()?;
        let remote = self.remote_head()?;
        if remote != self.local_head() {
            match &remote {
                Some(_) => {
                    let refspec = format!("+{0}:{0}", self.branch_ref());
                    self.git(&["fetch", "-q", "--no-tags", "--depth", "1", "--filter=blob:none", "origin", &refspec], None)?;
                }
                None => {
                    self.git(&["update-ref", "-d", &self.branch_ref()], None)?;
                }
            }
        }
        let tree = self.tree(remote)?;
        if files.is_empty() && !tree.files.is_empty() {
            return Err(io::Error::other("The journal has no files: nothing is exported, and the repo is left as it is"));
        }
        if self.refuse_public && self.is_public() {
            return Err(io::Error::other(PUBLIC));
        }
        let hash_object = |content: &[u8]| -> io::Result<String> { Ok(String::from_utf8_lossy(&self.git(&["hash-object", "-w", "--stdin"], Some(content))?).trim().to_owned()) };

        let mut exported = Exported::default();
        let mut lines = String::new();
        // Attachments that differ, to send through LFS.
        let mut images: Vec<&String> = Vec::new();
        for (i, (path, have)) in files.iter().enumerate() {
            // Every 50: a text file is read and hashed in well under a millisecond.
            if i % 50 == 0 {
                progress("checking", i, files.len());
            }
            let there = tree.files.get(path);
            if tree.lfs && path.starts_with("attachments/") {
                if there != Some(&blob_id(&lfs_pointer(&have.sha256, have.size))) {
                    images.push(path);
                }
                continue;
            }
            let mut bytes = read(path)?;
            // In the repo a day's or note's images are folded, so GitHub
            // doesn't draw them at full size; the journal stays as it is.
            if path.ends_with(".md") {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    bytes = attachments::fold_images(text).into_bytes();
                }
            }
            if there != Some(&blob_id(&bytes)) {
                lines.push_str(&format!("100644 {}\t{path}\n", hash_object(&bytes)?));
                exported.written.push(path.clone());
            }
        }
        // A few at a time: their bytes are in the clone only until LFS
        // has them, and the clone may be memory.
        let mut at = 0;
        while at < images.len() {
            progress("images", at, images.len());
            let mut batch: Vec<(&String, String, PathBuf)> = Vec::new();
            let mut size = 0;
            while at < images.len() && (batch.is_empty() || size < LFS_BATCH) {
                let path = images[at];
                at += 1;
                let bytes = read(path)?;
                let sha256 = sha256_hex(&bytes);
                let object = self.lfs_object(&sha256);
                fs::create_dir_all(object.parent().expect("has a parent"))?;
                journal::atomic_write(&object, &bytes)?;
                size += bytes.len();
                batch.push((path, String::from_utf8(lfs_pointer(&sha256, bytes.len() as u64)).expect("text"), object));
            }
            let mut args = vec!["lfs", "push", "--object-id", "origin"];
            let oids: Vec<String> = batch.iter().map(|(_, _, object)| object.file_name().expect("named by its hash").to_string_lossy().into_owned()).collect();
            args.extend(oids.iter().map(String::as_str));
            let pushed = self.git(&args, None);
            for (path, pointer, object) in batch {
                let _ = fs::remove_file(&object);
                match &pushed {
                    Ok(_) => {
                        lines.push_str(&format!("100644 {}\t{path}\n", hash_object(pointer.as_bytes())?));
                        exported.written.push(path.clone());
                    }
                    // LFS can refuse them (GitHub: a quota or budget used
                    // up) while the days still go in.
                    Err(e) => exported.failed.push((path.clone(), e.to_string())),
                }
            }
        }
        for path in tree.files.keys().filter(|path| !files.contains_key(*path)) {
            lines.push_str(&format!("0 {NO_OBJECT}\t{path}\n"));
            exported.removed.push(path.clone());
        }
        if lines.is_empty() {
            return Ok(Some(exported));
        }
        progress("saving", 0, 0);
        exported.written.sort();
        let changed: Vec<(String, Option<String>)> = exported.written.iter().chain(&exported.removed).map(|path| (path.clone(), None)).collect();
        Ok(self.commit(&tree, &lines, &format!("Export: {}", super::message(&changed)))?.map(|_| exported))
    }
}

const PUBLIC: &str = "The repo is public: the pod writes a journal to a private repo only. Make it private on GitHub (Settings, General, Danger Zone)";

impl Storage for Git {
    fn snapshot(&self) -> io::Result<Snapshot> {
        self.prepare()?;
        let remote = self.remote_head()?;
        if remote != self.local_head() {
            match &remote {
                Some(_) => {
                    let refspec = format!("+{0}:{0}", self.branch_ref());
                    self.git(&["fetch", "-q", "--no-tags", "origin", &refspec], None)?;
                }
                None => {
                    self.git(&["update-ref", "-d", &self.branch_ref()], None)?;
                }
            }
        }
        let tree = self.tree(remote)?;
        let ids: Vec<&str> = tree.files.values().map(String::as_str).collect();
        self.learn(&ids)?;
        let blobs = self.blobs.lock().unwrap();
        let mut snapshot = Snapshot::default();
        for (path, id) in &tree.files {
            let blob = &blobs[id];
            let sha256 = match &blob.lfs {
                Some(oid) if path.starts_with("attachments/") => oid.clone(),
                _ => blob.sha256.clone(),
            };
            snapshot.files.insert(path.clone(), Stored { version: id.clone(), sha256: Some(sha256) });
        }
        drop(blobs);
        *self.last.lock().unwrap() = Some(tree);
        Ok(snapshot)
    }

    fn read(&self, path: &str, version: &Version) -> io::Result<Vec<u8>> {
        let bytes = self.git(&["cat-file", "blob", version], None)?;
        let Some(oid) = pointer(&bytes).filter(|_| path.starts_with("attachments/")) else {
            return Ok(bytes);
        };
        let object = self.lfs_object(&oid);
        if !object.exists() {
            self.git(&["lfs", "fetch", "origin", &self.branch_ref(), "-I", path], None)?;
        }
        let bytes = fs::read(&object).map_err(|e| io::Error::new(e.kind(), format!("{path}: the LFS object isn't in the repo ({e})")))?;
        if sha256_hex(&bytes) != oid {
            return Err(io::Error::other(format!("{path}: the LFS object doesn't match its pointer")));
        }
        Ok(bytes)
    }

    fn write(&self, batch: Batch) -> io::Result<Written> {
        let tree = self.last.lock().unwrap().clone().ok_or_else(|| io::Error::other("No snapshot to write on"))?;
        let mut written = Written::default();
        let mut changes = Vec::new();
        for change in batch.changes {
            let expected = match &change {
                Change::Put { expect, .. } => expect.as_ref(),
                Change::Delete { expect, .. } => Some(expect),
            };
            if tree.files.get(change.path()) == expected {
                changes.push(change);
            } else {
                written.refused.push(change.path().to_owned());
            }
        }
        if changes.is_empty() {
            return Ok(written);
        }
        if self.refuse_public && self.is_public() {
            return Err(io::Error::other(PUBLIC));
        }

        // Images first: LFS can refuse them (GitHub: a quota or budget used
        // up) while the days still go in. Those wait, with why.
        if tree.lfs {
            let mut uploads = Vec::new();
            for change in &changes {
                if let Change::Put { path, bytes, .. } = change
                    && path.starts_with("attachments/")
                {
                    let sha256 = sha256_hex(bytes);
                    let object = self.lfs_object(&sha256);
                    if !object.exists() {
                        fs::create_dir_all(object.parent().expect("has a parent"))?;
                        journal::atomic_write(&object, bytes)?;
                    }
                    uploads.push(sha256);
                }
            }
            if !uploads.is_empty() {
                let mut args = vec!["lfs", "push", "--object-id", "origin"];
                args.extend(uploads.iter().map(String::as_str));
                if let Err(e) = self.git(&args, None) {
                    let (images, rest): (Vec<Change>, Vec<Change>) =
                        changes.into_iter().partition(|c| matches!(c, Change::Put { path, .. } if path.starts_with("attachments/")));
                    written.failed.extend(images.iter().map(|c| (c.path().to_owned(), e.to_string())));
                    changes = rest;
                    if changes.is_empty() {
                        return Ok(written);
                    }
                }
            }
        }

        let mut lines = String::new();
        let mut versions = BTreeMap::new();
        let mut blobs = Vec::new();
        for change in &changes {
            match change {
                Change::Put { path, bytes, .. } => {
                    let sha256 = sha256_hex(bytes);
                    let (content, lfs) = if tree.lfs && path.starts_with("attachments/") {
                        (lfs_pointer(&sha256, bytes.len() as u64), Some(sha256.clone()))
                    } else {
                        (bytes.clone(), None)
                    };
                    let id = String::from_utf8_lossy(&self.git(&["hash-object", "-w", "--stdin"], Some(&content))?).trim().to_owned();
                    lines.push_str(&format!("100644 {id}\t{path}\n"));
                    blobs.push((id.clone(), Blob { sha256: sha256_hex(&content), lfs }));
                    versions.insert(path.clone(), Some(id));
                }
                Change::Delete { path, .. } => {
                    lines.push_str(&format!("0 {NO_OBJECT}\t{path}\n"));
                    versions.insert(path.clone(), None);
                }
            }
        }
        let committed: Vec<(String, Option<String>)> =
            changes.iter().map(|c| (c.path().to_owned(), batch.writers.get(c.path()).cloned().flatten())).collect();
        // The branch moved since the snapshot: plan again.
        let Some(commit) = self.commit(&tree, &lines, &super::message(&committed))? else {
            written.refused.extend(changes.iter().map(|c| c.path().to_owned()));
            return Ok(written);
        };

        let mut known = self.blobs.lock().unwrap();
        known.extend(blobs);
        drop(known);
        let mut files = tree.files;
        for (path, version) in &versions {
            match version {
                Some(id) => files.insert(path.clone(), id.clone()),
                None => files.remove(path),
            };
        }
        *self.last.lock().unwrap() = Some(Tree { commit: Some(commit), files, lfs: tree.lfs, attributes: true });
        written.done = versions;
        Ok(written)
    }
}

/// A file of the journal as the pod has it, for an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Have {
    pub sha256: String,
    pub size: u64,
}

/// What an export did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Exported {
    /// Written to the repo: new, or not as the repo had them.
    pub written: Vec<String>,
    /// Removed from the repo: the journal doesn't have them.
    pub removed: Vec<String>,
    /// Attachments LFS refused, with why: not in this commit.
    pub failed: Vec<(String, String)>,
}

/// The most attachments' bytes an export holds in its clone at a time.
const LFS_BATCH: usize = 16 << 20;

/// The id git gives a file of this content (SHA-1, as GitHub's repos use).
fn blob_id(content: &[u8]) -> String {
    let mut hashed = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY);
    hashed.update(format!("blob {}\0", content.len()).as_bytes());
    hashed.update(content);
    hashed.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The pointer that stands in the repo for an attachment kept in LFS.
fn lfs_pointer(sha256: &str, size: u64) -> Vec<u8> {
    format!("{LFS_SPEC}oid sha256:{sha256}\nsize {size}\n").into_bytes()
}

/// Runs `command` with `input` on its stdin, written from another thread
/// so a command writing much output doesn't wait on us.
fn run(command: &mut Command, input: Option<&[u8]>) -> io::Result<std::process::Output> {
    let mut child = command
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("Could not run git: {e}")))?;
    let writer = input.map(|input| {
        let mut stdin = child.stdin.take().expect("piped");
        let input = input.to_vec();
        std::thread::spawn(move || stdin.write_all(&input))
    });
    let output = child.wait_with_output()?;
    if let Some(writer) = writer {
        // A command that stopped early leaves its input unread: its status
        // says why.
        let _ = writer.join();
    }
    Ok(output)
}

/// The LFS object an LFS pointer names, by its sha256.
fn pointer(content: &[u8]) -> Option<String> {
    if content.len() > 512 {
        return None;
    }
    let text = std::str::from_utf8(content).ok()?;
    let rest = text.strip_prefix(LFS_SPEC)?;
    let oid = rest.lines().find_map(|l| l.strip_prefix("oid sha256:"))?;
    (oid.len() == 64 && oid.bytes().all(|b| b.is_ascii_hexdigit())).then(|| oid.to_ascii_lowercase())
}

/// The HTTPS address of a GitHub repo given by its SSH address, to check
/// it isn't public; `None` for other hosts.
pub fn github_https(url: &str) -> Option<String> {
    let rest = url.strip_prefix("git@github.com:").or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    let repo = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = repo.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (parts.next().is_none() && !owner.is_empty() && !name.is_empty()).then(|| format!("https://github.com/{owner}/{name}.git"))
}

/// A repo's address for the pod, from what a person types: `me/journal`
/// and `github.com/me/journal` (GitHub), an `https://` address (any host),
/// which become SSH addresses, or an SSH or `file://` address as it is.
pub fn repo_url(input: &str) -> Result<String, &'static str> {
    let input = input.trim().trim_end_matches('/');
    if input.starts_with("git@") || input.starts_with("ssh://") || input.starts_with("file://") {
        return Ok(input.to_owned());
    }
    let rest = input.strip_prefix("https://").or_else(|| input.strip_prefix("http://")).unwrap_or(input);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let parts: Vec<&str> = rest.trim_end_matches(".git").split('/').collect();
    let (host, path) = match parts.as_slice() {
        [owner, name] if !owner.contains('.') => ("github.com", vec![*owner, *name]),
        [host, path @ ..] if host.contains('.') && path.len() >= 2 => (*host, path.to_vec()),
        _ => return Err("Give the repo as github.com/you/journal, or its SSH address (git@github.com:you/journal.git)"),
    };
    let ok = |p: &&str| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if !path.iter().all(ok) || !host.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) {
        return Err("That doesn't look like a repo's address");
    }
    Ok(format!("git@{host}:{}.git", path.join("/")))
}

/// The GitHub page to add a deploy key to the repo at `url` on.
pub fn key_page(url: &str) -> Option<String> {
    github_https(url).map(|https| format!("{}/settings/keys/new", https.trim_end_matches(".git")))
}

/// `plain`'s reasons for a repo that doesn't take the pod's key: an
/// export says what to do instead (`export_reason`).
pub const REFUSED: &str = "The repo refused the pod's key: add it as a deploy key in the repo's Settings, Deploy keys, with \"Allow write access\"";
pub const NOT_FOUND: &str = "No such repo, or the pod's key isn't added to it";

/// A failed export's reason, from `plain`'s: when the repo doesn't take
/// the pod's key, past the setup's Check that showed it, the way back is
/// to connect again, which shows a key to add. Safe to repeat, since an
/// export sends only what the repo doesn't have.
pub fn export_reason(reason: String) -> String {
    let what = match reason.as_str() {
        REFUSED => "The repo refused the pod's key",
        NOT_FOUND => "No such repo, or the pod's key isn't added to it",
        _ => return reason,
    };
    format!("{what}. Disconnect and export again: you'll get a new key to add to the repo, with \"Allow write access\". Only files the repo doesn't have yet are sent")
}

/// What git's error output means, in plain words.
pub fn plain(stderr: &str) -> String {
    let has = |s: &str| stderr.contains(s);
    let reason = if has("marked as read only") || has("read-only") || has("Write access to repository not granted") {
        "The deploy key is read-only: on GitHub, in the repo's Settings, Deploy keys, edit it and tick \"Allow write access\""
    } else if has("Permission denied (publickey)") {
        REFUSED
    } else if has("Repository not found") || has("does not appear to be a git repository") || has("does not exist") {
        NOT_FOUND
    } else if has("Host key verification failed") || has("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        "The server's host key isn't the one the pod knows: not connecting"
    } else if has("Could not resolve hostname") || has("Network is unreachable") || has("Connection timed out") || has("Connection refused") {
        "Can't reach the git host: is the pod online?"
    } else if has("exceeded its LFS budget") || has("over its data quota") || has("exceeded its LFS") {
        "GitHub refused the images: the account's Git LFS budget or quota is used up (see Billing on GitHub). Days are still saved; images wait"
    } else if has("[remote rejected]") || has("protected branch") {
        "The repo refused the push (a protected branch?)"
    } else {
        let line = stderr.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("hint:")).unwrap_or("git failed");
        return format!("git: {line}");
    };
    reason.to_owned()
}

/// Makes the journal's deploy key in its storage folder `dir`, if it has
/// none; its public half.
pub fn deploy_key(dir: &Path) -> io::Result<String> {
    let key = dir.join(KEY);
    if !key.exists() {
        fs::create_dir_all(dir)?;
        let path = key.to_string_lossy();
        let output = run(Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", "todayd-pod", "-f", &path]), None)?;
        if !output.status.success() {
            return Err(io::Error::other(format!("ssh-keygen: {}", String::from_utf8_lossy(&output.stderr).trim())));
        }
    }
    Ok(fs::read_to_string(dir.join(format!("{KEY}.pub")))?.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        storage::{State, Summary, engine},
        store::{Expect, Put, Store},
    };
    use tempfile::TempDir;

    const ID: &str = "j_0123456789abcdef";
    const DAY: &str = "2026-10-28.md";
    const IMAGE: &str = "attachments/2026-10-28/a.png";

    /// `git` outside the pod's repo: in a working clone, as another writer.
    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "me")
            .env("GIT_AUTHOR_EMAIL", "me@example.com")
            .env("GIT_COMMITTER_NAME", "me")
            .env("GIT_COMMITTER_EMAIL", "me@example.com")
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    struct Fixture {
        /// The remote, a bare repo on disk.
        remote: TempDir,
        /// Another clone of it, with a working tree.
        clone: TempDir,
        _pod: TempDir,
        _data: TempDir,
        storage_dir: TempDir,
        store: Store,
        storage: Git,
        state: State,
        /// Attachments read by the last export.
        reads: std::sync::atomic::AtomicUsize,
        /// The last export's progress, as it heard it.
        steps: std::sync::Mutex<Vec<(String, usize, usize)>>,
    }

    fn fixture() -> Fixture {
        let dir = || TempDir::new().unwrap();
        let (remote, clone, pod, data, storage_dir) = (dir(), dir(), dir(), dir(), dir());
        git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
        let url = format!("file://{}", remote.path().display());
        let store = Store::new(pod.path(), data.path());
        let storage = Git::new(storage_dir.path(), &url, "main");
        Fixture { remote, clone, _pod: pod, _data: data, storage_dir, store, storage, state: State::default(), reads: std::sync::atomic::AtomicUsize::new(0), steps: std::sync::Mutex::default() }
    }

    impl Fixture {
        fn sync(&mut self) -> Summary {
            let summary = engine::sync(&self.store, ID, &self.storage, &mut self.state, &self.storage_dir.path().join("bases"), true);
            assert_eq!(summary.error, None);
            summary
        }

        fn on_pod(&self, path: &str, bytes: &[u8], device: &str) {
            let expect = self.store.read(path).unwrap().map_or(Expect::New, |(_, rev)| Expect::Rev(rev));
            assert!(matches!(self.store.put(path, bytes, expect, None, device).unwrap(), Put::Stored(_)));
        }

        fn pod(&self, path: &str) -> Option<String> {
            self.store.read(path).unwrap().map(|(bytes, _)| String::from_utf8(bytes).unwrap())
        }

        fn remote_git(&self, args: &[&str]) -> String {
            git(self.remote.path(), args)
        }

        fn commits(&self) -> usize {
            self.remote_git(&["rev-list", "--count", "main"]).trim().parse().unwrap()
        }

        /// The other clone, brought up to date.
        fn pull(&self) -> &Path {
            let clone = self.clone.path();
            if !clone.join(".git").exists() {
                git(clone, &["clone", "-q", &format!("file://{}", self.remote.path().display()), "."]);
            } else {
                git(clone, &["pull", "-q", "--ff-only"]);
            }
            clone
        }

        /// Commits `text` as `path` in the other clone and pushes it.
        fn push_from_clone(&self, path: &str, text: &str) {
            let clone = self.pull();
            fs::write(clone.join(path), text).unwrap();
            git(clone, &["add", path]);
            git(clone, &["commit", "-q", "-m", "edited elsewhere"]);
            git(clone, &["push", "-q", "origin", "main"]);
        }
    }

    fn day(entries: &[(&str, &str)]) -> String {
        entries.iter().map(|(time, text)| format!("<!-- entry {time} -->\n{text}\n")).collect()
    }

    #[test]
    fn the_journal_goes_into_one_commit_with_images_through_lfs() {
        let mut f = fixture();
        f.on_pod(DAY, b"hello\n", "desk");
        f.on_pod(IMAGE, b"\x89PNG not really", "laptop");
        let summary = f.sync();
        assert_eq!(summary.sent, [DAY, IMAGE]);
        assert_eq!(f.commits(), 1);
        assert_eq!(f.remote_git(&["show", &format!("main:{DAY}")]), "hello\n");
        let log = f.remote_git(&["log", "-1", "--format=%an <%ae>%n%B"]);
        assert!(log.starts_with("todayd pod <pod@todayd.invalid>\n2 files from desk, laptop"), "{log}");
        // The image is a pointer in the history, its bytes in LFS.
        let pointer = f.remote_git(&["show", &format!("main:{IMAGE}")]);
        let oid = sha256_hex(b"\x89PNG not really");
        assert!(pointer.contains(&format!("oid sha256:{oid}")), "{pointer}");
        assert!(f.remote.path().join("lfs/objects").join(&oid[..2]).join(&oid[2..4]).join(&oid).exists());
        assert_eq!(f.remote_git(&["show", "main:.gitattributes"]), ATTRIBUTES);
        // Nothing changed: no commit.
        assert!(!f.sync().did_something());
        assert_eq!(f.commits(), 1);
    }

    #[test]
    fn a_change_pushed_elsewhere_comes_in_images_too() {
        let mut f = fixture();
        f.on_pod(DAY, b"hello\n", "desk");
        f.sync();
        f.push_from_clone(DAY, "edited on github\n");
        assert_eq!(f.sync().received, [DAY]);
        assert_eq!(f.pod(DAY).as_deref(), Some("edited on github\n"));

        // An image added in a clone with git-lfs, read by a fresh pod repo.
        let clone = f.pull();
        git(clone, &["lfs", "install", "--local"]);
        fs::create_dir_all(clone.join("attachments/2026-10-28")).unwrap();
        fs::write(clone.join(IMAGE), b"image bytes").unwrap();
        git(clone, &["add", IMAGE]);
        git(clone, &["commit", "-q", "-m", "image"]);
        git(clone, &["push", "-q", "origin", "main"]);
        fs::remove_dir_all(f.storage_dir.path().join("repo.git")).unwrap();
        let fresh = Git::new(f.storage_dir.path(), &format!("file://{}", f.remote.path().display()), "main");
        let summary = engine::sync(&f.store, ID, &fresh, &mut f.state, &f.storage_dir.path().join("bases"), true);
        assert_eq!(summary.received, [IMAGE]);
        assert_eq!(f.store.read(IMAGE).unwrap().unwrap().0, b"image bytes");
    }

    #[test]
    fn a_push_refused_because_the_repo_moved_on_is_merged_and_pushed_again() {
        let mut f = fixture();
        f.on_pod(DAY, day(&[("09:00", "start")]).as_bytes(), "desk");
        f.sync();
        f.on_pod(DAY, day(&[("09:00", "start"), ("10:00", "pod")]).as_bytes(), "desk");
        // Another clone pushes between the pod's snapshot and its push.
        let racing = Racing { git: &f.storage, before: Mutex::new(Some(Box::new(|| {
            f.push_from_clone(DAY, &day(&[("09:00", "start"), ("09:30", "github")]));
        }))) };
        let summary = engine::sync(&f.store, ID, &racing, &mut f.state.clone(), &f.storage_dir.path().join("bases"), true);
        assert_eq!(summary.error, None);
        assert!(summary.held.is_empty(), "{:?}", summary.held);
        assert_eq!(summary.merged, [DAY]);
        assert_eq!(f.commits(), 3, "the pod's first, the clone's, the merge");
        let text = f.remote_git(&["show", &format!("main:{DAY}")]);
        assert!(text.contains("pod") && text.contains("github"), "{text}");
        assert_eq!(f.pod(DAY).unwrap(), text);
    }

    /// The pod's repo, with something done just before its first write.
    struct Racing<'a> {
        git: &'a Git,
        before: Mutex<Option<Box<dyn FnOnce() + Send + 'a>>>,
    }

    impl Storage for Racing<'_> {
        fn snapshot(&self) -> io::Result<Snapshot> {
            self.git.snapshot()
        }
        fn read(&self, path: &str, version: &Version) -> io::Result<Vec<u8>> {
            self.git.read(path, version)
        }
        fn write(&self, batch: Batch) -> io::Result<Written> {
            if let Some(before) = self.before.lock().unwrap().take() {
                before();
            }
            self.git.write(batch)
        }
    }

    #[test]
    fn a_force_push_elsewhere_loses_nothing() {
        let mut f = fixture();
        f.on_pod(DAY, b"one\n", "desk");
        f.on_pod("2026-10-27.md", b"other\n", "desk");
        f.sync();
        // History rewritten elsewhere: one day changed, the other kept.
        let clone = f.pull();
        fs::write(clone.join(DAY), "rewritten\n").unwrap();
        git(clone, &["commit", "-q", "-a", "--amend", "-m", "rewritten"]);
        git(clone, &["push", "-q", "--force", "origin", "main"]);
        f.on_pod("2026-10-26.md", b"new on the pod\n", "desk");
        let summary = f.sync();
        assert_eq!(summary.received, [DAY]);
        assert_eq!(summary.sent, ["2026-10-26.md"]);
        assert_eq!(f.remote_git(&["show", "main:2026-10-27.md"]), "other\n");
        assert_eq!(f.remote_git(&["show", "main:2026-10-26.md"]), "new on the pod\n");
    }

    #[test]
    fn images_lfs_refuses_wait_and_the_days_go_in() {
        let mut f = fixture();
        // The remote can't take LFS objects: a file where their folder goes.
        fs::write(f.remote.path().join("lfs"), "not a folder").unwrap();
        f.on_pod(DAY, b"hello\n", "desk");
        f.on_pod(IMAGE, b"png", "desk");
        let summary = f.sync();
        assert_eq!(summary.sent, [DAY]);
        assert_eq!(summary.held.len(), 1);
        assert_eq!(summary.held[0].path, IMAGE);
        assert_eq!(f.remote_git(&["log", "-1", "--format=%s"]).trim(), "2026-10-28.md (desk)");
        // Once LFS takes it, the image follows.
        fs::remove_file(f.remote.path().join("lfs")).unwrap();
        assert_eq!(f.sync().sent, [IMAGE]);
        assert!(f.remote_git(&["show", &format!("main:{IMAGE}")]).contains("oid sha256:"));
    }

    #[test]
    fn other_files_and_the_repos_own_gitattributes_are_left_alone() {
        let mut f = fixture();
        let clone = f.pull();
        fs::write(clone.join("README.md"), "my journal\n").unwrap();
        fs::write(clone.join(".gitattributes"), "*.md text\n").unwrap();
        git(clone, &["add", "."]);
        git(clone, &["commit", "-q", "-m", "readme"]);
        git(clone, &["push", "-q", "origin", "main"]);
        f.on_pod(DAY, b"hello\n", "desk");
        f.on_pod(IMAGE, b"png", "desk");
        f.sync();
        assert_eq!(f.remote_git(&["show", "main:README.md"]), "my journal\n");
        assert_eq!(f.remote_git(&["show", "main:.gitattributes"]), "*.md text\n");
        // Without LFS in its attributes, the image is a plain blob.
        assert_eq!(f.remote_git(&["show", &format!("main:{IMAGE}")]), "png");
    }

    impl Fixture {
        /// Exports the pod's journal as it is now, from a clone made anew
        /// if `fresh`: a new session has none.
        fn export(&self, fresh: bool) -> Exported {
            if fresh {
                let _ = fs::remove_dir_all(self.storage_dir.path().join("repo.git"));
            }
            let listing = self.store.list().unwrap();
            let files = listing.files.iter().filter(|f| !f.deleted).map(|f| (f.path.clone(), Have { sha256: f.sha256.clone(), size: f.size })).collect();
            let git = Git::new(self.storage_dir.path(), &format!("file://{}", self.remote.path().display()), "main");
            self.reads.store(0, std::sync::atomic::Ordering::Relaxed);
            self.steps.lock().unwrap().clear();
            git.export(
                &files,
                &|path| {
                    self.reads.fetch_add(usize::from(path.starts_with("attachments/")), std::sync::atomic::Ordering::Relaxed);
                    Ok(self.store.read(path)?.expect("listed").0)
                },
                &|step, done, total| self.steps.lock().unwrap().push((step.to_owned(), done, total)),
            )
            .unwrap()
        }

        fn delete_on_pod(&self, path: &str) {
            let rev = self.store.read(path).unwrap().unwrap().1;
            self.store.delete(path, rev, "desk").unwrap();
        }
    }

    #[test]
    fn an_export_folds_a_days_images_and_leaves_the_journal_as_it_is() {
        let f = fixture();
        let day = format!("![a]({IMAGE}) <!-- shown -->\n");
        f.on_pod(DAY, day.as_bytes(), "desk");
        assert_eq!(f.export(true).written, [DAY]);
        assert_eq!(f.remote_git(&["show", &format!("main:{DAY}")]), format!("<details>\n<summary>a</summary>\n\n![a]({IMAGE})\n\n</details>\n"));
        assert_eq!(f.pod(DAY).unwrap(), day);
        // The folded day is what the next export compares: nothing to write.
        assert!(f.export(true).written.is_empty());
        assert_eq!(f.commits(), 1);
    }

    #[test]
    fn an_export_brings_the_repo_to_the_journal_in_one_commit() {
        let f = fixture();
        f.on_pod(DAY, b"hello\n", "desk");
        f.on_pod("2026-10-27.md", b"yesterday\n", "desk");
        f.on_pod(IMAGE, b"\x89PNG not really", "laptop");
        let exported = f.export(true);
        assert_eq!(exported.written, ["2026-10-27.md", DAY, IMAGE]);
        assert_eq!(f.commits(), 1);
        // How far it was, as it went: the files checked, the one image sent, then the commit.
        let steps = f.steps.lock().unwrap().clone();
        let step = |s: &str, d: usize, t: usize| (s.to_owned(), d, t);
        assert_eq!(steps, [step("checking", 0, 3), step("checking", 0, 3), step("images", 0, 1), step("saving", 0, 0)]);
        assert_eq!(f.remote_git(&["show", &format!("main:{DAY}")]), "hello\n");
        let log = f.remote_git(&["log", "-1", "--format=%B"]);
        assert!(log.starts_with("Export: 3 files\n"), "{log}");
        let oid = sha256_hex(b"\x89PNG not really");
        assert!(f.remote_git(&["show", &format!("main:{IMAGE}")]).contains(&format!("oid sha256:{oid}")));
        assert!(f.remote.path().join("lfs/objects").join(&oid[..2]).join(&oid[2..4]).join(&oid).exists());
        assert_eq!(f.remote_git(&["show", "main:.gitattributes"]), ATTRIBUTES);

        // Again, in a new session: nothing to do, no commit, and no
        // attachment read to find that out.
        let exported = f.export(true);
        assert_eq!(exported, Exported::default());
        assert_eq!((f.commits(), f.reads.load(std::sync::atomic::Ordering::Relaxed)), (1, 0));

        // A day changed, one deleted, an image added: one commit, and the
        // image already there isn't read or sent.
        f.on_pod(DAY, b"hello\nand more\n", "desk");
        f.delete_on_pod("2026-10-27.md");
        f.on_pod("attachments/2026-10-28/b.png", b"another", "desk");
        let exported = f.export(true);
        assert_eq!(exported.written, [DAY, "attachments/2026-10-28/b.png"]);
        assert_eq!(exported.removed, ["2026-10-27.md"]);
        assert_eq!((f.commits(), f.reads.load(std::sync::atomic::Ordering::Relaxed)), (2, 1));
        assert_eq!(f.remote_git(&["show", &format!("main:{DAY}")]), "hello\nand more\n");
        assert!(!f.remote_git(&["ls-tree", "-r", "--name-only", "main"]).contains("2026-10-27.md"));
        // The clone holds no attachment's bytes after.
        let held = f.storage_dir.path().join("repo.git/lfs/objects");
        fn count(dir: &Path) -> usize {
            fs::read_dir(dir).map_or(0, |d| d.flatten().map(|e| if e.path().is_dir() { count(&e.path()) } else { 1 }).sum())
        }
        assert_eq!(count(&held), 0);
    }

    #[test]
    fn an_export_writes_over_the_repos_edits_and_leaves_its_other_files() {
        let f = fixture();
        f.on_pod(DAY, b"hello\n", "desk");
        f.export(true);
        // Edited in the repo, a day made there, and a file that is no
        // journal's.
        f.push_from_clone(DAY, "edited on github\n");
        f.push_from_clone("2026-10-29.md", "made on github\n");
        f.push_from_clone("README.md", "my journal\n");
        let exported = f.export(false);
        assert_eq!((exported.written.as_slice(), exported.removed.as_slice()), (&[DAY.to_owned()][..], &["2026-10-29.md".to_owned()][..]));
        assert_eq!(f.remote_git(&["show", &format!("main:{DAY}")]), "hello\n");
        assert_eq!(f.remote_git(&["show", "main:README.md"]), "my journal\n");
        // Nothing came into the journal, and the repo's edit is in its history.
        assert_eq!(f.pod(DAY).as_deref(), Some("hello\n"));
        assert_eq!(f.pod("2026-10-29.md"), None);
        assert!(f.remote_git(&["log", "--format=%s"]).contains("edited elsewhere"));
        // A journal with no files exports nothing, and removes nothing.
        f.delete_on_pod(DAY);
        let git = Git::new(f.storage_dir.path(), &format!("file://{}", f.remote.path().display()), "main");
        let error = git.export(&BTreeMap::new(), &|_| unreachable!(), &|_, _, _| {}).unwrap_err();
        assert!(error.to_string().contains("no files"), "{error}");
        assert_eq!(f.remote_git(&["show", &format!("main:{DAY}")]), "hello\n");
    }

    #[test]
    fn gits_id_of_a_file_is_worked_out_without_git() {
        let dir = TempDir::new().unwrap();
        git(dir.path(), &["init", "-q"]);
        fs::write(dir.path().join("a"), "hello\n").unwrap();
        assert_eq!(blob_id(b"hello\n"), git(dir.path(), &["hash-object", "a"]).trim());
    }

    #[test]
    fn an_unreachable_repo_is_an_error_in_plain_words() {
        let dir = TempDir::new().unwrap();
        let storage = Git::new(dir.path(), "file:///nowhere/at/all.git", "main");
        let e = storage.snapshot().unwrap_err().to_string();
        assert_eq!(e, "No such repo, or the pod's key isn't added to it");
    }

    #[test]
    fn a_check_reads_and_dry_runs_a_push() {
        let f = fixture();
        f.storage.check().unwrap();
    }

    #[test]
    fn githubs_ssh_addresses_have_an_https_one() {
        for url in ["git@github.com:me/journal.git", "git@github.com:me/journal", "ssh://git@github.com/me/journal.git"] {
            assert_eq!(github_https(url).as_deref(), Some("https://github.com/me/journal.git"), "{url}");
        }
        assert_eq!(github_https("git@gitlab.com:me/journal.git"), None);
        assert_eq!(github_https("git@github.com:me"), None);
    }

    #[test]
    fn a_repo_is_given_as_people_write_it() {
        for input in ["me/journal", "github.com/me/journal", "https://github.com/me/journal", "https://github.com/me/journal.git/", " git@github.com:me/journal.git "] {
            assert_eq!(repo_url(input).as_deref(), Ok("git@github.com:me/journal.git"), "{input}");
        }
        assert_eq!(repo_url("https://gitlab.com/group/sub/journal").as_deref(), Ok("git@gitlab.com:group/sub/journal.git"));
        assert_eq!(repo_url("ssh://git@host:2222/j.git").as_deref(), Ok("ssh://git@host:2222/j.git"));
        for bad in ["", "journal", "https://github.com/me", "me/jour nal", "me/journal;rm -rf"] {
            assert!(repo_url(bad).is_err(), "{bad}");
        }
        assert_eq!(key_page("git@github.com:me/journal.git").as_deref(), Some("https://github.com/me/journal/settings/keys/new"));
    }

    #[test]
    fn gits_errors_in_plain_words() {
        let cases = [
            ("ERROR: The key you are authenticating with has been marked as read only.\nfatal: Could not read from remote repository.", "read-only"),
            ("git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.", "refused the pod's key"),
            ("ERROR: Repository not found.\nfatal: Could not read from remote repository.", "No such repo"),
            ("ssh: Could not resolve hostname github.com: Name or service not known", "Can't reach"),
            ("Host key verification failed.", "host key"),
            ("batch response: This repository exceeded its LFS budget. The account responsible for the budget should increase it to restore access.", "LFS budget"),
        ];
        for (stderr, says) in cases {
            assert!(plain(stderr).contains(says), "{stderr} -> {}", plain(stderr));
        }
        assert_eq!(plain("hint: x\nfatal: something odd\n"), "git: fatal: something odd");
        assert!(export_reason(REFUSED.to_owned()).contains("Disconnect and export again"));
        assert_eq!(export_reason("git: fatal: something odd".to_owned()), "git: fatal: something odd");
    }

    /// The pod's lasting copy writes the key back as an ordinary file
    /// (found 2026-11-26: an export in a later session was refused).
    #[test]
    fn a_key_others_can_read_is_closed_before_git_runs() {
        let dir = TempDir::new().unwrap();
        deploy_key(dir.path()).unwrap();
        let key = dir.path().join(KEY);
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
        Git::new(dir.path(), "git@github.com:me/journal.git", "main").prepare().unwrap();
        assert_eq!(fs::metadata(&key).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_deploy_key_is_made_once() {
        let dir = TempDir::new().unwrap();
        let public = deploy_key(dir.path()).unwrap();
        assert!(public.starts_with("ssh-ed25519 "), "{public}");
        assert_eq!(deploy_key(dir.path()).unwrap(), public);
    }
}

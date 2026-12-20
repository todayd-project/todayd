//! What one sync does to each file, worked out from three views of it: this
//! device's copy, the version last synced (the merge base) and the pod's
//! copy. Pure, so every case is a unit test; `sync::run` carries it out.
//!
//! A text file changed on both sides is sent with its base, for the pod to
//! merge three-way (SYNC-5, merge.rs); a day file both sides have and
//! never synced is merged from an empty base. Any other file changed on
//! both sides, or one the pod can't merge, takes the pod's copy, after
//! this device's copy is backed up (decided 2026-10-24, epic SYNC-3).
//!
//! Deletions (SYNC-4): a file deleted on one side and unchanged on the
//! other is deleted there too; the pod's history keeps it. A file deleted
//! on one side and changed on the other is kept, changes and all, so
//! nothing written is lost. A journal with no files at all deletes nothing
//! on the pod: an emptied or unmounted folder is more likely a mistake.
//!
//! The pod plans the same way towards its storage (pod/src/storage,
//! STOR-1), playing this device's part: there "here" is the pod's journal
//! and "the pod" is the storage, whose versions are opaque strings rather
//! than revs. So the plan is generic over the remote's version `V`, a `u64`
//! rev for devices.

use std::collections::{BTreeMap, BTreeSet};

use crate::merge;

/// A file as the pod lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote<V = u64> {
    pub rev: V,
    /// Of the content; of the last content, for a deleted file.
    pub sha256: String,
    /// Deleted at `rev`.
    pub deleted: bool,
}

/// A file as last synced: the pod's version then, and its content's hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base<V = u64> {
    pub rev: V,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action<V = u64> {
    /// Both sides have the same content: remember it as synced.
    Record { path: String, rev: V, sha256: String },
    /// Send this device's copy. `base`: the pod's version it was changed
    /// from, `None` for a file new to the pod (or deleted there).
    Upload { path: String, base: Option<V>, sha256: String },
    /// Take the pod's copy. `local`: the hash of this device's copy the plan
    /// was made from (`None`: no file), so a file changed meanwhile is left
    /// for the next sync. `backup`: this device's copy has changes the pod
    /// doesn't have, so it is saved first.
    Download { path: String, rev: V, sha256: String, local: Option<String>, backup: bool },
    /// Changed on both sides: send this device's copy (hash `sha256`) with
    /// its base, the pod's version `base` with hash `base_sha256` (`None`
    /// and the empty text's hash for a day never synced), for the pod to
    /// merge. If it can't, take its copy, version `rev` with hash
    /// `pod_sha256`, as a `Download` with `backup`.
    Merge { path: String, base: Option<V>, base_sha256: String, sha256: String, rev: V, pod_sha256: String },
    /// Deleted on the pod: delete this device's copy, if it is still the
    /// one with hash `local`.
    DeleteHere { path: String, local: String },
    /// Deleted here: delete the pod's copy, if it is still version `base`.
    DeleteOnPod { path: String, base: V },
    /// Not synced this time, with why.
    Hold { path: String, reason: &'static str },
    /// Gone from both sides: drop it from the sync state.
    Forget { path: String },
}

impl<V> Action<V> {
    pub fn path(&self) -> &str {
        match self {
            Action::Record { path, .. }
            | Action::Upload { path, .. }
            | Action::Download { path, .. }
            | Action::Merge { path, .. }
            | Action::DeleteHere { path, .. }
            | Action::DeleteOnPod { path, .. }
            | Action::Hold { path, .. }
            | Action::Forget { path } => path,
        }
    }
}

pub const EMPTY_JOURNAL: &str = "Deleted here, but the whole journal folder is empty, so nothing was deleted on the pod; check that it is the right folder";
pub const MOST_GONE: &str = "Deleted here with most of the journal at once, so nothing was deleted on the pod; check that it is the right folder";

/// Files the app makes in a journal by itself: a folder holding only these
/// is as good as empty (a deleted folder brought back by a glance at the
/// reminders, 2026-11-20, would otherwise have its sync delete the rest on
/// the pod).
const MADE_BY_ITSELF: [&str; 3] = [".todayd.json", ".todayd/templates/default.md", "reminders/Default Reminders.md"];

/// From how many deletions at once a sync holds them if they are most of
/// what was synced: a folder lost or swapped, not files deleted by hand.
const MOST_GONE_FROM: usize = 20;

/// One action per path that any side has, in path order. `local` maps
/// paths to content hashes.
/// Deletions on the pod are held when the folder holds nothing of mine
/// (`EMPTY_JOURNAL`), or when they are most of what was synced, from
/// `MOST_GONE_FROM` on (`MOST_GONE`).
pub fn plan<V: Clone + PartialEq>(local: &BTreeMap<String, String>, base: &BTreeMap<String, Base<V>>, remote: &BTreeMap<String, Remote<V>>) -> Vec<Action<V>> {
    let empty = local.keys().all(|path| MADE_BY_ITSELF.contains(&path.as_str()));
    let mut actions = actions(local, base, remote, empty);
    let deleting = actions.iter().filter(|a| matches!(a, Action::DeleteOnPod { .. })).count();
    if deleting >= MOST_GONE_FROM && deleting * 2 > base.len() {
        for action in &mut actions {
            if let Action::DeleteOnPod { path, .. } = action {
                *action = Action::Hold { path: std::mem::take(path), reason: MOST_GONE };
            }
        }
    }
    actions
}

fn actions<V: Clone + PartialEq>(local: &BTreeMap<String, String>, base: &BTreeMap<String, Base<V>>, remote: &BTreeMap<String, Remote<V>>, empty: bool) -> Vec<Action<V>> {
    let paths: BTreeSet<&String> = local.keys().chain(base.keys()).chain(remote.keys()).collect();
    paths
        .into_iter()
        .map(|path| {
            let path_owned = path.clone();
            // A deleted file is gone from the pod, but its rev says when.
            let (pod, tombstone) = match remote.get(path) {
                Some(r) if r.deleted => (None, Some(r)),
                r => (r, None),
            };
            match (local.get(path), base.get(path), pod) {
                (Some(here), base, Some(pod)) => both(path_owned, here, base, pod),
                (Some(here), Some(base), None) if tombstone.is_some() && *here == base.sha256 => {
                    Action::DeleteHere { path: path_owned, local: here.clone() }
                }
                // New here, changed here since the pod deleted it, or the pod
                // has never heard of it (its data was reset): send it.
                (Some(here), _, None) => Action::Upload { path: path_owned, base: None, sha256: here.clone() },
                (None, None, Some(pod)) => {
                    Action::Download { path: path_owned, rev: pod.rev.clone(), sha256: pod.sha256.clone(), local: None, backup: false }
                }
                (None, Some(base), Some(pod)) if base.rev == pod.rev => {
                    if empty {
                        Action::Hold { path: path_owned, reason: EMPTY_JOURNAL }
                    } else {
                        Action::DeleteOnPod { path: path_owned, base: base.rev.clone() }
                    }
                }
                // Deleted here but changed on the pod: the change comes back.
                (None, Some(_), Some(pod)) => {
                    Action::Download { path: path_owned, rev: pod.rev.clone(), sha256: pod.sha256.clone(), local: None, backup: false }
                }
                (None, _, None) => Action::Forget { path: path_owned },
            }
        })
        .collect()
}

/// A file both sides have.
fn both<V: Clone + PartialEq>(path: String, here: &str, base: Option<&Base<V>>, pod: &Remote<V>) -> Action<V> {
    if here == pod.sha256 {
        return Action::Record { path, rev: pod.rev.clone(), sha256: pod.sha256.clone() };
    }
    let changed_here = base.is_none_or(|b| b.sha256 != here);
    let changed_on_pod = base.is_none_or(|b| b.rev != pod.rev);
    match (changed_here, changed_on_pod) {
        (true, false) => Action::Upload { path, base: Some(pod.rev.clone()), sha256: here.to_owned() },
        // Unchanged here, so the pod's history has this device's copy.
        (false, _) => Action::Download { path, rev: pod.rev.clone(), sha256: pod.sha256.clone(), local: Some(here.to_owned()), backup: false },
        (true, true) => {
            let base = match base {
                Some(b) if merge::can_merge(&path) => Some((Some(b.rev.clone()), b.sha256.clone())),
                None if merge::merges_without_base(&path) => Some((None, super::sha256_hex(b""))),
                _ => None,
            };
            match base {
                Some((base, base_sha256)) => {
                    Action::Merge { path, base, base_sha256, sha256: here.to_owned(), rev: pod.rev.clone(), pod_sha256: pod.sha256.clone() }
                }
                None => Action::Download { path, rev: pod.rev.clone(), sha256: pod.sha256.clone(), local: Some(here.to_owned()), backup: true },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "2026-10-24.md";

    fn one(local: Option<&str>, base: Option<(u64, &str)>, remote: Option<(u64, &str)>) -> Action {
        let local: BTreeMap<_, _> = local.map(|h| (DAY.to_owned(), h.to_owned())).into_iter().collect();
        let base: BTreeMap<_, _> =
            base.map(|(rev, h)| (DAY.to_owned(), Base { rev, sha256: h.to_owned() })).into_iter().collect();
        let remote: BTreeMap<_, _> = remote
            .map(|(rev, h)| (DAY.to_owned(), Remote { rev, sha256: h.trim_start_matches('-').to_owned(), deleted: h.starts_with('-') }))
            .into_iter()
            .collect();
        let mut actions = plan(&local, &base, &remote);
        assert_eq!(actions.len(), 1);
        actions.remove(0)
    }

    fn download(rev: u64, sha: &str, local: Option<&str>, backup: bool) -> Action {
        Action::Download { path: DAY.into(), rev, sha256: sha.into(), local: local.map(Into::into), backup }
    }

    #[test]
    fn the_same_content_is_recorded() {
        assert_eq!(one(Some("a"), None, Some((3, "a"))), Action::Record { path: DAY.into(), rev: 3, sha256: "a".into() });
        assert_eq!(one(Some("a"), Some((1, "x")), Some((3, "a"))), Action::Record { path: DAY.into(), rev: 3, sha256: "a".into() });
    }

    #[test]
    fn a_file_one_side_has_is_copied() {
        assert_eq!(one(Some("a"), None, None), Action::Upload { path: DAY.into(), base: None, sha256: "a".into() });
        assert_eq!(one(None, None, Some((4, "b"))), download(4, "b", None, false));
    }

    #[test]
    fn a_change_on_one_side_goes_to_the_other() {
        // Changed here since rev 2, which the pod still has.
        assert_eq!(one(Some("new"), Some((2, "old")), Some((2, "old"))), Action::Upload { path: DAY.into(), base: Some(2), sha256: "new".into() });
        // Changed on the pod only.
        assert_eq!(one(Some("old"), Some((2, "old")), Some((5, "new"))), download(5, "new", Some("old"), false));
    }

    #[test]
    fn a_change_on_both_sides_is_merged_on_the_pod() {
        let merge = |base: Option<u64>, base_sha256: &str| Action::Merge {
            path: DAY.into(),
            base,
            base_sha256: base_sha256.into(),
            sha256: "mine".into(),
            rev: 5,
            pod_sha256: "theirs".into(),
        };
        assert_eq!(one(Some("mine"), Some((2, "old")), Some((5, "theirs"))), merge(Some(2), "old"));
        // Never synced, both have it, different: a day both created, merged
        // from an empty day.
        assert_eq!(one(Some("mine"), None, Some((5, "theirs"))), merge(None, &crate::sync::sha256_hex(b"")));
    }

    #[test]
    fn a_file_that_cant_merge_takes_the_pods_copy_and_backs_this_one_up() {
        let path = ".todayd.json".to_owned();
        let local = BTreeMap::from([(path.clone(), "mine".to_owned())]);
        let remote = BTreeMap::from([(path.clone(), Remote { rev: 5, sha256: "theirs".into(), deleted: false })]);
        let download = Action::Download { path: path.clone(), rev: 5, sha256: "theirs".into(), local: Some("mine".into()), backup: true };
        assert_eq!(plan(&local, &BTreeMap::new(), &remote), std::slice::from_ref(&download));
        let base = BTreeMap::from([(path, Base { rev: 2, sha256: "old".into() })]);
        assert_eq!(plan(&local, &base, &remote), [download]);
        // A template never synced has no base to merge from either.
        let path = ".todayd/templates/demo.md".to_owned();
        let local = BTreeMap::from([(path.clone(), "mine".to_owned())]);
        let remote = BTreeMap::from([(path.clone(), Remote { rev: 5, sha256: "theirs".into(), deleted: false })]);
        assert!(matches!(&plan(&local, &BTreeMap::new(), &remote)[0], Action::Download { backup: true, .. }));
    }

    // In `one`, a remote hash starting with `-` is a deleted file.

    #[test]
    fn a_deletion_on_one_side_goes_to_the_other() {
        // Deleted on the pod at rev 3, unchanged here since rev 2.
        assert_eq!(one(Some("a"), Some((2, "a")), Some((3, "-a"))), Action::DeleteHere { path: DAY.into(), local: "a".into() });
        // Deleted here, the pod still at the rev last synced. (`one` has no
        // other file, so the journal looks empty; see the guard below.)
        let base = BTreeMap::from([(DAY.to_owned(), Base { rev: 2, sha256: "a".into() })]);
        let remote = BTreeMap::from([(DAY.to_owned(), Remote { rev: 2, sha256: "a".into(), deleted: false })]);
        let local = BTreeMap::from([("2026-10-23.md".to_owned(), "b".to_owned())]);
        assert_eq!(plan(&local, &base, &remote)[1], Action::DeleteOnPod { path: DAY.into(), base: 2 });
    }

    #[test]
    fn a_change_wins_over_a_deletion() {
        // Changed here, deleted on the pod: sent again.
        assert_eq!(one(Some("new"), Some((2, "a")), Some((3, "-a"))), Action::Upload { path: DAY.into(), base: None, sha256: "new".into() });
        // Deleted here, changed on the pod: comes back.
        assert_eq!(one(None, Some((2, "a")), Some((5, "b"))), download(5, "b", None, false));
        // Made again here after the pod's deletion, never synced since.
        assert_eq!(one(Some("c"), None, Some((3, "-a"))), Action::Upload { path: DAY.into(), base: None, sha256: "c".into() });
    }

    #[test]
    fn deleted_everywhere_is_forgotten() {
        assert_eq!(one(None, Some((2, "a")), Some((3, "-a"))), Action::Forget { path: DAY.into() });
        assert_eq!(one(None, None, Some((3, "-a"))), Action::Forget { path: DAY.into() });
        assert_eq!(one(None, Some((2, "a")), None), Action::Forget { path: DAY.into() });
    }

    #[test]
    fn a_file_the_pod_never_heard_of_is_sent_again() {
        // The pod's data was reset: its listing lacks a file synced before.
        assert_eq!(one(Some("a"), Some((2, "a")), None), Action::Upload { path: DAY.into(), base: None, sha256: "a".into() });
    }

    #[test]
    fn an_empty_journal_deletes_nothing_on_the_pod() {
        assert_eq!(one(None, Some((2, "a")), Some((2, "a"))), Action::Hold { path: DAY.into(), reason: EMPTY_JOURNAL });
    }

    /// `n` days synced at rev 2, all on the pod; `kept` of them still here,
    /// with `extra` other files.
    fn journal(n: usize, kept: usize, extra: &[&str]) -> Vec<Action> {
        let days: Vec<String> = (1..=n).map(|d| format!("2026-10-{d:02}.md")).collect();
        let local: BTreeMap<_, _> = days.iter().take(kept).map(|d| d.to_owned()).chain(extra.iter().map(|p| p.to_string())).map(|p| (p, "a".to_owned())).collect();
        let base: BTreeMap<_, _> = days.iter().map(|d| (d.clone(), Base { rev: 2, sha256: "a".to_owned() })).collect();
        let remote: BTreeMap<_, _> = days.iter().map(|d| (d.clone(), Remote { rev: 2, sha256: "a".to_owned(), deleted: false })).collect();
        plan(&local, &base, &remote)
    }

    fn held(actions: &[Action], reason: &str) -> usize {
        actions.iter().filter(|a| matches!(a, Action::Hold { reason: r, .. } if *r == reason)).count()
    }

    #[test]
    fn a_folder_of_only_what_the_app_makes_by_itself_deletes_nothing_on_the_pod() {
        // A deleted folder brought back by a glance at the reminders.
        let actions = journal(5, 0, &["reminders/Default Reminders.md", ".todayd.json"]);
        assert_eq!(held(&actions, EMPTY_JOURNAL), 5);
        assert!(!actions.iter().any(|a| matches!(a, Action::DeleteOnPod { .. })));
        // A file of mine there: a few days deleted by hand do go.
        let actions = journal(5, 0, &["reminders/Work.md"]);
        assert_eq!(actions.iter().filter(|a| matches!(a, Action::DeleteOnPod { .. })).count(), 5);
    }

    #[test]
    fn most_of_a_journal_deleted_at_once_is_held() {
        // 30 of 40 gone: held, all of them.
        let actions = journal(40, 10, &[]);
        assert_eq!(held(&actions, MOST_GONE), 30);
        // 19 of 40, or 25 of 60: deleted on the pod.
        for (n, kept) in [(40, 21), (60, 35)] {
            let actions = journal(n, kept, &[]);
            assert_eq!(actions.iter().filter(|a| matches!(a, Action::DeleteOnPod { .. })).count(), n - kept);
        }
    }
}

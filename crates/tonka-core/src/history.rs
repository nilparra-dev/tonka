//! What the git history of the items directory says: which items were closed,
//! and by which commit, and which IDs ever existed.

use std::collections::{BTreeMap, HashSet};

use crate::Result;
use crate::git::{ClosedCommit, FileChange, Git};
use crate::id::Id;
use crate::items::{FILE_NAME, Item, Items, item_id_from_path, parse_item_file};
use crate::show::Status;

/// How many commits `show` and `lint` read for trailers by default.
/// `--all-history` lifts the limit. The items directory history is always read
/// in full: it is short, and closed items can be old.
pub const DEFAULT_HISTORY: usize = 5000;

/// The workspace takes precedence over recorded closures. Use the existing
/// sorted item list even for a single lookup, without building a second index.
#[derive(Default)]
pub(crate) struct States<'a> {
    items: Option<&'a Items>,
    closed: BTreeMap<Id, ClosedItem>,
}

impl<'a> States<'a> {
    fn local(&self, id: &Id) -> Option<(Status, &Item)> {
        let items = self.items?;
        if let Some(item) = items.get(id) {
            return Some((Status::Open, item));
        }
        items.pending.get(id).map(|item| (Status::Pending, item))
    }

    pub(crate) fn from_history(items: Option<&'a Items>, history: &ItemsHistory) -> Self {
        let mut states = Self {
            items,
            ..Self::default()
        };
        states.closed = history.closures_for(|id| states.local(id).is_none());
        states
    }

    pub(crate) fn query<'i>(
        git: &dyn Git,
        items: Option<&'a Items>,
        ids: impl IntoIterator<Item = &'i Id>,
    ) -> Result<Self> {
        let mut states = Self {
            items,
            ..Self::default()
        };
        let missing: HashSet<_> = ids
            .into_iter()
            .filter(|id| states.local(id).is_none())
            .collect();
        let Some(&first) = missing.iter().next() else {
            return Ok(states);
        };
        let history = if missing.len() == 1 {
            ItemsHistory::read_item(git, first)?
        } else {
            ItemsHistory::read(git, None)?
        };
        states.closed = history.closures_for(|id| missing.contains(id));
        Ok(states)
    }

    pub(crate) fn resolve(&self, id: &Id) -> (Status, Option<Item>) {
        if let Some((status, item)) = self.local(id) {
            return (status, Some(item.clone()));
        }
        match self.closed.get(id) {
            Some(closed) => (Status::Done, Some(closed.item.clone())),
            None => (Status::Unknown, None),
        }
    }

    pub(crate) fn into_closed(self) -> impl Iterator<Item = ClosedItem> {
        self.closed.into_values()
    }
}

/// An item that is closed: deleted from the items directory, or recorded by a
/// paired `Work-Closed` trailer when its file never appeared on `HEAD`. Its
/// text is as it was just before the closure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedItem {
    pub item: Item,
    /// The commit that recorded the closure: the deletion, or the squashed
    /// commit that carries the trailer.
    pub hash: String,
    pub subject: String,
}

/// The history of the items directory, newest change first. A commit that
/// changes two item files produces two changes, one per file. Items whose
/// whole lifetime was squashed into one commit come from `Work-Closed`
/// trailers instead; they are only used when no file history records them.
#[derive(Clone, Debug, Default)]
pub struct ItemsHistory {
    changes: Vec<FileChange>,
    /// Items from valid `Work-Closed` trailers, newest commit first.
    closures: Vec<ClosedItem>,
}

impl ItemsHistory {
    /// Reads the history of `TONKA/` at the git root of `git`.
    /// `max_count = None` reads all of it.
    pub fn read(git: &dyn Git, max_count: Option<usize>) -> Result<ItemsHistory> {
        Ok(ItemsHistory {
            changes: git.file_history(FILE_NAME, max_count)?,
            closures: closed_from_trailers(git.closed_trailers(None)?),
        })
    }

    /// Reads only the history of `TONKA/<id>`, for looking up one closed item
    /// without walking every other item's history or every closure trailer.
    pub fn read_item(git: &dyn Git, id: &Id) -> Result<ItemsHistory> {
        let changes = git.file_history(&item_path(id), None)?;
        // A file that ever appeared in the history is authoritative: it either
        // records the closure or shows the item is still open. Only a path
        // that no commit on HEAD ever touched can need the trailer fallback,
        // which is the shape a squashed create-and-close lifetime leaves.
        let closures = if changes.is_empty() {
            closed_from_trailers(git.closed_trailers(Some(id.as_str()))?)
        } else {
            Vec::new()
        };
        Ok(ItemsHistory { changes, closures })
    }

    pub fn from_changes(changes: Vec<FileChange>) -> ItemsHistory {
        ItemsHistory {
            changes,
            closures: Vec::new(),
        }
    }

    /// Items whose latest change was a deletion and that are not in `open`,
    /// sorted by ID. File history takes precedence over squash trailers.
    pub fn closed_items(&self, open: &HashSet<Id>) -> Vec<ClosedItem> {
        self.closures_for(|id| !open.contains(id))
            .into_values()
            .collect()
    }

    fn closures_for(&self, include: impl Fn(&Id) -> bool) -> BTreeMap<Id, ClosedItem> {
        let mut closed = BTreeMap::new();
        let mut seen = HashSet::new();
        // Even a reopen or edit rules out older deletions and squash trailers.
        for change in &self.changes {
            if seen.insert(change.path.as_str())
                && let Some(id) = item_id_from_path(&change.path)
                && include(&id)
                && let Some(closure) = deletion(change, &id)
            {
                closed.insert(id, closure);
            }
        }
        for closure in &self.closures {
            let id = &closure.item.id;
            if include(id) && !seen.contains(item_path(id).as_str()) {
                closed.insert(id.clone(), closure.clone());
            }
        }
        closed
    }

    /// The closed item with this ID, if `id` is not open. Only changes to
    /// `TONKA/<id>` matter, so `read_item` is enough unless this history was
    /// read in full for other reasons. File history wins over a trailer.
    pub fn closed_item(&self, id: &Id) -> Option<ClosedItem> {
        self.closures_for(|candidate| candidate == id).remove(id)
    }

    /// The caller has checked that the path is absent at HEAD. Read complete
    /// blobs: an edit patch can contain one valid line from a broken file.
    pub(crate) fn reopen_candidate(&self, git: &dyn Git, id: &Id) -> Result<Option<Item>> {
        let path = item_path(id);
        if self.changes.is_empty() {
            return Ok(self.closed_item(id).map(|closed| closed.item));
        }
        // Skip the deletion itself. If the previous version was broken,
        // continue back to the last complete item with this ID.
        for change in self
            .changes
            .iter()
            .filter(|change| change.path == path)
            .skip(1)
        {
            if let Some(bytes) = git.show_file_bytes(&change.hash, &path)?
                && let Ok(text) = std::str::from_utf8(&bytes)
                && let Ok(item) = parse_item_file(text)
                && &item.id == id
            {
                return Ok(Some(item));
            }
        }
        Ok(None)
    }

    /// Every ID that was ever added to the items directory or recorded in a
    /// `Work-Closed` trailer.
    pub fn ever_added(&self) -> HashSet<Id> {
        self.changes
            .iter()
            .flat_map(|change| parse_lines(&change.added))
            .map(|item| item.id)
            .chain(self.closures.iter().map(|closure| closure.item.id.clone()))
            .collect()
    }
}

fn deletion(change: &FileChange, id: &Id) -> Option<ClosedItem> {
    if parse_lines(&change.added).any(|item| &item.id == id) {
        return None;
    }
    let item = parse_lines(&change.removed).find(|item| &item.id == id)?;
    Some(ClosedItem {
        item,
        hash: change.hash.clone(),
        subject: change.subject.clone(),
    })
}

/// The path of an item's file, relative to the git root.
fn item_path(id: &Id) -> String {
    format!("{FILE_NAME}/{}", id.as_str())
}

/// Valid closures from `Work-Closed` trailers, newest commit first. A value
/// must parse as an item line and its ID must also appear in a `Work:`
/// trailer of the same commit. The first record for an ID wins.
fn closed_from_trailers(commits: Vec<ClosedCommit>) -> Vec<ClosedItem> {
    let mut closures = Vec::new();
    let mut seen = HashSet::new();
    for commit in commits {
        for value in &commit.closed {
            let Ok(item) = parse_item_file(value) else {
                continue;
            };
            let paired = commit
                .work
                .iter()
                .any(|work| work.trim() == item.id.as_str());
            if paired && seen.insert(item.id.clone()) {
                closures.push(ClosedItem {
                    item,
                    hash: commit.hash.clone(),
                    subject: commit.subject.clone(),
                });
            }
        }
    }
    closures
}

fn parse_lines(lines: &[String]) -> impl Iterator<Item = Item> + '_ {
    lines.iter().filter_map(|line| parse_item_file(line).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeGit;
    use crate::items::parse_item_line;

    fn change(hash: &str, path: &str, removed: &[&str], added: &[&str]) -> FileChange {
        FileChange {
            hash: hash.into(),
            subject: format!("subject {hash}"),
            path: path.into(),
            removed: removed.iter().map(|s| s.to_string()).collect(),
            added: added.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn closed_commit(hash: &str, work: &[&str], closed: &[&str]) -> ClosedCommit {
        ClosedCommit {
            hash: hash.into(),
            subject: format!("subject {hash}"),
            work: work.iter().map(|s| s.to_string()).collect(),
            closed: closed.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn id(s: &str) -> Id {
        Id::parse(s).unwrap()
    }

    fn history() -> ItemsHistory {
        // Newest first.
        ItemsHistory::from_changes(vec![
            change(
                "c5",
                "TONKA/auth-7f3k",
                &["auth-7f3k  Passkey login  @nil"],
                &[],
            ),
            change(
                "c4",
                "TONKA/auth-7f3k",
                &["auth-7f3k  Passkey"],
                &["auth-7f3k  Passkey login  @nil"],
            ),
            change("c3", "TONKA/bill-2m9q", &["bill-2m9q  PDF invoices"], &[]),
            change("c2", "TONKA/bill-2m9q", &[], &["bill-2m9q  PDF invoices"]),
            change("c1", "TONKA/web-0000", &[], &["web-0000  Web"]),
        ])
    }

    #[test]
    fn pending_deletion_supersedes_an_older_closure_in_both_queries() {
        let auth = id("auth-7f3k");
        let mut items = Items::empty();
        let item = parse_item_line("auth-7f3k  Reopened").unwrap();
        items.pending.insert(auth.clone(), item.clone());
        let git = FakeGit::default();
        let single = States::query(&git, Some(&items), [&auth]).unwrap();
        let batch = States::from_history(Some(&items), &history());
        for states in [single, batch] {
            assert_eq!(states.resolve(&auth), (Status::Pending, Some(item.clone())));
            assert!(!states.into_closed().any(|closed| closed.item.id == auth));
        }
        assert!(git.history_queries.borrow().is_empty());
        assert!(git.closed_queries.borrow().is_empty());
    }

    #[test]
    fn finds_closed_items_and_their_commit() {
        let closed = history().closed_items(&HashSet::new());
        let summary: Vec<_> = closed
            .iter()
            .map(|c| format!("{} {} {}", c.item.id, c.hash, c.item.title))
            .collect();
        assert_eq!(
            summary,
            ["auth-7f3k c5 Passkey login", "bill-2m9q c3 PDF invoices"]
        );
    }

    #[test]
    fn open_items_are_not_closed() {
        let open = HashSet::from([id("bill-2m9q")]);
        let closed = history().closed_items(&open);
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].item.id, id("auth-7f3k"));
        assert!(history().closed_item(&id("web-0000")).is_none());
    }

    #[test]
    fn latest_closure_wins() {
        let history = ItemsHistory::from_changes(vec![
            change("c3", "TONKA/auth-7f3k", &["auth-7f3k  Second"], &[]),
            change("c2", "TONKA/auth-7f3k", &[], &["auth-7f3k  Second"]),
            change("c1", "TONKA/auth-7f3k", &["auth-7f3k  First"], &[]),
        ]);
        let closed = history.closed_item(&id("auth-7f3k")).unwrap();
        assert_eq!(
            (closed.hash.as_str(), closed.item.title.as_str()),
            ("c3", "Second")
        );
    }

    #[test]
    fn an_edit_is_not_a_closure() {
        let history = ItemsHistory::from_changes(vec![
            change(
                "c2",
                "TONKA/auth-7f3k",
                &["auth-7f3k  Old"],
                &["auth-7f3k  New"],
            ),
            change("c1", "TONKA/auth-7f3k", &[], &["auth-7f3k  Old"]),
        ]);
        assert!(history.closed_item(&id("auth-7f3k")).is_none());
    }

    #[test]
    fn collects_every_added_id() {
        let ids = history().ever_added();
        assert_eq!(ids.len(), 3);
        assert!(ids.contains(&id("web-0000")));
    }

    #[test]
    fn reads_only_the_named_item() {
        let git = FakeGit {
            items_history: vec![
                change("c2", "TONKA/auth-7f3k", &["auth-7f3k  Old"], &[]),
                change("c1", "TONKA/bill-2m9q", &["bill-2m9q  B"], &[]),
            ],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read_item(&git, &id("auth-7f3k")).unwrap();
        assert_eq!(history.changes.len(), 1);
        assert_eq!(
            history.closed_item(&id("auth-7f3k")).unwrap().item.title,
            "Old"
        );
        assert!(history.closed_item(&id("bill-2m9q")).is_none());
    }

    #[test]
    fn ignores_a_utf8_bom_when_reading_history() {
        let closed = ItemsHistory::from_changes(vec![change(
            "c1",
            "TONKA/auth-7f3k",
            &["\u{feff}auth-7f3k  Old"],
            &[],
        )]);
        assert_eq!(
            closed.closed_item(&id("auth-7f3k")).unwrap().item.title,
            "Old"
        );

        let added = ItemsHistory::from_changes(vec![change(
            "c1",
            "TONKA/auth-7f3k",
            &[],
            &["\u{feff}auth-7f3k  New"],
        )]);
        assert!(added.ever_added().contains(&id("auth-7f3k")));
    }

    #[test]
    fn reads_a_closure_from_trailers_when_the_file_never_appeared() {
        let git = FakeGit {
            closed_commits: vec![closed_commit(
                "c2",
                &["auth-7f3k"],
                &["auth-7f3k  Passkey login  @nil  | Store credentials"],
            )],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read(&git, None).unwrap();
        let closed = history.closed_items(&HashSet::new());
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].item.id, id("auth-7f3k"));
        assert_eq!(closed[0].item.title, "Passkey login");
        assert_eq!(closed[0].item.owners, ["nil"]);
        assert_eq!(
            closed[0].item.description.as_deref(),
            Some("Store credentials")
        );
        assert_eq!(
            (closed[0].hash.as_str(), closed[0].subject.as_str()),
            ("c2", "subject c2")
        );
        assert!(history.ever_added().contains(&id("auth-7f3k")));

        let single = ItemsHistory::read_item(&git, &id("auth-7f3k")).unwrap();
        assert_eq!(
            single.closed_item(&id("auth-7f3k")).unwrap().item.title,
            "Passkey login"
        );
    }

    #[test]
    fn reads_several_paired_closures_from_one_commit() {
        let git = FakeGit {
            closed_commits: vec![closed_commit(
                "c1",
                &["auth-7f3k", "bill-2m9q"],
                &["auth-7f3k  Passkey", "bill-2m9q  PDF invoices"],
            )],
            ..FakeGit::default()
        };
        let closed = ItemsHistory::read(&git, None)
            .unwrap()
            .closed_items(&HashSet::new());
        let titles: Vec<_> = closed
            .iter()
            .map(|closure| (closure.item.id.as_str(), closure.item.title.as_str()))
            .collect();
        assert_eq!(
            titles,
            [("auth-7f3k", "Passkey"), ("bill-2m9q", "PDF invoices")]
        );
    }

    #[test]
    fn the_newest_trailer_closure_wins() {
        let git = FakeGit {
            closed_commits: vec![
                closed_commit("c3", &["auth-7f3k"], &["auth-7f3k  Latest"]),
                closed_commit("c2", &["auth-7f3k"], &["auth-7f3k  Older"]),
            ],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read(&git, None).unwrap();
        let closed = history.closed_item(&id("auth-7f3k")).unwrap();
        assert_eq!(
            (closed.hash.as_str(), closed.item.title.as_str()),
            ("c3", "Latest")
        );
    }

    #[test]
    fn a_real_file_closure_wins_and_is_not_duplicated() {
        let git = FakeGit {
            items_history: vec![
                change("c3", "TONKA/auth-7f3k", &["auth-7f3k  File title"], &[]),
                change("c2", "TONKA/auth-7f3k", &[], &["auth-7f3k  File title"]),
            ],
            closed_commits: vec![
                closed_commit("c9", &["auth-7f3k"], &["auth-7f3k  Trailer title"]),
                closed_commit("c8", &["auth-7f3k"], &["auth-7f3k  Older trailer"]),
            ],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read(&git, None).unwrap();
        let closed = history.closed_items(&HashSet::new());
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].item.title, "File title");
        assert_eq!(closed[0].hash, "c3");
        let single = history.closed_item(&id("auth-7f3k")).unwrap();
        assert_eq!(
            (single.hash.as_str(), single.item.title.as_str()),
            ("c3", "File title")
        );
    }

    #[test]
    fn ignores_unpaired_and_malformed_closures() {
        let git = FakeGit {
            closed_commits: vec![
                closed_commit("c5", &["auth-7f3k"], &["bill-2m9q  PDF invoices"]),
                closed_commit("c4", &["auth-7f3k"], &["auth-7f3k"]),
                closed_commit("c3", &[], &["auth-7f3k  No work trailer"]),
                closed_commit("c2", &["auth-7f3k"], &["mail-0000  Email @mentions"]),
                closed_commit("c1", &["auth-7f3k"], &["auth-7f3k  Valid closure"]),
            ],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read(&git, None).unwrap();
        let closed = history.closed_items(&HashSet::new());
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].hash, "c1");
        assert_eq!(closed[0].item.title, "Valid closure");
        assert!(history.closed_item(&id("bill-2m9q")).is_none());
        assert!(history.closed_item(&id("mail-0000")).is_none());
    }

    #[test]
    fn a_reopen_supersedes_a_squashed_closure_too() {
        let git = FakeGit {
            items_history: vec![change("c2", "TONKA/auth-7f3k", &[], &["auth-7f3k  New"])],
            closed_commits: vec![closed_commit("c1", &["auth-7f3k"], &["auth-7f3k  Old"])],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read(&git, None).unwrap();
        assert!(history.closed_item(&id("auth-7f3k")).is_none());
        assert!(history.closed_items(&HashSet::new()).is_empty());
    }

    #[test]
    fn trailers_do_not_close_an_open_item() {
        let git = FakeGit {
            closed_commits: vec![closed_commit(
                "c2",
                &["auth-7f3k"],
                &["auth-7f3k  Old title"],
            )],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read(&git, None).unwrap();
        let open = HashSet::from([id("auth-7f3k")]);
        assert!(history.closed_items(&open).is_empty());
        // The ID is still reserved even while the item is open.
        assert!(history.ever_added().contains(&id("auth-7f3k")));
    }

    #[test]
    fn read_item_asks_for_trailers_only_without_file_history() {
        let auth = id("auth-7f3k");
        let real = FakeGit {
            items_history: vec![change("c2", "TONKA/auth-7f3k", &["auth-7f3k  Old"], &[])],
            closed_commits: vec![closed_commit(
                "c9",
                &["auth-7f3k"],
                &["auth-7f3k  Trailer title"],
            )],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read_item(&real, &auth).unwrap();
        assert_eq!(history.closed_item(&auth).unwrap().item.title, "Old");
        assert!(real.closed_queries.borrow().is_empty());

        let squashed = FakeGit {
            closed_commits: vec![closed_commit(
                "c9",
                &["auth-7f3k"],
                &["auth-7f3k  Trailer title"],
            )],
            ..FakeGit::default()
        };
        let history = ItemsHistory::read_item(&squashed, &auth).unwrap();
        assert_eq!(
            history.closed_item(&auth).unwrap().item.title,
            "Trailer title"
        );
        assert_eq!(
            squashed.closed_queries.borrow().as_slice(),
            &[Some("auth-7f3k".to_owned())]
        );
    }

    #[test]
    fn only_a_paired_trailer_reserves_an_id() {
        let git = FakeGit {
            closed_commits: vec![
                closed_commit("c2", &["auth-7f3k"], &["auth-7f3k  Passkey"]),
                closed_commit("c1", &["bill-2m9q"], &["mail-0000  Email"]),
            ],
            ..FakeGit::default()
        };
        let known = ItemsHistory::read(&git, None).unwrap().ever_added();
        assert_eq!(known, HashSet::from([id("auth-7f3k")]));
    }
}

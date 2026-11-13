//! What the git history of the items directory says: which items were closed,
//! and by which commit, and which IDs ever existed.

use std::collections::{BTreeMap, HashSet};

use crate::Result;
use crate::git::{FileChange, Git};
use crate::id::Id;
use crate::items::{FILE_NAME, Item, parse_item_line};

/// How many commits `show` and `lint` read for trailers by default.
/// `--all-history` lifts the limit. The items directory history is always read
/// in full: it is short, and closed items can be old.
pub const DEFAULT_HISTORY: usize = 5000;

/// An item deleted from the items directory, as it was just before the
/// deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedItem {
    pub item: Item,
    /// The commit that deleted the file.
    pub hash: String,
    pub subject: String,
}

/// The history of the items directory, newest change first. A commit that
/// changes two item files produces two changes, one per file.
#[derive(Clone, Debug, Default)]
pub struct ItemsHistory {
    changes: Vec<FileChange>,
}

impl ItemsHistory {
    /// Reads the history of `TONKA/` at the git root of `git`.
    /// `max_count = None` reads all of it.
    pub fn read(git: &dyn Git, max_count: Option<usize>) -> Result<ItemsHistory> {
        Ok(ItemsHistory {
            changes: git.file_history(FILE_NAME, max_count)?,
        })
    }

    pub fn from_changes(changes: Vec<FileChange>) -> ItemsHistory {
        ItemsHistory { changes }
    }

    /// Items whose file was deleted and that are not in `open`, sorted by ID.
    /// A line that is removed and added back in the same commit is an edit,
    /// not a deletion. For items closed more than once, the latest wins.
    pub fn closed_items(&self, open: &HashSet<Id>) -> Vec<ClosedItem> {
        let mut closed: BTreeMap<Id, ClosedItem> = BTreeMap::new();
        for change in &self.changes {
            let added: HashSet<Id> = parse_lines(&change.added).map(|item| item.id).collect();
            for item in parse_lines(&change.removed) {
                if open.contains(&item.id)
                    || added.contains(&item.id)
                    || closed.contains_key(&item.id)
                {
                    continue;
                }
                closed.insert(
                    item.id.clone(),
                    ClosedItem {
                        item,
                        hash: change.hash.clone(),
                        subject: change.subject.clone(),
                    },
                );
            }
        }
        closed.into_values().collect()
    }

    /// The closed item with this ID, if `id` is not open. Reads only the
    /// history of `TONKA/<id>`.
    pub fn closed_item(&self, id: &Id) -> Option<ClosedItem> {
        let path = format!("{FILE_NAME}/{}", id.as_str());
        for change in &self.changes {
            if change.path != path {
                continue;
            }
            let added = parse_lines(&change.added).any(|item| &item.id == id);
            let removed = parse_lines(&change.removed).find(|item| &item.id == id);
            match (removed, added) {
                // The latest change is an edit, so the item is still open.
                (Some(_), true) => return None,
                (Some(item), false) => {
                    return Some(ClosedItem {
                        item,
                        hash: change.hash.clone(),
                        subject: change.subject.clone(),
                    });
                }
                // The latest change created or reopened the file.
                (None, true) => return None,
                (None, false) => {}
            }
        }
        None
    }

    /// Every ID that was ever added to the items directory.
    pub fn ever_added(&self) -> HashSet<Id> {
        self.changes
            .iter()
            .flat_map(|change| parse_lines(&change.added))
            .map(|item| item.id)
            .collect()
    }
}

fn parse_lines(lines: &[String]) -> impl Iterator<Item = Item> + '_ {
    lines.iter().filter_map(|line| parse_item_line(line).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(hash: &str, path: &str, removed: &[&str], added: &[&str]) -> FileChange {
        FileChange {
            hash: hash.into(),
            subject: format!("subject {hash}"),
            path: path.into(),
            removed: removed.iter().map(|s| s.to_string()).collect(),
            added: added.iter().map(|s| s.to_string()).collect(),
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
}

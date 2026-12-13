//! `tonka show`: the full state of one item, computed from the items
//! directory, the anchors and git history.

use crate::Result;
use crate::git::{Commit, Git};
use crate::history::{ClosedItem, ItemsHistory};
use crate::id::Id;
use crate::items::{Item, Items};
use crate::scan::Anchor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// In the items directory.
    Open,
    /// Deleted locally, but the deletion has not been committed.
    Pending,
    /// Not in the items directory, but found in its git history.
    Done,
    /// Not in the items directory or its history, but anchors or commits use it.
    Unknown,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::Pending => "pending",
            Status::Done => "done",
            Status::Unknown => "unknown",
        }
    }
}

pub(crate) fn local_item(items: Option<&Items>, id: &Id) -> Option<(Status, Item)> {
    let items = items?;
    if let Some(item) = items.get(id) {
        return Some((Status::Open, item.clone()));
    }
    items
        .pending
        .get(id)
        .map(|item| (Status::Pending, item.clone()))
}

#[derive(Clone, Debug)]
pub struct Report {
    pub id: Id,
    pub status: Status,
    /// `None` when the status is `Unknown`.
    pub item: Option<Item>,
    pub anchors: Vec<Anchor>,
    /// Newest first.
    pub commits: Vec<Commit>,
    /// The closure that made the item done, when there is one.
    pub closed: Option<ClosedItem>,
}

/// Builds the report for `id`, or `None` if nothing anywhere mentions it.
/// `history` limits how many commits are read for trailers, `None` reads all
/// of them. A closed item's own path history has no such limit.
pub fn build(
    id: &Id,
    items: Option<&Items>,
    anchors: &[Anchor],
    git: &dyn Git,
    history: Option<usize>,
) -> Result<Option<Report>> {
    let anchors: Vec<Anchor> = anchors.iter().filter(|a| &a.id == id).cloned().collect();
    let commits: Vec<Commit> = git
        .log(None, history)?
        .into_iter()
        .filter(|c| c.work.iter().any(|w| w == id.as_str()))
        .collect();

    let (status, item, closed) = match local_item(items, id) {
        Some((status, item)) => (status, Some(item), None),
        None => match ItemsHistory::read_item(git, id)?.closed_item(id) {
            Some(closed) => (Status::Done, Some(closed.item.clone()), Some(closed)),
            None => (Status::Unknown, None, None),
        },
    };

    if status == Status::Unknown && anchors.is_empty() && commits.is_empty() {
        return Ok(None);
    }
    Ok(Some(Report {
        id: id.clone(),
        status,
        item,
        anchors,
        commits,
        closed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeGit;
    use crate::git::FileChange;
    use crate::items::{Header, Items, StoredItem, parse_item_line};

    fn commit(hash: &str, work: &[&str]) -> Commit {
        Commit {
            hash: hash.into(),
            subject: format!("subject {hash}"),
            work: work.iter().map(|w| w.to_string()).collect(),
        }
    }

    fn id(s: &str) -> Id {
        Id::parse(s).unwrap()
    }

    fn items(lines: &[&str]) -> Items {
        let items = lines
            .iter()
            .map(|line| {
                let item = parse_item_line(line).unwrap();
                StoredItem {
                    file: item.id.to_string(),
                    item,
                }
            })
            .collect();
        Items::from_parts(Header::Current, items, Vec::new())
    }

    fn anchor(path: &str, id_text: &str) -> Anchor {
        Anchor {
            path: path.into(),
            line: 1,
            column: 1,
            kind: "TODO".into(),
            id: id(id_text),
            text: String::new(),
        }
    }

    #[test]
    fn open_item_with_anchors_and_commits() {
        let git = FakeGit {
            commits: vec![
                commit("c3", &["auth-7f3k"]),
                commit("c2", &["bill-2m9q"]),
                commit("c1", &["bill-2m9q", "auth-7f3k"]),
            ],
            ..FakeGit::default()
        };
        let items = items(&["auth-7f3k  Passkey login"]);
        let anchors = [anchor("a.ts", "auth-7f3k"), anchor("b.ts", "bill-2m9q")];
        let report = build(&id("auth-7f3k"), Some(&items), &anchors, &git, None)
            .unwrap()
            .unwrap();
        assert_eq!(report.status, Status::Open);
        assert_eq!(report.item.unwrap().title, "Passkey login");
        assert_eq!(report.anchors.len(), 1);
        let hashes: Vec<_> = report.commits.iter().map(|c| c.hash.as_str()).collect();
        assert_eq!(hashes, ["c3", "c1"]);
    }

    #[test]
    fn history_limit_is_passed_to_git() {
        let git = FakeGit {
            commits: vec![commit("c2", &[]), commit("c1", &["auth-7f3k"])],
            ..FakeGit::default()
        };
        let items = items(&["auth-7f3k  Passkey login"]);
        let report = build(&id("auth-7f3k"), Some(&items), &[], &git, Some(1))
            .unwrap()
            .unwrap();
        assert!(report.commits.is_empty());
    }

    #[test]
    fn closed_item_comes_from_history() {
        let git = FakeGit {
            items_history: vec![FileChange {
                hash: "c1".into(),
                path: "TONKA/bill-2m9q".into(),
                removed: vec!["bill-2m9q  PDF invoices".into()],
                ..FileChange::default()
            }],
            ..FakeGit::default()
        };
        let items = items(&[]);
        let report = build(&id("bill-2m9q"), Some(&items), &[], &git, None)
            .unwrap()
            .unwrap();
        assert_eq!(report.status, Status::Done);
        assert_eq!(report.item.unwrap().title, "PDF invoices");
        assert_eq!(report.closed.unwrap().hash, "c1");
    }

    #[test]
    fn unknown_item_needs_some_trace() {
        let git = FakeGit::default();
        assert!(
            build(&id("zzz-0000"), None, &[], &git, None)
                .unwrap()
                .is_none()
        );

        let anchors = [anchor("a.ts", "zzz-0000")];
        let report = build(&id("zzz-0000"), None, &anchors, &git, None)
            .unwrap()
            .unwrap();
        assert_eq!(report.status, Status::Unknown);
        assert!(report.item.is_none());
    }
}

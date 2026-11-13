//! `tonka why`: from a line of code back to the item that produced it.
//!
//! `git blame` gives the commit that last touched the line. The commit's
//! `Work:` trailers give the item. Nothing is stored for this: the chain comes
//! from history that is already there.

use crate::Result;
use crate::git::{Commit, Git};
use crate::history::ItemsHistory;
use crate::id::Id;
use crate::items::{Item, Items};
use crate::show::Status;

#[derive(Clone, Debug)]
pub struct Trace {
    pub id: Id,
    pub status: Status,
    pub item: Option<Item>,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub path: String,
    pub line: u64,
    /// `None` when the line is uncommitted.
    pub commit: Option<Commit>,
    /// One entry per valid `Work:` trailer, in trailer order. Empty when the
    /// commit has no trailer.
    pub items: Vec<Trace>,
}

/// Follows `git blame` and the `Work:` trailer of the commit it finds. The
/// caller supplies the open items so this doesn't read `TONKA/` twice.
pub fn trace(git: &dyn Git, items: Option<&Items>, path: &str, line: u64) -> Result<Report> {
    let commit = match git.blame(path, line)? {
        Some(hash) => git.commit(&hash)?,
        None => None,
    };
    let ids: Vec<Id> = commit
        .as_ref()
        .map(|commit| {
            commit
                .work
                .iter()
                .filter_map(|value| Id::parse(value))
                .collect()
        })
        .unwrap_or_default();
    let needs_history = ids
        .iter()
        .any(|id| !items.is_some_and(|items| items.contains(id)));
    let history = if needs_history {
        Some(ItemsHistory::read(git, None)?)
    } else {
        None
    };

    let mut traces = Vec::new();
    for id in ids {
        let (status, item) = match items.and_then(|items| items.get(&id)) {
            Some(item) => (Status::Open, Some(item.clone())),
            None => match history
                .as_ref()
                .and_then(|history| history.closed_item(&id))
            {
                Some(closed) => (Status::Done, Some(closed.item)),
                None => (Status::Unknown, None),
            },
        };
        traces.push(Trace { id, status, item });
    }

    Ok(Report {
        path: path.to_owned(),
        line,
        commit,
        items: traces,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeGit;
    use crate::git::FileChange;
    use crate::items::{Header, Items, StoredItem, parse_item_line};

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

    fn commit(hash: &str, work: &[&str]) -> Commit {
        Commit {
            hash: hash.into(),
            subject: format!("subject {hash}"),
            work: work.iter().map(|w| w.to_string()).collect(),
        }
    }

    #[test]
    fn follows_blame_to_an_open_item() {
        let git = FakeGit {
            commits: vec![commit("c1", &["auth-7f3k"])],
            blame: [("src/a.ts".into(), 4)]
                .into_iter()
                .map(|(path, line)| ((path, line), "c1".into()))
                .collect(),
            ..FakeGit::default()
        };
        let items = items(&["auth-7f3k  Passkey login"]);
        let report = trace(&git, Some(&items), "src/a.ts", 4).unwrap();
        assert_eq!(report.commit.as_ref().unwrap().hash, "c1");
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].status, Status::Open);
        assert_eq!(
            report.items[0].item.as_ref().unwrap().title,
            "Passkey login"
        );
    }

    #[test]
    fn follows_blame_to_a_closed_item() {
        let git = FakeGit {
            commits: vec![commit("c1", &["bill-2m9q"])],
            items_history: vec![FileChange {
                hash: "c2".into(),
                path: "TONKA/bill-2m9q".into(),
                removed: vec!["bill-2m9q  PDF invoices".into()],
                ..FileChange::default()
            }],
            blame: [("src/b.ts".into(), 2)]
                .into_iter()
                .map(|(path, line)| ((path, line), "c1".into()))
                .collect(),
            ..FakeGit::default()
        };
        let items = items(&[]);
        let report = trace(&git, Some(&items), "src/b.ts", 2).unwrap();
        assert_eq!(report.items[0].status, Status::Done);
        assert_eq!(report.items[0].item.as_ref().unwrap().title, "PDF invoices");
    }

    #[test]
    fn reports_no_item_without_a_trailer() {
        let git = FakeGit {
            commits: vec![commit("c1", &[])],
            blame: [("src/a.ts".into(), 1)]
                .into_iter()
                .map(|(path, line)| ((path, line), "c1".into()))
                .collect(),
            ..FakeGit::default()
        };
        let report = trace(&git, None, "src/a.ts", 1).unwrap();
        assert!(report.items.is_empty());
        assert!(report.commit.is_some());
    }

    #[test]
    fn reports_an_uncommitted_line() {
        let git = FakeGit::default();
        let report = trace(&git, None, "src/a.ts", 1).unwrap();
        assert!(report.commit.is_none());
        assert!(report.items.is_empty());
    }
}

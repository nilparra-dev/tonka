//! `tonka why` lists the items linked to a line's last commit.
//! `--explain` also checks the line for direct anchors.

use std::collections::HashSet;
use std::path::Path;

use crate::Result;
use crate::git::{Commit, Git};
use crate::history::ItemsHistory;
use crate::id::Id;
use crate::items::{Item, Items};
use crate::scan;
use crate::show::Status;

/// Why an item is attached to a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    /// A valid anchor on the queried line itself.
    Anchor,
    /// A `Work:` trailer on the commit that last touched the line.
    Trailer,
    Both,
}

#[derive(Clone, Debug)]
pub struct Trace {
    pub id: Id,
    pub status: Status,
    pub item: Option<Item>,
    pub evidence: Evidence,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub path: String,
    pub line: u64,
    /// `None` when the line is uncommitted.
    pub commit: Option<Commit>,
    /// Items attached to the line. `trace` has one entry per valid `Work:`
    /// trailer, in trailer order. `explain` merges anchor and trailer IDs.
    pub items: Vec<Trace>,
}

/// Follows `git blame` and the `Work:` trailer of the commit it finds. The
/// caller supplies the open items so this doesn't read `TONKA/` twice.
pub fn trace(git: &dyn Git, items: Option<&Items>, path: &str, line: u64) -> Result<Report> {
    let commit = blame_commit(git, path, line)?;
    let found = trailer_ids(commit.as_ref())
        .map(|id| (id, Evidence::Trailer))
        .collect();
    Ok(Report {
        path: path.to_owned(),
        line,
        commit,
        items: resolve(git, items, found)?,
    })
}

/// Like `trace`, but also scans the queried file for valid anchors on the
/// exact line. Each item appears once, anchor IDs before trailer IDs, with the
/// evidence that attached it. Uncommitted lines work: `git blame` has no
/// commit for them, but the anchor is still in the working tree.
pub fn explain(
    git: &dyn Git,
    items: Option<&Items>,
    root: &Path,
    path: &str,
    line: u64,
) -> Result<Report> {
    let commit = blame_commit(git, path, line)?;
    let scan = scan::scan_paths(root, &[path.to_owned()]);
    if let Some(warning) = scan.warnings.first() {
        return Err(crate::Error::invalid(format!(
            "cannot check anchors: {warning}"
        )));
    }
    let trailers: Vec<_> = trailer_ids(commit.as_ref()).collect();
    let linked: HashSet<_> = trailers.iter().collect();
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for anchor in scan.anchors {
        if anchor.line == line
            && Path::new(&anchor.path) == Path::new(path)
            && seen.insert(anchor.id.clone())
        {
            let source = if linked.contains(&anchor.id) {
                Evidence::Both
            } else {
                Evidence::Anchor
            };
            found.push((anchor.id, source));
        }
    }
    for id in trailers {
        if seen.insert(id.clone()) {
            found.push((id, Evidence::Trailer));
        }
    }
    Ok(Report {
        path: path.to_owned(),
        line,
        commit,
        items: resolve(git, items, found)?,
    })
}

fn blame_commit(git: &dyn Git, path: &str, line: u64) -> Result<Option<Commit>> {
    match git.blame(path, line)? {
        Some(hash) => git.commit(&hash),
        None => Ok(None),
    }
}

fn trailer_ids(commit: Option<&Commit>) -> impl Iterator<Item = Id> {
    commit
        .into_iter()
        .flat_map(|commit| &commit.work)
        .filter_map(|value| Id::parse(value))
}

/// Resolves the status and item of each ID, in order. Open items need no
/// history. One missing ID reads only its own path; several read `TONKA/` once
/// rather than running git for each one.
fn resolve(git: &dyn Git, items: Option<&Items>, found: Vec<(Id, Evidence)>) -> Result<Vec<Trace>> {
    let missing: Vec<&Id> = found
        .iter()
        .map(|(id, _)| id)
        .filter(|id| !items.is_some_and(|items| items.contains(id)))
        .take(2)
        .collect();
    let history = match missing.as_slice() {
        [] => None,
        [id] => Some(ItemsHistory::read_item(git, id)?),
        _ => Some(ItemsHistory::read(git, None)?),
    };

    Ok(found
        .into_iter()
        .map(|(id, evidence)| {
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
            Trace {
                id,
                status,
                item,
                evidence,
            }
        })
        .collect())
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
    fn resolves_several_closed_items_from_one_history() {
        let git = FakeGit {
            commits: vec![commit("c1", &["bill-2m9q", "auth-7f3k"])],
            items_history: vec![
                FileChange {
                    hash: "c3".into(),
                    path: "TONKA/bill-2m9q".into(),
                    removed: vec!["bill-2m9q  PDF invoices".into()],
                    ..FileChange::default()
                },
                FileChange {
                    hash: "c2".into(),
                    path: "TONKA/auth-7f3k".into(),
                    removed: vec!["auth-7f3k  Passkey login".into()],
                    ..FileChange::default()
                },
            ],
            blame: [("src/c.ts".into(), 1)]
                .into_iter()
                .map(|(path, line)| ((path, line), "c1".into()))
                .collect(),
            ..FakeGit::default()
        };
        let report = trace(&git, Some(&items(&[])), "src/c.ts", 1).unwrap();
        assert_eq!(report.items.len(), 2);
        assert_eq!(report.items[0].status, Status::Done);
        assert_eq!(report.items[1].status, Status::Done);
        assert_eq!(report.items[0].item.as_ref().unwrap().title, "PDF invoices");
        assert_eq!(
            report.items[1].item.as_ref().unwrap().title,
            "Passkey login"
        );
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

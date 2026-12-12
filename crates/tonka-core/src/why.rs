//! `tonka why` lists the items linked to a line's last commit.
//! `--explain` also checks the line for direct anchors.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use crate::Error;
use crate::Result;
use crate::git::{Commit, Git};
use crate::history::States;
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
pub fn trace(
    git: &dyn Git,
    items: Option<&Items>,
    root: &Path,
    path: &str,
    line: u64,
) -> Result<Report> {
    let commit = blame_commit(git, root, path, line)?;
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
    let commit = blame_commit(git, root, path, line)?;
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

fn blame_commit(git: &dyn Git, root: &Path, path: &str, line: u64) -> Result<Option<Commit>> {
    check_line(root, path, line)?;
    match git.blame(path, line) {
        Ok(Some(hash)) => git.commit(&hash),
        Ok(None) => Ok(None),
        // A file git has never seen has no blame, but its anchors in the
        // working tree are still evidence. `check_line` already proved that
        // the file and the line exist.
        Err(err) => {
            if git.path_has_history(path)? {
                Err(err)
            } else {
                Ok(None)
            }
        }
    }
}

/// Rejects a path that is missing and a line outside the file, before git
/// answers with its own wording.
fn check_line(root: &Path, path: &str, line: u64) -> Result<()> {
    let absolute = root.join(path);
    let bytes = match fs::read(&absolute) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Err(Error::invalid(format!("no such file: {path}")));
        }
        Err(err) => return Err(Error::io(&absolute, err)),
    };
    let lines = line_count(&bytes);
    if line == 0 || line > lines {
        return Err(Error::invalid(format!(
            "{path} has {lines} {}, there is no line {line}",
            if lines == 1 { "line" } else { "lines" }
        )));
    }
    Ok(())
}

/// The number of lines in `bytes`. UTF-8 and UTF-16 both encode a line break
/// with one `0x0A` byte (U+000A is `0A`, `0A 00` or `00 0A`), so this counts
/// UTF-16 files the scanner reads without decoding them first.
fn line_count(bytes: &[u8]) -> u64 {
    if bytes.is_empty() {
        return 0;
    }
    let breaks = bytes.iter().filter(|byte| **byte == b'\n').count() as u64;
    let tail = match bytes.iter().rposition(|byte| *byte == b'\n') {
        Some(index) => &bytes[index + 1..],
        None => bytes,
    };
    // A final line break leaves nothing after it, or the high byte of a
    // two-byte UTF-16 unit.
    if tail.is_empty() || tail == [0] {
        breaks
    } else {
        breaks + 1
    }
}

fn trailer_ids(commit: Option<&Commit>) -> impl Iterator<Item = Id> {
    commit.into_iter().flat_map(Commit::work_ids)
}

/// Resolves the status and item of each ID, in order. Open items need no
/// history. One missing ID reads only its own path; several read `TONKA/` once
/// rather than running git for each one.
fn resolve(git: &dyn Git, items: Option<&Items>, found: Vec<(Id, Evidence)>) -> Result<Vec<Trace>> {
    let states = States::query(git, items, found.iter().map(|(id, _)| id))?;

    Ok(found
        .into_iter()
        .map(|(id, evidence)| {
            let (status, item) = states.resolve(&id);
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

    /// A working tree with enough lines for the queried line to exist.
    fn tree(lines: u64) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let body: String = (1..=lines).map(|n| format!("line {n}\n")).collect();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/a.ts"), &body).unwrap();
        std::fs::write(dir.path().join("src/b.ts"), &body).unwrap();
        std::fs::write(dir.path().join("src/c.ts"), &body).unwrap();
        dir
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
        let dir = tree(4);
        let report = trace(&git, Some(&items), dir.path(), "src/a.ts", 4).unwrap();
        assert!(git.history_queries.borrow().is_empty());
        assert!(git.closed_queries.borrow().is_empty());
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
        let dir = tree(2);
        let report = trace(&git, Some(&items), dir.path(), "src/b.ts", 2).unwrap();
        assert_eq!(report.items[0].status, Status::Done);
        assert_eq!(report.items[0].item.as_ref().unwrap().title, "PDF invoices");
    }

    #[test]
    fn repeated_trailers_keep_both_traces_but_read_one_path() {
        let git = FakeGit {
            commits: vec![commit("c1", &["bill-2m9q", "auth-7f3k", "bill-2m9q"])],
            blame: [(("src/a.ts".into(), 1), "c1".into())].into(),
            ..FakeGit::default()
        };
        let dir = tree(1);
        let items = items(&["auth-7f3k  Login"]);
        let report = trace(&git, Some(&items), dir.path(), "src/a.ts", 1).unwrap();
        assert_eq!(
            report
                .items
                .iter()
                .map(|trace| trace.id.as_str())
                .collect::<Vec<_>>(),
            ["bill-2m9q", "auth-7f3k", "bill-2m9q"]
        );
        assert_eq!(git.history_queries.borrow().as_slice(), ["TONKA/bill-2m9q"]);
        assert_eq!(
            git.closed_queries.borrow().as_slice(),
            [Some("bill-2m9q".to_owned())]
        );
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
        let dir = tree(1);
        let report = trace(&git, Some(&items(&[])), dir.path(), "src/c.ts", 1).unwrap();
        assert_eq!(git.history_queries.borrow().as_slice(), ["TONKA"]);
        assert_eq!(git.closed_queries.borrow().as_slice(), [None]);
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
        let dir = tree(1);
        let report = trace(&git, None, dir.path(), "src/a.ts", 1).unwrap();
        assert!(report.items.is_empty());
        assert!(report.commit.is_some());
    }

    #[test]
    fn reports_an_uncommitted_line() {
        let git = FakeGit::default();
        let dir = tree(1);
        let report = trace(&git, None, dir.path(), "src/a.ts", 1).unwrap();
        assert!(report.commit.is_none());
        assert!(report.items.is_empty());
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let dir = tree(1);
        let err = trace(&FakeGit::default(), None, dir.path(), "src/nope.ts", 1).unwrap_err();
        assert_eq!(err.to_string(), "no such file: src/nope.ts");
    }

    #[test]
    fn a_line_outside_the_file_is_an_error() {
        let dir = tree(2);
        let err = trace(&FakeGit::default(), None, dir.path(), "src/a.ts", 3).unwrap_err();
        assert_eq!(err.to_string(), "src/a.ts has 2 lines, there is no line 3");
        assert!(
            trace(&FakeGit::default(), None, dir.path(), "src/a.ts", 2).is_ok(),
            "the last line is valid"
        );
    }

    #[test]
    fn line_count_reads_utf16_without_decoding_it() {
        let mut bytes = vec![0xff, 0xfe];
        for unit in "one\r\ntwo\r\n".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(line_count(&bytes), 2);
        assert_eq!(line_count(b""), 0);
        assert_eq!(line_count(b"one"), 1);
        assert_eq!(line_count(b"one\n"), 1);
        assert_eq!(line_count(b"one\ntwo"), 2);
    }
}

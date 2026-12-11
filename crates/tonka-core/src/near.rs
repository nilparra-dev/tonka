//! `tonka near`: work related to a path or line.
//!
//! One scan of the requested path, one history of that path and one read of
//! the items history. Everything else is assembled from those three answers.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::Result;
use crate::git::{Commit, Git};
use crate::history::{ClosedItem, ItemsHistory};
use crate::id::Id;
use crate::items::{Item, Items};
use crate::scan::Anchor;
use crate::show::Status;
use crate::workspace::Workspace;

/// The answer to `tonka near`: every item with at least one reason.
#[derive(Clone, Debug)]
pub struct Report {
    /// The requested path, relative to the workspace root.
    pub path: String,
    /// The requested line, 1-based.
    pub line: Option<u64>,
    /// Sorted by the best reason, then by ID.
    pub matches: Vec<Match>,
    /// Files the scan could not read. The CLI prints them to stderr.
    pub warnings: Vec<String>,
}

/// One related item and every reason it is related.
#[derive(Clone, Debug)]
pub struct Match {
    pub id: Id,
    pub status: Status,
    /// `None` for unknown items.
    pub item: Option<Item>,
    /// Exact-line anchors first, then other anchors in path order, then
    /// commits newest first.
    pub reasons: Vec<Reason>,
}

/// Why one item is near the requested path.
#[derive(Clone, Debug)]
pub enum Reason {
    /// An anchor on the requested line.
    AnchorLine(Anchor),
    /// An anchor elsewhere in the requested file or under the requested
    /// directory.
    AnchorFile(Anchor),
    /// A commit that touched the path and carries the item in a `Work:`
    /// trailer.
    Commit(Commit),
}

impl Reason {
    /// Lower ranks sort first: the exact line, then the rest of the path,
    /// then history.
    fn rank(&self) -> u8 {
        match self {
            Reason::AnchorLine(_) => 0,
            Reason::AnchorFile(_) => 1,
            Reason::Commit(_) => 2,
        }
    }
}

/// Finds the work related to `path`, relative to the workspace root, with `/`
/// separators. `line` is 1-based and optional. A directory is accepted.
pub fn build(
    workspace: &Workspace,
    git: &dyn Git,
    path: &str,
    line: Option<u64>,
) -> Result<Report> {
    let scan = workspace.scan_paths(&[path.to_owned()]);
    let commits = git.path_log(path, None)?;

    let items = workspace.load_items()?;
    let current_open: HashSet<Id> = items
        .iter()
        .flat_map(|items| items.items())
        .map(|(_, item)| item.id.clone())
        .collect();
    let history = ItemsHistory::read(git, None)?;
    let closed: BTreeMap<Id, ClosedItem> = history
        .closed_items(&current_open)
        .into_iter()
        .map(|closed| (closed.item.id.clone(), closed))
        .collect();

    let mut matches: BTreeMap<Id, Match> = BTreeMap::new();

    // Anchors first, so the reasons inside a match start with the most
    // specific evidence.
    for anchor in &scan.anchors {
        let reason = if line == Some(anchor.line) {
            Reason::AnchorLine(anchor.clone())
        } else {
            Reason::AnchorFile(anchor.clone())
        };
        match_entry(&mut matches, &anchor.id, items.as_ref(), &closed)
            .reasons
            .push(reason);
    }

    // A commit with two valid `Work:` lines relates to both items; a repeated
    // line still links one.
    for commit in &commits {
        let ids: BTreeSet<Id> = commit
            .work
            .iter()
            .filter_map(|work| Id::parse(work))
            .collect();
        for id in ids {
            match_entry(&mut matches, &id, items.as_ref(), &closed)
                .reasons
                .push(Reason::Commit(commit.clone()));
        }
    }

    let mut matches: Vec<Match> = matches.into_values().collect();
    for entry in &mut matches {
        // Stable: anchors keep the scan order and commits stay newest first.
        entry.reasons.sort_by_key(Reason::rank);
    }
    // The map already ordered the matches by ID; a stable sort by the best
    // reason keeps that order for ties.
    matches.sort_by_key(|entry| entry.reasons.first().map_or(3, Reason::rank));

    Ok(Report {
        path: path.to_owned(),
        line,
        matches,
        warnings: scan.warnings,
    })
}

fn match_entry<'a>(
    matches: &'a mut BTreeMap<Id, Match>,
    id: &Id,
    items: Option<&Items>,
    closed: &BTreeMap<Id, ClosedItem>,
) -> &'a mut Match {
    matches.entry(id.clone()).or_insert_with(|| {
        let (status, item) = match items.and_then(|items| items.get(id)) {
            Some(item) => (Status::Open, Some(item.clone())),
            None => match closed.get(id) {
                Some(closed) => (Status::Done, Some(closed.item.clone())),
                None => (Status::Unknown, None),
            },
        };
        Match {
            id: id.clone(),
            status,
            item,
            reasons: Vec::new(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeGit;
    use crate::git::FileChange;

    fn commit(hash: &str, work: &[&str]) -> Commit {
        Commit {
            hash: hash.into(),
            subject: format!("subject {hash}"),
            work: work.iter().map(|w| w.to_string()).collect(),
        }
    }

    fn touch(hash: &str, path: &str) -> FileChange {
        FileChange {
            hash: hash.into(),
            subject: format!("subject {hash}"),
            path: path.into(),
            ..FileChange::default()
        }
    }

    /// Builds an anchor line without writing the literal marker followed by an
    /// ID in this source, so the repository's own scanner does not treat the
    /// test fixture as work.
    fn marker(kind: &str, id_text: &str, text: &str) -> String {
        format!("{kind}({id_text}){text}")
    }

    fn workspace(files: &[(&str, String)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("TONKA")).unwrap();
        std::fs::write(dir.path().join("TONKA/README"), "# tonka 2\n").unwrap();
        for (path, content) in files {
            let path = dir.path().join(path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, content).unwrap();
        }
        dir
    }

    fn item(root: &std::path::Path, line: &str) {
        let id = line.split_whitespace().next().unwrap();
        std::fs::write(root.join("TONKA").join(id), format!("{line}\n")).unwrap();
    }

    fn reasons(entry: &Match) -> Vec<String> {
        entry
            .reasons
            .iter()
            .map(|reason| match reason {
                Reason::AnchorLine(anchor) => format!("line {}:{}", anchor.line, anchor.id),
                Reason::AnchorFile(anchor) => format!("file {}:{}", anchor.line, anchor.id),
                Reason::Commit(commit) => format!("commit {}", commit.hash),
            })
            .collect()
    }

    #[test]
    fn ranks_line_anchors_then_file_anchors_then_commits() {
        let file = format!(
            "// {}\n// {}\n// {}\n",
            marker("TODO", "web-0000", ": web"),
            marker("TODO", "auth-7f3k", ": auth"),
            marker("FIXME", "bill-2m9q", ": bill"),
        );
        let dir = workspace(&[("src/auth.ts", file)]);
        item(dir.path(), "auth-7f3k  Passkey login");
        item(dir.path(), "bill-2m9q  PDF invoices");
        item(dir.path(), "web-0000  Web");
        item(dir.path(), "aaa-0000  Anchorless");
        // Newest first. Both commits link the item that only appears in
        // history.
        let git = FakeGit {
            commits: vec![commit("c1", &["aaa-0000"]), commit("c0", &["aaa-0000"])],
            items_history: vec![touch("c1", "src/auth.ts"), touch("c0", "src/auth.ts")],
            ..FakeGit::default()
        };

        let report = build(&Workspace::new(dir.path()), &git, "src/auth.ts", Some(2)).unwrap();

        let rows: Vec<_> = report
            .matches
            .iter()
            .map(|entry| (entry.id.as_str(), entry.status.as_str(), reasons(entry)))
            .collect();
        assert_eq!(
            rows,
            [
                ("auth-7f3k", "open", vec!["line 2:auth-7f3k".to_owned()]),
                ("bill-2m9q", "open", vec!["file 3:bill-2m9q".to_owned()]),
                ("web-0000", "open", vec!["file 1:web-0000".to_owned()]),
                (
                    "aaa-0000",
                    "open",
                    vec!["commit c1".to_owned(), "commit c0".to_owned()]
                ),
            ]
        );
    }

    #[test]
    fn exact_line_anchor_outranks_the_other_anchors_in_the_file() {
        let file = format!(
            "// {}\n// {}\n// {}\n// {}\n",
            marker("TODO", "auth-7f3k", " first"),
            marker("FIXME", "auth-7f3k", " second"),
            marker("HACK", "auth-7f3k", " third"),
            marker("TODO", "bill-2m9q", " bill"),
        );
        let dir = workspace(&[("src/auth.ts", file)]);
        item(dir.path(), "auth-7f3k  Passkey login");
        item(dir.path(), "bill-2m9q  PDF invoices");

        let report = build(
            &Workspace::new(dir.path()),
            &FakeGit::default(),
            "src/auth.ts",
            Some(3),
        )
        .unwrap();

        assert_eq!(report.matches[0].id.as_str(), "auth-7f3k");
        assert_eq!(
            reasons(&report.matches[0]),
            ["line 3:auth-7f3k", "file 1:auth-7f3k", "file 2:auth-7f3k"]
        );
        match &report.matches[0].reasons[0] {
            Reason::AnchorLine(anchor) => {
                assert_eq!(anchor.kind, "HACK");
                assert_eq!(anchor.text, "third");
            }
            other => panic!("expected an exact-line anchor, got {other:?}"),
        }
        assert_eq!(reasons(&report.matches[1]), ["file 4:bill-2m9q"]);
    }

    #[test]
    fn commits_are_newest_first_after_every_anchor() {
        let file = format!("// {}\n", marker("TODO", "auth-7f3k", ": auth"));
        let dir = workspace(&[("src/auth.ts", file)]);
        item(dir.path(), "auth-7f3k  Passkey login");
        let git = FakeGit {
            commits: vec![
                commit("c3", &["auth-7f3k"]),
                commit("c2", &["auth-7f3k"]),
                commit("c1", &["auth-7f3k"]),
            ],
            items_history: vec![
                touch("c3", "src/auth.ts"),
                touch("c2", "src/auth.ts"),
                touch("c1", "src/auth.ts"),
            ],
            ..FakeGit::default()
        };

        let report = build(&Workspace::new(dir.path()), &git, "src/auth.ts", None).unwrap();

        assert_eq!(
            reasons(&report.matches[0]),
            ["file 1:auth-7f3k", "commit c3", "commit c2", "commit c1"]
        );
    }

    #[test]
    fn a_commit_with_two_work_lines_links_both_items_once() {
        let dir = workspace(&[("src/empty.ts", "no anchors\n".to_owned())]);
        item(dir.path(), "auth-7f3k  Passkey login");
        item(dir.path(), "bill-2m9q  PDF invoices");
        let git = FakeGit {
            commits: vec![commit("c1", &["auth-7f3k", "auth-7f3k", "bill-2m9q"])],
            items_history: vec![touch("c1", "src/empty.ts")],
            ..FakeGit::default()
        };

        let report = build(&Workspace::new(dir.path()), &git, "src/empty.ts", None).unwrap();

        assert_eq!(
            report
                .matches
                .iter()
                .map(|entry| (entry.id.as_str(), reasons(entry)))
                .collect::<Vec<_>>(),
            [
                ("auth-7f3k", vec!["commit c1".to_owned()]),
                ("bill-2m9q", vec!["commit c1".to_owned()]),
            ]
        );
    }

    #[test]
    fn a_malformed_work_trailer_matches_nothing() {
        let dir = workspace(&[("src/empty.ts", "no anchors\n".to_owned())]);
        let git = FakeGit {
            commits: vec![commit("c1", &["not-an-id"])],
            items_history: vec![touch("c1", "src/empty.ts")],
            ..FakeGit::default()
        };

        let report = build(&Workspace::new(dir.path()), &git, "src/empty.ts", None).unwrap();

        assert!(report.matches.is_empty());
    }

    #[test]
    fn closed_and_unknown_items_keep_their_status_and_title() {
        let file = format!(
            "// {}\n// {}\n",
            marker("TODO", "bill-2m9q", ": invoices"),
            marker("TODO", "ghost-0000", ": nowhere"),
        );
        let dir = workspace(&[("src/auth.ts", file)]);
        item(dir.path(), "auth-7f3k  Passkey login");
        let git = FakeGit {
            items_history: vec![FileChange {
                hash: "c1".into(),
                subject: "close bill".into(),
                path: "TONKA/bill-2m9q".into(),
                removed: vec!["bill-2m9q  PDF invoices".into()],
                ..FileChange::default()
            }],
            ..FakeGit::default()
        };

        let report = build(&Workspace::new(dir.path()), &git, "src/auth.ts", None).unwrap();

        let rows: Vec<_> = report
            .matches
            .iter()
            .map(|entry| {
                (
                    entry.id.as_str(),
                    entry.status.as_str(),
                    entry.item.as_ref().map(|item| item.title.as_str()),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("bill-2m9q", "done", Some("PDF invoices")),
                ("ghost-0000", "unknown", None),
            ]
        );
    }

    #[test]
    fn a_directory_reads_anchors_and_commits_under_it() {
        let a = format!("// {}\n", marker("TODO", "auth-7f3k", ": auth"));
        let b = format!("// {}\n", marker("FIXME", "bill-2m9q", ": bill"));
        let dir = workspace(&[("src/a.ts", a), ("src/b.ts", b)]);
        item(dir.path(), "auth-7f3k  Passkey login");
        item(dir.path(), "bill-2m9q  PDF invoices");
        let git = FakeGit {
            commits: vec![commit("c2", &["auth-7f3k"]), commit("c1", &["bill-2m9q"])],
            items_history: vec![touch("c2", "src/a.ts"), touch("c1", "src/b.ts")],
            ..FakeGit::default()
        };

        let report = build(&Workspace::new(dir.path()), &git, "src", None).unwrap();

        let rows: Vec<_> = report
            .matches
            .iter()
            .map(|entry| (entry.id.as_str(), reasons(entry)))
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "auth-7f3k",
                    vec!["file 1:auth-7f3k".to_owned(), "commit c2".to_owned()]
                ),
                (
                    "bill-2m9q",
                    vec!["file 1:bill-2m9q".to_owned(), "commit c1".to_owned()]
                ),
            ]
        );
    }

    #[test]
    fn a_path_with_spaces_works_like_any_other() {
        let file = format!("// {}\n", marker("TODO", "auth-7f3k", ": plan"));
        let dir = workspace(&[("docs/my plan.md", file)]);
        item(dir.path(), "auth-7f3k  Passkey login");

        let report = build(
            &Workspace::new(dir.path()),
            &FakeGit::default(),
            "docs/my plan.md",
            Some(1),
        )
        .unwrap();

        assert_eq!(report.path, "docs/my plan.md");
        assert_eq!(reasons(&report.matches[0]), ["line 1:auth-7f3k"]);
    }

    #[test]
    fn ignored_paths_have_no_anchors() {
        let ignored = format!("// {}\n", marker("TODO", "auth-7f3k", ": example"));
        let real = format!("// {}\n", marker("TODO", "bill-2m9q", ": real"));
        let dir = workspace(&[
            (".ignore", "docs/\n".to_owned()),
            ("docs/guide.md", ignored),
            ("src/a.ts", real),
        ]);
        item(dir.path(), "auth-7f3k  Passkey login");
        item(dir.path(), "bill-2m9q  PDF invoices");
        let workspace = Workspace::new(dir.path());

        let ignored = build(&workspace, &FakeGit::default(), "docs/guide.md", None).unwrap();
        assert!(ignored.matches.is_empty());

        let real = build(&workspace, &FakeGit::default(), "src/a.ts", None).unwrap();
        assert_eq!(real.matches[0].id.as_str(), "bill-2m9q");
    }

    #[test]
    fn no_matches_is_an_empty_report() {
        let dir = workspace(&[("src/empty.ts", "nothing to see\n".to_owned())]);

        let report = build(
            &Workspace::new(dir.path()),
            &FakeGit::default(),
            "src/empty.ts",
            Some(7),
        )
        .unwrap();

        assert_eq!(report.path, "src/empty.ts");
        assert_eq!(report.line, Some(7));
        assert!(report.matches.is_empty());
        assert!(report.warnings.is_empty());
    }
}

//! `tonka lint`: checks that anchors, the items directory and its format agree.

use std::collections::{HashMap, HashSet};

use crate::changes::ChangedLines;
use crate::git::Commit;
use crate::id::Id;
use crate::items::{FILE_NAME, HEADER, Header, Items, README_NAME, VERSION};
use crate::scan::Anchor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Path relative to the repo root, with `/` separators. For problems in
    /// a commit message, the abbreviated commit hash.
    pub path: String,
    /// 1-based line, or 0 for problems in a commit message or the scan.
    pub line: u64,
    /// 1-based column, or 0 for problems in a commit message or the scan.
    pub column: u64,
    /// Stable name of the check, for `--json` output.
    pub rule: &'static str,
    /// The item this problem is about, when there is one. `lint --changed`
    /// uses it to spot anchors orphaned by a deleted item file.
    pub id: Option<Id>,
    pub message: String,
}

pub mod rule {
    pub const HEADER: &str = "header";
    pub const ITEM_SYNTAX: &str = "item-syntax";
    pub const ITEM_PATH: &str = "item-path";
    pub const DUPLICATE_ID: &str = "duplicate-id";
    pub const UNKNOWN_ANCHOR: &str = "unknown-anchor";
    pub const UNKNOWN_TRAILER: &str = "unknown-trailer";
    pub const SCAN_WARNING: &str = "scan-warning";
}

/// Runs every check. `items` is `None` when there is no items directory, in
/// which case every anchor is reported. Problems are sorted by path and
/// position.
pub fn lint(items: Option<&Items>, anchors: &[Anchor]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut open: HashSet<&Id> = HashSet::new();

    if let Some(items) = items {
        let readme = format!("{FILE_NAME}/{README_NAME}");
        let mut report_readme = |rule: &'static str, message: String| {
            problems.push(Problem {
                path: readme.clone(),
                line: 1,
                column: 1,
                rule,
                id: None,
                message,
            });
        };

        match items.header() {
            Header::Current => {}
            Header::Missing => {
                report_readme(rule::HEADER, format!("missing version header \"{HEADER}\""))
            }
            Header::Unsupported(version) => report_readme(
                rule::HEADER,
                format!("unsupported version {version:?}, this tonka reads version {VERSION}"),
            ),
        }

        for (file, reason) in items.invalid_files() {
            problems.push(Problem {
                path: format!("{FILE_NAME}/{file}"),
                line: 1,
                column: 1,
                rule: rule::ITEM_SYNTAX,
                id: None,
                message: format!("cannot parse item: {reason}"),
            });
        }

        let mut first_file: HashMap<&Id, &str> = HashMap::new();
        for (file, item) in items.items() {
            if file != item.id.as_str() {
                problems.push(Problem {
                    path: format!("{FILE_NAME}/{file}"),
                    line: 1,
                    column: 1,
                    rule: rule::ITEM_PATH,
                    id: Some(item.id.clone()),
                    message: format!("file name {file:?} does not match id {}", item.id),
                });
            }
            match first_file.get(&item.id) {
                Some(first) => problems.push(Problem {
                    path: format!("{FILE_NAME}/{file}"),
                    line: 1,
                    column: 1,
                    rule: rule::DUPLICATE_ID,
                    id: Some(item.id.clone()),
                    message: format!("duplicate id {} (also in {FILE_NAME}/{first})", item.id),
                }),
                None => {
                    first_file.insert(&item.id, file);
                }
            }
            open.insert(&item.id);
        }
    }

    for anchor in anchors {
        if !open.contains(&anchor.id) {
            problems.push(Problem {
                path: anchor.path.clone(),
                line: anchor.line,
                column: anchor.column,
                rule: rule::UNKNOWN_ANCHOR,
                id: Some(anchor.id.clone()),
                message: format!("anchor {} points to no open item in {FILE_NAME}", anchor.id),
            });
        }
    }

    problems.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    problems
}

/// Reports `Work:` trailers whose value is not an ID that ever existed.
/// `known` holds every open ID and every ID found in the items directory
/// history. Problems keep the order of `commits`.
pub fn lint_trailers(commits: &[Commit], known: &HashSet<Id>) -> Vec<Problem> {
    let mut problems = Vec::new();
    for commit in commits {
        for value in &commit.work {
            let id = Id::parse(value);
            let message = match &id {
                Some(id) if known.contains(id) => continue,
                Some(id) => format!("Work: trailer points to {id}, which was never an item"),
                None => format!("Work: trailer {value:?} is not an item id"),
            };
            problems.push(Problem {
                path: commit.hash.clone(),
                line: 0,
                column: 0,
                rule: rule::UNKNOWN_TRAILER,
                id,
                message,
            });
        }
    }
    problems
}

/// Keeps only problems on changed lines, for `lint --changed`. Problems in
/// commit messages and the scan are kept as they are. An anchor is kept when
/// its line changed, or when its item file was open at the base and is gone
/// now: that is the change that orphans it.
pub fn only_changed(
    problems: Vec<Problem>,
    changed: &ChangedLines,
    base_open: &HashSet<Id>,
    current_open: &HashSet<Id>,
) -> Vec<Problem> {
    problems
        .into_iter()
        .filter(|problem| {
            problem.line == 0
                || changed.contains(&problem.path, problem.line)
                || changed.is_removed(&problem.path)
                || (problem.rule == rule::UNKNOWN_ANCHOR
                    && problem
                        .id
                        .as_ref()
                        .is_some_and(|id| base_open.contains(id) && !current_open.contains(id)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{InvalidFile, StoredItem, parse_item_line};

    fn id(s: &str) -> Id {
        Id::parse(s).unwrap()
    }

    fn items(header: Header, lines: &[&str]) -> Items {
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
        Items::from_parts(header, items, Vec::new())
    }

    fn anchor(path: &str, line: u64, id: &str) -> Anchor {
        Anchor {
            path: path.into(),
            line,
            column: 4,
            kind: "TODO".into(),
            id: Id::parse(id).unwrap(),
            text: String::new(),
        }
    }

    fn summary(problems: &[Problem]) -> Vec<String> {
        problems
            .iter()
            .map(|p| {
                format!(
                    "{}:{}:{} {} {}",
                    p.path, p.line, p.column, p.rule, p.message
                )
            })
            .collect()
    }

    #[test]
    fn reports_unknown_trailers() {
        let commit = |hash: &str, work: &[&str]| Commit {
            hash: hash.into(),
            subject: String::new(),
            work: work.iter().map(|w| w.to_string()).collect(),
        };
        let known = HashSet::from([id("auth-7f3k")]);
        let commits = [
            commit("c2", &["auth-7f3k", "gone-1234"]),
            commit("c1", &["see ticket"]),
        ];
        assert_eq!(
            summary(&lint_trailers(&commits, &known)),
            [
                "c2:0:0 unknown-trailer Work: trailer points to gone-1234, which was never an item",
                "c1:0:0 unknown-trailer Work: trailer \"see ticket\" is not an item id",
            ]
        );
    }

    #[test]
    fn keeps_only_changed_problems() {
        let items = items(Header::Current, &["bill-2m9q  B"]);
        let anchors = [
            anchor("a.ts", 1, "gone-1234"),
            anchor("a.ts", 5, "gone-1234"),
        ];
        let problems = lint(Some(&items), &anchors);
        assert_eq!(problems.len(), 2);

        let diff = "+++ b/a.ts\n@@ -5 +5 @@\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert_eq!(
            summary(&only_changed(
                problems.clone(),
                &changed,
                &HashSet::new(),
                &HashSet::new()
            )),
            ["a.ts:5:4 unknown-anchor anchor gone-1234 points to no open item in TONKA"]
        );

        // Deleting the item file orphans an anchor on an unchanged line.
        let diff = "";
        let changed = ChangedLines::from_diff(diff, []);
        let base = HashSet::from([id("gone-1234")]);
        assert_eq!(
            only_changed(problems, &changed, &base, &HashSet::new()).len(),
            2
        );
    }

    #[test]
    fn keeps_changed_item_file_problems() {
        let items = Items::from_parts(
            Header::Missing,
            Vec::new(),
            vec![InvalidFile {
                file: "auth-7f3k".into(),
                reason: "the item file is empty".into(),
            }],
        );
        let problems = lint(Some(&items), &[]);
        let diff = "+++ b/TONKA/auth-7f3k\n@@ -0,0 +1 @@\n+broken\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert_eq!(
            summary(&only_changed(
                problems,
                &changed,
                &HashSet::new(),
                &HashSet::new()
            )),
            ["TONKA/auth-7f3k:1:1 item-syntax cannot parse item: the item file is empty"]
        );
    }

    #[test]
    fn keeps_deleted_readme_problem() {
        let items = items(Header::Missing, &["auth-7f3k  A"]);
        let problems = lint(Some(&items), &[]);
        let diff = "diff --git a/TONKA/README b/TONKA/README\n\
                    deleted file mode 100644\n\
                    --- a/TONKA/README\n\
                    +++ /dev/null\n\
                    @@ -1 +0,0 @@\n\
                    -# tonka 2\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert_eq!(
            summary(&only_changed(
                problems,
                &changed,
                &HashSet::new(),
                &HashSet::new()
            )),
            ["TONKA/README:1:1 header missing version header \"# tonka 2\""]
        );
    }

    #[test]
    fn clean_repo_has_no_problems() {
        let items = items(Header::Current, &["auth-7f3k  A", "bill-2m9q  B"]);
        let anchors = [anchor("a.ts", 3, "auth-7f3k")];
        assert!(lint(Some(&items), &anchors).is_empty());
        assert!(lint(None, &[]).is_empty());
    }

    #[test]
    fn reports_every_kind_of_problem() {
        let mut items = items(
            Header::Unsupported("9".into()),
            &["bill-2m9q  B", "auth-7f3k  A"],
        );
        items = Items::from_parts(
            Header::Unsupported("9".into()),
            items
                .stored()
                .cloned()
                .chain([StoredItem {
                    file: "other".into(),
                    item: parse_item_line("auth-7f3k  Again").unwrap(),
                }])
                .collect(),
            vec![InvalidFile {
                file: "broken".into(),
                reason: "invalid id \"broken\"".into(),
            }],
        );
        let anchors = [
            anchor("src/a.ts", 3, "gone-1234"),
            anchor("src/a.ts", 9, "bill-2m9q"),
        ];
        assert_eq!(
            summary(&lint(Some(&items), &anchors)),
            [
                "TONKA/README:1:1 header unsupported version \"9\", this tonka reads version 2",
                "TONKA/broken:1:1 item-syntax cannot parse item: invalid id \"broken\"",
                "TONKA/other:1:1 item-path file name \"other\" does not match id auth-7f3k",
                "TONKA/other:1:1 duplicate-id duplicate id auth-7f3k (also in TONKA/auth-7f3k)",
                "src/a.ts:3:4 unknown-anchor anchor gone-1234 points to no open item in TONKA",
            ]
        );
    }

    #[test]
    fn missing_header_and_missing_file() {
        let items = items(Header::Missing, &["auth-7f3k  A"]);
        assert_eq!(
            summary(&lint(Some(&items), &[])),
            ["TONKA/README:1:1 header missing version header \"# tonka 2\""]
        );
        let anchors = [anchor("a.ts", 1, "auth-7f3k")];
        assert_eq!(lint(None, &anchors).len(), 1);
    }
}

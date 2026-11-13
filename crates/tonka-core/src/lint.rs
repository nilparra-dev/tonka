//! `tonka lint`: checks that anchors, the items file and its format agree.

use std::collections::{HashMap, HashSet};

use crate::changes::ChangedLines;
use crate::git::Commit;
use crate::id::Id;
use crate::items::{FILE_NAME, HEADER, Header, ItemsFile, VERSION};
use crate::scan::Anchor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Path relative to the repo root, with `/` separators. For problems in
    /// a commit message, the abbreviated commit hash.
    pub path: String,
    /// 1-based line, or 0 for problems in a commit message.
    pub line: u64,
    /// 1-based column, or 0 for problems in a commit message.
    pub column: u64,
    /// Stable name of the check, for `--json` output.
    pub rule: &'static str,
    pub message: String,
}

pub mod rule {
    pub const HEADER: &str = "header";
    pub const ITEM_SYNTAX: &str = "item-syntax";
    pub const DUPLICATE_ID: &str = "duplicate-id";
    pub const ITEM_ORDER: &str = "item-order";
    pub const UNKNOWN_ANCHOR: &str = "unknown-anchor";
    pub const UNKNOWN_TRAILER: &str = "unknown-trailer";
}

/// Runs every check. `items` is `None` when there is no items file, in which
/// case every anchor is reported. Problems are sorted by path and position.
pub fn lint(items: Option<&ItemsFile>, anchors: &[Anchor]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut open: HashSet<&Id> = HashSet::new();

    if let Some(file) = items {
        let mut report = |line: usize, rule: &'static str, message: String| {
            problems.push(Problem {
                path: FILE_NAME.to_owned(),
                line: line as u64,
                column: 1,
                rule,
                message,
            });
        };

        match file.header() {
            Header::Current => {}
            Header::Missing => report(
                1,
                rule::HEADER,
                format!("missing version header \"{HEADER}\""),
            ),
            Header::Unsupported(version) => report(
                1,
                rule::HEADER,
                format!("unsupported version {version:?}, this tonka reads version {VERSION}"),
            ),
        }

        for (line, reason) in file.invalid_lines() {
            report(
                line,
                rule::ITEM_SYNTAX,
                format!("cannot parse item: {reason}"),
            );
        }

        let mut first_line: HashMap<&Id, usize> = HashMap::new();
        let mut highest: Option<&Id> = None;
        for (line, item) in file.items() {
            match first_line.get(&item.id) {
                Some(first) => report(
                    line,
                    rule::DUPLICATE_ID,
                    format!("duplicate id {} (first on line {first})", item.id),
                ),
                None => {
                    first_line.insert(&item.id, line);
                }
            }
            match highest {
                Some(previous) if item.id < *previous => report(
                    line,
                    rule::ITEM_ORDER,
                    format!("{} is out of order, items must be sorted by id", item.id),
                ),
                _ => highest = Some(&item.id),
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
                message: format!("anchor {} points to no open item in {FILE_NAME}", anchor.id),
            });
        }
    }

    problems.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    problems
}

/// Reports `Work:` trailers whose value is not an ID that ever existed.
/// `known` holds every open ID and every ID found in the items file history.
/// Problems keep the order of `commits`.
pub fn lint_trailers(commits: &[Commit], known: &HashSet<Id>) -> Vec<Problem> {
    let mut problems = Vec::new();
    for commit in commits {
        for value in &commit.work {
            let message = match Id::parse(value) {
                Some(id) if known.contains(&id) => continue,
                Some(id) => format!("Work: trailer points to {id}, which was never an item"),
                None => format!("Work: trailer {value:?} is not an item id"),
            };
            problems.push(Problem {
                path: commit.hash.clone(),
                line: 0,
                column: 0,
                rule: rule::UNKNOWN_TRAILER,
                message,
            });
        }
    }
    problems
}

/// Keeps only problems on changed lines, for `lint --changed`. Problems in
/// the items file are kept whenever the file changed at all, since one new
/// line can make an old one a duplicate or out of order. Problems in commit
/// messages are kept as they are; the caller only checks the commits that
/// are new.
pub fn only_changed(problems: Vec<Problem>, changed: &ChangedLines) -> Vec<Problem> {
    problems
        .into_iter()
        .filter(|p| {
            p.line == 0
                || (p.path == FILE_NAME && changed.touches(FILE_NAME))
                || changed.contains(&p.path, p.line)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_unknown_trailers() {
        let commit = |hash: &str, work: &[&str]| Commit {
            hash: hash.into(),
            subject: String::new(),
            work: work.iter().map(|w| w.to_string()).collect(),
        };
        let known = HashSet::from([Id::parse("auth-7f3k").unwrap()]);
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
        let items = ItemsFile::parse("# tonka 1\nbill-2m9q  B\nauth-7f3k  A\n");
        let anchors = [
            anchor("a.ts", 1, "gone-1234"),
            anchor("a.ts", 5, "gone-1234"),
        ];
        let problems = lint(Some(&items), &anchors);
        assert_eq!(problems.len(), 3);

        let diff = "+++ b/a.ts\n@@ -5 +5 @@\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert_eq!(
            summary(&only_changed(problems.clone(), &changed)),
            ["a.ts:5:4 unknown-anchor anchor gone-1234 points to no open item in TONKA"]
        );

        let diff = "+++ b/TONKA\n@@ -1,0 +2 @@\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert_eq!(only_changed(problems, &changed).len(), 1);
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
    fn clean_repo_has_no_problems() {
        let items = ItemsFile::parse("# tonka 1\nauth-7f3k  A\nbill-2m9q  B\n");
        let anchors = [anchor("a.ts", 3, "auth-7f3k")];
        assert!(lint(Some(&items), &anchors).is_empty());
        assert!(lint(None, &[]).is_empty());
    }

    #[test]
    fn reports_every_kind_of_problem() {
        let items = ItemsFile::parse(
            "# tonka 9\nbill-2m9q  B\nauth-7f3k  A\nauth-7f3k  Again\nbroken line\nbill-zzzz  C\n",
        );
        let anchors = [
            anchor("src/a.ts", 3, "gone-1234"),
            anchor("src/a.ts", 9, "bill-2m9q"),
        ];
        assert_eq!(
            summary(&lint(Some(&items), &anchors)),
            [
                "TONKA:1:1 header unsupported version \"9\", this tonka reads version 1",
                "TONKA:3:1 item-order auth-7f3k is out of order, items must be sorted by id",
                "TONKA:4:1 duplicate-id duplicate id auth-7f3k (first on line 3)",
                "TONKA:4:1 item-order auth-7f3k is out of order, items must be sorted by id",
                "TONKA:5:1 item-syntax cannot parse item: invalid id \"broken\"",
                "src/a.ts:3:4 unknown-anchor anchor gone-1234 points to no open item in TONKA",
            ]
        );
    }

    #[test]
    fn missing_header_and_missing_file() {
        let items = ItemsFile::parse("auth-7f3k  A\n");
        assert_eq!(
            summary(&lint(Some(&items), &[])),
            ["TONKA:1:1 header missing version header \"# tonka 1\""]
        );
        let anchors = [anchor("a.ts", 1, "auth-7f3k")];
        assert_eq!(lint(None, &anchors).len(), 1);
    }
}

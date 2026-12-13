//! `tonka review`: what a branch changes relative to its base.
//!
//! One items-history read, one scan of the changed paths and one log for the
//! commit range. Everything else is assembled from those three answers.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::Result;
use crate::changes::{self, ChangedLines};
use crate::check;
use crate::git::{Commit, Git};
use crate::history::{ItemsHistory, States};
use crate::id::Id;
use crate::items::{FILE_NAME, Item, Items};
use crate::scan::{self, Anchor};
use crate::show::Status;
use crate::workspace::Workspace;

/// What to review. `base` defaults to the same ref as `lint --changed`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    pub base: Option<&'a str>,
    /// Use HEAD instead of the working tree for the new side of the diff.
    pub committed: bool,
}

#[derive(Clone, Debug)]
pub struct Report {
    /// The base as passed or resolved.
    pub base: String,
    /// Full hash of the merge base with `base`.
    pub merge_base: String,
    /// Every commit in `merge_base..HEAD`, newest first.
    pub commits: Vec<Commit>,
    /// The items the branch touches, sorted by ID.
    pub items: Vec<ItemReview>,
    /// Commits with no valid `Work:` ID, newest first.
    pub unlinked: Vec<Commit>,
    /// Files the scan could not read. The CLI prints them to stderr.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ItemReview {
    pub id: Id,
    pub status: Status,
    /// `None` for unknown items.
    pub item: Option<Item>,
    /// `None` when the item's `TONKA/<id>` file did not change.
    pub change: Option<ItemChange>,
    /// Anchors on changed lines, sorted by path, line and column.
    pub added: Vec<Anchor>,
    /// Anchors the diff removed, with their base positions, sorted the same.
    pub removed: Vec<Anchor>,
    /// Commits whose valid `Work:` trailer names this item, newest first.
    pub commits: Vec<Commit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemChange {
    Added,
    Edited,
    Removed,
}

impl ItemChange {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemChange::Added => "added",
            ItemChange::Edited => "edited",
            ItemChange::Removed => "removed",
        }
    }

    /// Which change wins when one ID is reached through several paths.
    fn rank(self) -> u8 {
        match self {
            ItemChange::Edited => 0,
            ItemChange::Removed => 1,
            ItemChange::Added => 2,
        }
    }
}

/// Returns closures a squash would lose, sorted by ID.
pub fn squash_items(git: &dyn Git, base: Option<&str>) -> Result<Vec<Item>> {
    let base = check::with_shallow_hint(git, changes::resolve_base(git, base))?;
    let merge_base = check::with_shallow_hint(git, changes::merge_base(git, &base))?;
    let commits: HashSet<_> = git
        .log(Some(&format!("{merge_base}..HEAD")), None)?
        .into_iter()
        .map(|commit| commit.hash)
        .collect();
    if commits.is_empty() {
        return Ok(Vec::new());
    }

    // HEAD keeps open items. A deletion relative to the merge base survives
    // in the squash diff itself.
    let excluded = git
        .tree_paths(&merge_base, FILE_NAME)?
        .into_iter()
        .chain(git.tree_paths("HEAD", FILE_NAME)?)
        .filter_map(|path| crate::items::item_id_from_path(&path))
        .collect();
    Ok(ItemsHistory::read(git, None)?
        .closed_items(&excluded)
        .into_iter()
        .filter(|closed| commits.contains(&closed.hash))
        .map(|closed| closed.item)
        .collect())
}

/// Reviews the current branch against `options.base`.
pub fn build(workspace: &Workspace, git: &dyn Git, options: Options<'_>) -> Result<Report> {
    let base = check::with_shallow_hint(git, changes::resolve_base(git, options.base))?;
    let (merge_base, changed, items, scan) = if options.committed {
        let (merge_base, dir, changed) =
            check::with_shallow_hint(git, changes::committed_since(git, &base))?;
        let committed = Workspace::new(dir.path());
        let scan = scan::scan_snapshot(dir.path(), &changed.paths());
        (merge_base, changed, committed.load_items()?, scan)
    } else {
        let (merge_base, changed) =
            check::with_shallow_hint(git, changes::changed_since(git, &base, workspace.root()))?;
        let scan = workspace.scan_paths(&changed.paths());
        (merge_base, changed, workspace.query_items(git)?, scan)
    };
    let history = ItemsHistory::read(git, None)?;
    let states = States::from_history(items.as_ref(), &history);
    // Removed anchors only count for items that exist or existed. The history
    // read above already knows every ID that was ever added.
    let mut known = history.ever_added();
    known.extend(
        items
            .iter()
            .flat_map(|items| items.items())
            .map(|(_, item)| item.id.clone()),
    );

    // One log for the range. Item blocks index it instead of asking git again.
    let commits = git.log(Some(&format!("{merge_base}..HEAD")), None)?;

    // Only the changed paths are walked, then only anchors on changed lines.
    let added: Vec<Anchor> = scan
        .anchors
        .iter()
        .filter(|anchor| changed.contains(&anchor.path, anchor.line))
        .cloned()
        .collect();
    // A removed line only counts when the scanner would read that file: the
    // same ignore rules must apply to both sides of the diff. A deleted file
    // has no working copy left to walk, and removing its anchors is a change
    // worth reporting.
    let tracked: HashSet<&str> = scan.files.iter().map(String::as_str).collect();
    let removed: Vec<Anchor> = removed_anchors(changed.removed())
        .into_iter()
        .filter(|anchor| changed.is_removed(&anchor.path) || tracked.contains(anchor.path.as_str()))
        .collect();

    let changes = item_changes(&changed, items.as_ref());
    let items = assemble(&states, &known, &commits, changes, &added, &removed);
    let unlinked = commits
        .iter()
        .filter(|commit| !has_valid_work(commit))
        .cloned()
        .collect();

    Ok(Report {
        base,
        merge_base,
        commits,
        items,
        unlinked,
        warnings: scan.warnings,
    })
}

/// The anchors on the lines `diff` removed, with their base line numbers.
fn removed_anchors(removed: &[changes::RemovedLine]) -> Vec<Anchor> {
    let mut anchors: Vec<Anchor> = removed
        .iter()
        .flat_map(|line| scan::anchors_in_line(&line.path, line.line, &line.text))
        .collect();
    anchors.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    anchors
}

/// The items whose `TONKA/<id>` file the diff added, removed or edited. An
/// invalid or empty item file has no ID to report, so it is skipped; `lint`
/// points at it instead.
fn item_changes(changed: &ChangedLines, items: Option<&Items>) -> BTreeMap<Id, ItemChange> {
    let current: HashMap<&str, Id> = items
        .into_iter()
        .flat_map(|items| items.stored())
        .map(|stored| (stored.file.as_str(), stored.item.id.clone()))
        .collect();
    let mut changes = BTreeMap::new();

    for path in changed.added_item_paths() {
        if let Some(id) = current.get(item_file(path)) {
            record_change(&mut changes, id.clone(), ItemChange::Added);
        }
    }
    for path in changed.removed_item_paths() {
        if let Some(id) = changed.old_item_id(path) {
            record_change(&mut changes, id.clone(), ItemChange::Removed);
        }
    }
    // A file can hold a different ID than it did at the base, so both the
    // current and the old ID changed. The file name alone proves nothing.
    for path in changed.edited_item_paths() {
        if let Some(id) = current.get(item_file(path)) {
            record_change(&mut changes, id.clone(), ItemChange::Edited);
        }
        if let Some(old) = changed.old_item_id(path)
            && current.get(item_file(path)) != Some(old)
        {
            record_change(&mut changes, old.clone(), ItemChange::Edited);
        }
    }
    changes
}

/// The file name of a top-level `TONKA/<id>` path.
fn item_file(path: &str) -> &str {
    path.strip_prefix(FILE_NAME)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(path)
}

fn record_change(changes: &mut BTreeMap<Id, ItemChange>, id: Id, change: ItemChange) {
    match changes.get(&id) {
        Some(existing) if existing.rank() >= change.rank() => {}
        _ => {
            changes.insert(id, change);
        }
    }
}

/// Builds one block per affected item, sorted by ID. Removed anchors only
/// count for IDs that are open now or that the items history recorded: a
/// removed example in a doc points at no item and is not a finding.
fn assemble(
    states: &States<'_>,
    known: &HashSet<Id>,
    commits: &[Commit],
    changes: BTreeMap<Id, ItemChange>,
    added: &[Anchor],
    removed: &[Anchor],
) -> Vec<ItemReview> {
    let mut reviews: BTreeMap<Id, ItemReview> = BTreeMap::new();

    for (id, change) in changes {
        review_entry(&mut reviews, &id, states).change = Some(change);
    }
    for anchor in added {
        review_entry(&mut reviews, &anchor.id, states)
            .added
            .push(anchor.clone());
    }
    for anchor in removed {
        if known.contains(&anchor.id) {
            review_entry(&mut reviews, &anchor.id, states)
                .removed
                .push(anchor.clone());
        }
    }
    for commit in commits {
        // A commit with two Work lines links both items; a repeated line
        // still links one.
        let ids: BTreeSet<Id> = commit.work_ids().collect();
        for id in ids {
            review_entry(&mut reviews, &id, states)
                .commits
                .push(commit.clone());
        }
    }
    reviews.into_values().collect()
}

fn review_entry<'a>(
    reviews: &'a mut BTreeMap<Id, ItemReview>,
    id: &Id,
    states: &States<'_>,
) -> &'a mut ItemReview {
    reviews.entry(id.clone()).or_insert_with(|| {
        let (status, item) = states.resolve(id);
        ItemReview {
            id: id.clone(),
            status,
            item,
            change: None,
            added: Vec::new(),
            removed: Vec::new(),
            commits: Vec::new(),
        }
    })
}

fn has_valid_work(commit: &Commit) -> bool {
    commit.work_ids().next().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeGit;
    use crate::items::{Header, StoredItem, parse_item_line};

    fn id(text: &str) -> Id {
        Id::parse(text).unwrap()
    }

    fn commit(hash: &str, work: &[&str]) -> Commit {
        Commit {
            hash: hash.into(),
            subject: format!("subject {hash}"),
            work: work.iter().map(|w| w.to_string()).collect(),
        }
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

    fn anchor(path: &str, line: u64, id_text: &str, text: &str) -> Anchor {
        Anchor {
            path: path.into(),
            line,
            column: 4,
            kind: "TODO".into(),
            id: id(id_text),
            text: text.into(),
        }
    }

    /// Builds an anchor line without writing the literal marker followed by an
    /// ID in this source, so the repository's own scanner does not treat the
    /// test fixture as work.
    fn marker(kind: &str, id_text: &str, text: &str) -> String {
        format!("{kind}({id_text}){text}")
    }

    #[test]
    fn removed_lines_keep_base_positions() {
        let diff = "\
diff --git a/src/a.ts b/src/a.ts
index 1..2 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -3 +3 @@ fn x
-old
+new
@@ -10,2 +10,0 @@
-gone one
-gone two
diff --git a/src/b.ts b/src/b.ts
--- a/src/b.ts
+++ b/src/b.ts
@@ -1,0 +2 @@
+added
";
        let rows: Vec<_> = changes::removed_lines(diff)
            .into_iter()
            .map(|line| (line.path, line.line, line.text))
            .collect();
        assert_eq!(
            rows,
            [
                ("src/a.ts".to_owned(), 3, "old".to_owned()),
                ("src/a.ts".to_owned(), 10, "gone one".to_owned()),
                ("src/a.ts".to_owned(), 11, "gone two".to_owned()),
            ]
        );
    }

    #[test]
    fn removed_lines_do_not_mistake_content_for_a_header() {
        let diff = "\
diff --git a/notes.md b/notes.md
--- a/notes.md
+++ b/notes.md
@@ -1,2 +1,2 @@
--- old rule
+++ new rule
 keep
";
        let rows: Vec<_> = changes::removed_lines(diff)
            .into_iter()
            .map(|line| (line.path, line.line, line.text))
            .collect();
        assert_eq!(rows, [("notes.md".to_owned(), 1, "-- old rule".to_owned())]);
    }

    #[test]
    fn removed_lines_read_a_deleted_file() {
        let diff = "\
diff --git a/TONKA/bill-2m9q b/TONKA/bill-2m9q
deleted file mode 100644
--- a/TONKA/bill-2m9q
+++ /dev/null
@@ -1 +0,0 @@
-bill-2m9q  PDF invoices
";
        assert_eq!(
            changes::removed_lines(diff),
            [changes::RemovedLine {
                path: "TONKA/bill-2m9q".into(),
                line: 1,
                text: "bill-2m9q  PDF invoices".into(),
            }]
        );
    }

    #[test]
    fn removed_lines_keep_paths_with_spaces() {
        let diff = "diff --git a/docs/old plan.md b/docs/old plan.md\n\
                    --- a/docs/old plan.md\t\n\
                    +++ b/docs/old plan.md\n\
                    @@ -1 +1 @@\n\
                    -old\n\
                    +new\n";
        assert_eq!(changes::removed_lines(diff)[0].path, "docs/old plan.md");
    }

    #[test]
    fn anchors_in_line_match_the_scanner() {
        let line = format!(
            "let x = 1; // {}: validate",
            marker("TODO", "auth-7f3k", "")
        );
        let anchors = scan::anchors_in_line("src/auth.ts", 42, &line);
        assert_eq!(anchors.len(), 1);
        assert_eq!(anchors[0].path, "src/auth.ts");
        assert_eq!(anchors[0].line, 42);
        assert_eq!(anchors[0].column, 15);
        assert_eq!(anchors[0].kind, "TODO");
        assert_eq!(anchors[0].id, id("auth-7f3k"));
        assert_eq!(anchors[0].text, "validate");
    }

    #[test]
    fn anchors_in_line_split_text_and_strip_closers() {
        let line = format!(
            "/* {}: first {} second */",
            marker("TODO", "auth-7f3k", ""),
            marker("FIXME", "bill-2m9q", "")
        );
        let anchors = scan::anchors_in_line("a.ts", 1, &line);
        assert_eq!(anchors.len(), 2);
        assert_eq!(anchors[0].text, "first");
        assert_eq!(anchors[1].text, "second");
        let bare = marker("TODO", "auth-7f3k", "");
        assert_eq!(scan::anchors_in_line("a.ts", 1, &bare)[0].text, "");
    }

    #[test]
    fn anchors_in_line_count_characters_and_ignore_lookalikes() {
        let line = format!("é {}", marker("TODO", "auth-7f3k", ""));
        let anchors = scan::anchors_in_line("a.ts", 1, &line);
        assert_eq!(anchors[0].column, 3);
        let lookalike = format!("{}({})", "TODO", "auth-7f3i");
        assert!(scan::anchors_in_line("a.ts", 1, &lookalike).is_empty());
        let valid = marker("TODO", "auth-7f3k", "");
        assert_eq!(scan::anchors_in_line("a.ts", 1, &valid).len(), 1);
    }

    #[test]
    fn classifies_item_file_changes() {
        let diff = "\
diff --git a/TONKA/auth-7f3k b/TONKA/auth-7f3k
new file mode 100644
--- /dev/null
+++ b/TONKA/auth-7f3k
@@ -0,0 +1 @@
+auth-7f3k  Passkey login
diff --git a/TONKA/bill-2m9q b/TONKA/bill-2m9q
deleted file mode 100644
--- a/TONKA/bill-2m9q
+++ /dev/null
@@ -1 +0,0 @@
-bill-2m9q  PDF invoices
diff --git a/TONKA/web-0000 b/TONKA/web-0000
--- a/TONKA/web-0000
+++ b/TONKA/web-0000
@@ -1 +1 @@
-web-0000  Old
+web-0000  New
diff --git a/TONKA/README b/TONKA/README
--- a/TONKA/README
+++ b/TONKA/README
@@ -1 +1 @@
-old
+new
";
        let changed = ChangedLines::from_diff(diff, ["TONKA/extra-0000".to_owned()]);
        let items = items(&[
            "auth-7f3k  Passkey login",
            "web-0000  New",
            "extra-0000  Extra",
        ]);
        let changes = item_changes(&changed, Some(&items));
        let summary: Vec<_> = changes
            .iter()
            .map(|(id, change)| (id.as_str(), change.as_str()))
            .collect();
        assert_eq!(
            summary,
            [
                ("auth-7f3k", "added"),
                ("bill-2m9q", "removed"),
                ("extra-0000", "added"),
                ("web-0000", "edited"),
            ]
        );
    }

    #[test]
    fn skips_item_files_that_do_not_parse() {
        let diff = "\
diff --git a/TONKA/empty-0000 b/TONKA/empty-0000
new file mode 100644
index 0000000..e69de29
diff --git a/TONKA/gone-0000 b/TONKA/gone-0000
deleted file mode 100644
--- a/TONKA/gone-0000
+++ /dev/null
@@ -1 +0,0 @@
-not an item line
";
        let changed = ChangedLines::from_diff(diff, []);
        assert!(item_changes(&changed, Some(&items(&[]))).is_empty());
    }

    #[test]
    fn a_changed_file_reports_both_ids_it_held() {
        let diff = "\
diff --git a/TONKA/auth-7f3k b/TONKA/auth-7f3k
--- a/TONKA/auth-7f3k
+++ b/TONKA/auth-7f3k
@@ -1 +1 @@
-bill-2m9q  PDF invoices
+auth-7f3k  Passkey login
";
        let changed = ChangedLines::from_diff(diff, []);
        let changes = item_changes(&changed, Some(&items(&["auth-7f3k  Passkey login"])));
        assert_eq!(
            changes
                .iter()
                .map(|(id, change)| (id.as_str(), change.as_str()))
                .collect::<Vec<_>>(),
            [("auth-7f3k", "edited"), ("bill-2m9q", "edited")]
        );
    }

    #[test]
    fn assembles_status_change_anchors_and_commits() {
        let items = items(&["auth-7f3k  Passkey login"]);
        let history = ItemsHistory::from_changes(vec![crate::git::FileChange {
            path: "TONKA/bill-2m9q".into(),
            removed: vec!["bill-2m9q  PDF invoices".into()],
            ..Default::default()
        }]);
        let known = HashSet::from([id("auth-7f3k"), id("bill-2m9q")]);
        let commits = [
            commit("c3", &["web-0000"]),
            commit("c2", &["auth-7f3k"]),
            commit("c1", &["bill-2m9q", "auth-7f3k"]),
            commit("c0", &["see ticket"]),
        ];
        let changes = BTreeMap::from([(id("auth-7f3k"), ItemChange::Edited)]);
        let added = [anchor("src/auth.ts", 42, "auth-7f3k", "validate")];
        let removed = [
            anchor("src/auth.ts", 38, "auth-7f3k", "old"),
            anchor("src/pdf.ts", 10, "bill-2m9q", "render totals"),
            // No item exists or existed with this ID: an example in a doc.
            anchor("docs/guide.md", 3, "demo-0000", "example"),
        ];
        let reviews = assemble(
            &States::from_history(Some(&items), &history),
            &known,
            &commits,
            changes,
            &added,
            &removed,
        );
        let summary: Vec<_> = reviews
            .iter()
            .map(|review| {
                (
                    review.id.as_str(),
                    review.status.as_str(),
                    review.item.as_ref().map(|item| item.title.as_str()),
                    review.change.map(ItemChange::as_str),
                    review.added.len(),
                    review.removed.len(),
                    review
                        .commits
                        .iter()
                        .map(|commit| commit.hash.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "auth-7f3k",
                    "open",
                    Some("Passkey login"),
                    Some("edited"),
                    1,
                    1,
                    vec!["c2", "c1"],
                ),
                (
                    "bill-2m9q",
                    "done",
                    Some("PDF invoices"),
                    None,
                    0,
                    1,
                    vec!["c1"],
                ),
                ("web-0000", "unknown", None, None, 0, 0, vec!["c3"]),
            ]
        );
    }

    #[test]
    fn a_commit_with_two_work_lines_links_both_items() {
        let commits = [commit("c1", &["auth-7f3k", "bill-2m9q"])];
        let reviews = assemble(
            &States::default(),
            &HashSet::new(),
            &commits,
            BTreeMap::new(),
            &[],
            &[],
        );
        assert_eq!(
            reviews
                .iter()
                .map(|review| (review.id.as_str(), review.commits.len()))
                .collect::<Vec<_>>(),
            [("auth-7f3k", 1), ("bill-2m9q", 1)]
        );
    }

    #[test]
    fn only_a_valid_work_id_links_a_commit() {
        assert!(has_valid_work(&commit("c", &["auth-7f3k"])));
        assert!(!has_valid_work(&commit("c", &[])));
        assert!(!has_valid_work(&commit("c", &["not-an-id"])));
        assert!(!has_valid_work(&commit("c", &["see ticket"])));
    }

    #[test]
    fn build_reads_the_diff_the_scan_and_one_log() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("TONKA")).unwrap();
        std::fs::write(root.join("TONKA/README"), "# tonka 2\n").unwrap();
        std::fs::write(root.join("TONKA/auth-7f3k"), "auth-7f3k  Passkey login\n").unwrap();
        std::fs::write(root.join("TONKA/bill-2m9q"), "bill-2m9q  PDF invoices\n").unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("src/auth.ts"),
            format!(
                "// {}: new\n// {}: old\n",
                marker("TODO", "auth-7f3k", ""),
                marker("TODO", "bill-2m9q", "")
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("src/new.ts"),
            format!("// {}: later\n", marker("TODO", "web-0000", "")),
        )
        .unwrap();

        let diff = format!(
            "\
diff --git a/TONKA/bill-2m9q b/TONKA/bill-2m9q
--- a/TONKA/bill-2m9q
+++ b/TONKA/bill-2m9q
@@ -1 +1 @@
-bill-2m9q  PDF invoice
+bill-2m9q  PDF invoices
diff --git a/src/auth.ts b/src/auth.ts
--- a/src/auth.ts
+++ b/src/auth.ts
@@ -1 +1 @@
-// {}: old
+// {}: new
",
            marker("TODO", "bill-2m9q", ""),
            marker("TODO", "auth-7f3k", "")
        );
        let git = FakeGit {
            revs: HashSet::from(["main".to_owned()]),
            merge_base: Some("c53e4a5f00d".to_owned()),
            diff: diff.to_owned(),
            untracked: vec!["src/new.ts".to_owned()],
            commits: vec![commit("02a21bd", &["auth-7f3k"])],
            ..FakeGit::default()
        };

        let report = build(
            &Workspace::new(root),
            &git,
            Options {
                base: Some("main"),
                ..Options::default()
            },
        )
        .unwrap();

        assert_eq!(report.base, "main");
        assert_eq!(report.merge_base, "c53e4a5f00d");
        assert_eq!(report.commits.len(), 1);
        assert!(report.unlinked.is_empty());
        assert!(report.warnings.is_empty());

        let rows: Vec<_> = report
            .items
            .iter()
            .map(|review| {
                (
                    review.id.as_str(),
                    review.status.as_str(),
                    review.change.map(ItemChange::as_str),
                    review.added.len(),
                    review.removed.len(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("auth-7f3k", "open", None, 1, 0),
                ("bill-2m9q", "open", Some("edited"), 0, 1),
                ("web-0000", "unknown", None, 1, 0),
            ]
        );

        let auth = &report.items[0];
        assert_eq!(auth.item.as_ref().unwrap().title, "Passkey login");
        assert_eq!(auth.added[0].line, 1);
        assert_eq!(auth.added[0].column, 4);
        assert_eq!(auth.added[0].text, "new");
        assert_eq!(auth.commits[0].hash, "02a21bd");

        let bill = &report.items[1];
        assert_eq!(bill.removed[0].line, 1);
        assert_eq!(bill.removed[0].text, "old");
        assert!(bill.added.is_empty());

        // An anchor in an untracked file is a change even for an unknown item.
        let web = &report.items[2];
        assert!(web.item.is_none());
        assert_eq!(web.added[0].path, "src/new.ts");
        assert_eq!(web.added[0].text, "later");
    }
}

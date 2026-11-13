//! Which lines changed since a base commit, for `lint --changed`.

use std::collections::{HashMap, HashSet};

use crate::git::Git;
use crate::id::Id;
use crate::items::FILE_NAME;
use crate::{Error, Result};

/// The ref `lint --changed` compares against: `base` if given, otherwise
/// what `origin/HEAD` points to, otherwise the first of `main`, `master`,
/// `origin/main` and `origin/master` that exists.
pub fn resolve_base(git: &dyn Git, base: Option<&str>) -> Result<String> {
    if let Some(base) = base {
        return if git.rev_exists(base)? {
            Ok(base.to_owned())
        } else {
            Err(Error::invalid(format!("unknown base {base:?}")))
        };
    }
    if let Some(head) = git.origin_head()?
        && git.rev_exists(&head)?
    {
        return Ok(head);
    }
    for candidate in ["main", "master", "origin/main", "origin/master"] {
        if git.rev_exists(candidate)? {
            return Ok(candidate.to_owned());
        }
    }
    if git.toplevel()?.is_none() {
        return Err(Error::invalid("--changed needs a git repository"));
    }
    Err(Error::invalid(
        "cannot find the default branch, pass --base <ref>",
    ))
}

/// The lines changed between the merge base of `HEAD` and `base` and the
/// working tree, plus untracked files. Also returns the merge base, so the
/// caller can check the commits after it.
pub fn changed_since(git: &dyn Git, base: &str) -> Result<(String, ChangedLines)> {
    let merge_base = git
        .merge_base(base)?
        .ok_or_else(|| Error::invalid(format!("HEAD and {base} have no common ancestor")))?;
    let diff = git.diff_from(&merge_base)?;
    let changed = ChangedLines::from_diff(&diff, git.untracked_files()?);
    Ok((merge_base, changed))
}

/// The item IDs that were open before the change: the ones open now plus the
/// ones whose `TONKA/<id>` file was deleted. This is all `lint --changed`
/// needs, and it avoids reading the whole tree at the merge base.
pub fn open_ids_with_removed(current: &HashSet<Id>, changed: &ChangedLines) -> HashSet<Id> {
    let mut open = current.clone();
    let prefix = format!("{FILE_NAME}/");
    for path in &changed.removed_files {
        if let Some(id) = path.strip_prefix(&prefix).and_then(Id::parse) {
            open.insert(id);
        }
    }
    open
}

/// Changed lines per file, from a zero-context unified diff plus the list of
/// untracked files, which count as changed in full.
#[derive(Clone, Debug, Default)]
pub struct ChangedLines {
    /// Inclusive ranges of new-file line numbers.
    ranges: HashMap<String, Vec<(u64, u64)>>,
    whole_files: HashSet<String>,
    removed_files: HashSet<String>,
}

impl ChangedLines {
    /// Parses the output of `git diff --unified=0` with `b/` as the
    /// destination prefix. Deleted files are recorded separately: they have
    /// no new lines, but deleting an item file or the README is a change.
    pub fn from_diff(diff: &str, untracked: impl IntoIterator<Item = String>) -> ChangedLines {
        let mut changed = ChangedLines {
            whole_files: untracked.into_iter().collect(),
            ..ChangedLines::default()
        };
        let mut current: Option<String> = None;
        let mut diff_file: Option<String> = None;
        for line in diff.lines() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if let Some(rest) = line.strip_prefix("diff --git ") {
                current = None;
                diff_file = diff_git_path(rest);
            } else if let Some(path) = line.strip_prefix("+++ ") {
                // Git ends the line with a tab when the path has spaces.
                let path = path.trim_end_matches('\t');
                if path == "/dev/null" {
                    if let Some(path) = diff_file.take() {
                        changed.removed_files.insert(path);
                    }
                    current = None;
                } else {
                    current = path.strip_prefix("b/").map(str::to_owned);
                }
            } else if let (Some(path), Some(range)) = (&current, hunk_new_range(line)) {
                changed.ranges.entry(path.clone()).or_default().push(range);
            }
        }
        changed
    }

    /// True if `line` of `path` was added or changed.
    pub fn contains(&self, path: &str, line: u64) -> bool {
        self.whole_files.contains(path)
            || self
                .ranges
                .get(path)
                .is_some_and(|ranges| ranges.iter().any(|&(a, b)| a <= line && line <= b))
    }

    /// True if any line of `path` was added or changed.
    pub fn touches(&self, path: &str) -> bool {
        self.whole_files.contains(path) || self.ranges.contains_key(path)
    }

    /// True if `path` was deleted.
    pub fn is_removed(&self, path: &str) -> bool {
        self.removed_files.contains(path)
    }

    /// Every file with changed lines or marked as wholly changed, sorted.
    pub fn paths(&self) -> Vec<String> {
        self.ranges
            .keys()
            .chain(self.whole_files.iter())
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

/// The `b/` path from a `diff --git a/... b/...` line. Splitting from the
/// right keeps paths with spaces working.
fn diff_git_path(rest: &str) -> Option<String> {
    if let Some((_, path)) = rest.rsplit_once(" b/") {
        return Some(path.trim_matches('"').to_owned());
    }
    let path = rest.split_whitespace().nth(1)?;
    Some(
        path.strip_prefix("b/")
            .unwrap_or(path)
            .trim_matches('"')
            .to_owned(),
    )
}

/// The new-file range of a hunk header such as `@@ -3,2 +4,5 @@`, or `None`
/// for other lines and for hunks that only remove lines.
fn hunk_new_range(line: &str) -> Option<(u64, u64)> {
    let rest = line.strip_prefix("@@ -")?;
    let new = rest.split_whitespace().nth(1)?.strip_prefix('+')?;
    let (start, count) = match new.split_once(',') {
        Some((start, count)) => (start.parse::<u64>().ok()?, count.parse::<u64>().ok()?),
        None => (new.parse::<u64>().ok()?, 1),
    };
    (count > 0).then(|| (start, start + count - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/a.ts b/src/a.ts
index 1..2 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -3 +3 @@ fn x
-old
+new
@@ -10,0 +11,3 @@
+one
+two
+three
@@ -20,2 +22,0 @@
-gone
-gone
diff --git a/old.ts b/old.ts
deleted file mode 100644
--- a/old.ts
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/TONKA b/TONKA
--- a/TONKA
+++ b/TONKA
@@ -1,0 +2 @@
+auth-7f3k  New
";

    #[test]
    fn reads_changed_lines() {
        let changed = ChangedLines::from_diff(DIFF, ["new.ts".to_owned()]);
        assert!(changed.contains("src/a.ts", 3));
        assert!(!changed.contains("src/a.ts", 4));
        assert!(changed.contains("src/a.ts", 11));
        assert!(changed.contains("src/a.ts", 13));
        assert!(!changed.contains("src/a.ts", 14));
        assert!(!changed.contains("src/a.ts", 22));
        assert!(changed.contains("TONKA", 2));
        assert!(changed.touches("TONKA"));
        assert!(changed.contains("new.ts", 999));
        assert!(!changed.touches("old.ts"));
        assert!(changed.is_removed("old.ts"));
        assert!(!changed.touches("other.ts"));
        assert_eq!(changed.paths(), ["TONKA", "new.ts", "src/a.ts"]);
    }

    #[test]
    fn records_deleted_paths_with_spaces() {
        let diff = "diff --git a/docs/old plan.md b/docs/old plan.md\n\
                    deleted file mode 100644\n\
                    --- a/docs/old plan.md\n\
                    +++ /dev/null\n";
        let changed = ChangedLines::from_diff(diff, []);
        assert!(changed.is_removed("docs/old plan.md"));
    }
}

//! Which lines changed since a base commit, for `lint --changed`.

use std::collections::{HashMap, HashSet};

use crate::git::Git;
use crate::{Error, Result};

/// The ref `lint --changed` compares against: `base` if given, otherwise
/// what `origin/HEAD` points to, otherwise the first of `main`, `master`,
/// `origin/main` and `origin/master` that exists.
pub fn resolve_base(git: &dyn Git, base: Option<&str>) -> Result<String> {
    if git.toplevel()?.is_none() {
        return Err(Error::invalid("--changed needs a git repository"));
    }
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

/// Changed lines per file, from a zero-context unified diff plus the list of
/// untracked files, which count as changed in full.
#[derive(Clone, Debug, Default)]
pub struct ChangedLines {
    /// Inclusive ranges of new-file line numbers.
    ranges: HashMap<String, Vec<(u64, u64)>>,
    whole_files: HashSet<String>,
}

impl ChangedLines {
    /// Parses the output of `git diff --unified=0` with `b/` as the
    /// destination prefix. Deleted files are skipped.
    pub fn from_diff(diff: &str, untracked: impl IntoIterator<Item = String>) -> ChangedLines {
        let mut changed = ChangedLines {
            whole_files: untracked.into_iter().collect(),
            ..ChangedLines::default()
        };
        let mut current: Option<String> = None;
        for line in diff.lines() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if let Some(path) = line.strip_prefix("+++ ") {
                // Git ends the line with a tab when the path has spaces.
                current = path
                    .trim_end_matches('\t')
                    .strip_prefix("b/")
                    .map(str::to_owned);
            } else if line.starts_with("diff --git ") {
                current = None;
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
        assert!(!changed.touches("other.ts"));
    }
}

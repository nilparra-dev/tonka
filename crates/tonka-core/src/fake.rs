//! An in-memory `Git` for unit tests.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::Result;
use crate::git::{ClosedCommit, Commit, FileChange, Git};

#[derive(Default)]
pub struct FakeGit {
    pub commits: Vec<Commit>,
    pub items_history: Vec<FileChange>,
    pub history_queries: RefCell<Vec<String>>,
    /// Commits with `Work`/`Work-Closed` trailers, newest first.
    pub closed_commits: Vec<ClosedCommit>,
    /// The `id` passed to each `closed_trailers` call.
    pub closed_queries: RefCell<Vec<Option<String>>>,
    /// Content per `rev:path`.
    pub files: HashMap<String, String>,
    /// Commit hash per `(path, line)`.
    pub blame: HashMap<(String, u64), String>,
    pub branch: Option<String>,
    pub config: HashMap<String, String>,
    /// Trailers passed to `add_trailer`.
    pub trailers: RefCell<Vec<String>>,
    /// Revisions `rev_exists` accepts.
    pub revs: HashSet<String>,
    /// The hash `merge_base` returns.
    pub merge_base: Option<String>,
    /// The unified diff `diff_from` returns.
    pub diff: String,
    /// The paths `untracked_files` returns.
    pub untracked: Vec<String>,
}

impl Git for FakeGit {
    fn toplevel(&self) -> Result<Option<PathBuf>> {
        Ok(None)
    }

    fn log(&self, _range: Option<&str>, max_count: Option<usize>) -> Result<Vec<Commit>> {
        let n = max_count.unwrap_or(usize::MAX);
        Ok(self.commits.iter().take(n).cloned().collect())
    }

    fn file_history(&self, path: &str, max_count: Option<usize>) -> Result<Vec<FileChange>> {
        self.history_queries.borrow_mut().push(path.to_owned());
        let n = max_count.unwrap_or(usize::MAX);
        let prefix = format!("{path}/");
        Ok(self
            .items_history
            .iter()
            .filter(|change| change.path == path || change.path.starts_with(&prefix))
            .take(n)
            .cloned()
            .collect())
    }

    fn show_file(&self, rev: &str, path: &str) -> Result<Option<String>> {
        Ok(self.files.get(&format!("{rev}:{path}")).cloned())
    }

    fn path_has_history(&self, path: &str) -> Result<bool> {
        Ok(self.items_history.iter().any(|change| change.path == path))
    }

    fn current_branch(&self) -> Result<Option<String>> {
        Ok(self.branch.clone())
    }

    fn rev_exists(&self, rev: &str) -> Result<bool> {
        Ok(self.revs.contains(rev))
    }

    fn origin_head(&self) -> Result<Option<String>> {
        Ok(None)
    }

    fn merge_base(&self, _rev: &str) -> Result<Option<String>> {
        Ok(self.merge_base.clone())
    }

    fn tree_paths(&self, rev: &str, dir: &str) -> Result<Vec<String>> {
        let prefix = format!("{rev}:");
        let directory = format!("{dir}/");
        Ok(self
            .files
            .keys()
            .filter_map(|key| key.strip_prefix(&prefix))
            .filter(|path| path.starts_with(&directory))
            .map(str::to_owned)
            .collect())
    }

    fn diff_from(&self, _rev: &str) -> Result<String> {
        Ok(self.diff.clone())
    }

    fn untracked_files(&self) -> Result<Vec<String>> {
        Ok(self.untracked.clone())
    }

    fn git_path(&self, _name: &str) -> Result<Option<PathBuf>> {
        Ok(None)
    }

    fn config(&self, key: &str) -> Result<Option<String>> {
        Ok(self.config.get(key).cloned())
    }

    fn add_trailer(&self, _file: &Path, trailer: &str) -> Result<()> {
        self.trailers.borrow_mut().push(trailer.to_owned());
        Ok(())
    }

    fn blame(&self, path: &str, line: u64) -> Result<Option<String>> {
        Ok(self.blame.get(&(path.to_owned(), line)).cloned())
    }

    fn commit(&self, hash: &str) -> Result<Option<Commit>> {
        Ok(self
            .commits
            .iter()
            .find(|commit| commit.hash == hash)
            .cloned())
    }

    fn closed_trailers(&self, id: Option<&str>) -> Result<Vec<ClosedCommit>> {
        self.closed_queries.borrow_mut().push(id.map(str::to_owned));
        // Mimics the grep in `ShellGit::closed_trailers`: narrow the log to
        // commits whose trailer text mentions the id.
        Ok(self
            .closed_commits
            .iter()
            .filter(|commit| {
                id.is_none_or(|id| commit.closed.iter().any(|value| value.contains(id)))
            })
            .cloned()
            .collect())
    }
}

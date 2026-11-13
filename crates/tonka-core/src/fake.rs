//! An in-memory `Git` for unit tests.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::git::{Commit, FileChange, Git};

#[derive(Default)]
pub struct FakeGit {
    pub commits: Vec<Commit>,
    pub items_history: Vec<FileChange>,
    /// Content per `rev:path`.
    pub files: HashMap<String, String>,
    pub branch: Option<String>,
    pub config: HashMap<String, String>,
    /// Trailers passed to `add_trailer`.
    pub trailers: RefCell<Vec<String>>,
}

impl Git for FakeGit {
    fn toplevel(&self) -> Result<Option<PathBuf>> {
        Ok(None)
    }

    fn log(&self, _range: Option<&str>, max_count: Option<usize>) -> Result<Vec<Commit>> {
        let n = max_count.unwrap_or(usize::MAX);
        Ok(self.commits.iter().take(n).cloned().collect())
    }

    fn file_history(&self, _path: &str, max_count: Option<usize>) -> Result<Vec<FileChange>> {
        let n = max_count.unwrap_or(usize::MAX);
        Ok(self.items_history.iter().take(n).cloned().collect())
    }

    fn show_file(&self, rev: &str, path: &str) -> Result<Option<String>> {
        Ok(self.files.get(&format!("{rev}:{path}")).cloned())
    }

    fn current_branch(&self) -> Result<Option<String>> {
        Ok(self.branch.clone())
    }

    fn rev_exists(&self, _rev: &str) -> Result<bool> {
        Ok(false)
    }

    fn origin_head(&self) -> Result<Option<String>> {
        Ok(None)
    }

    fn merge_base(&self, _rev: &str) -> Result<Option<String>> {
        Ok(None)
    }

    fn diff_from(&self, _rev: &str) -> Result<String> {
        Ok(String::new())
    }

    fn untracked_files(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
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
}

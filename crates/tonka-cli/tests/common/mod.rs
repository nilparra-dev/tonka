//! A throwaway git repo for end-to-end tests. Git runs with an isolated
//! config and fixed dates, so commit hashes are the same on every machine.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const DATE: &str = "2026-01-01T00:00:00Z";

/// `PATH` with the folder of the tonka binary under test first, so the
/// commit-msg hook finds it.
fn path_with_tonka() -> std::ffi::OsString {
    let bin_dir = Path::new(env!("CARGO_BIN_EXE_tonka")).parent().unwrap();
    let rest = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(bin_dir.to_owned()).chain(std::env::split_paths(&rest)))
        .unwrap()
}

pub struct Repo {
    dir: TempDir,
}

pub struct Run {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

impl Repo {
    /// An empty folder, not yet a git repo.
    pub fn plain() -> Repo {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("repo")).unwrap();
        fs::write(
            dir.path().join("gitconfig"),
            "[user]\n\tname = Test\n\temail = test@example.com\n\
             [core]\n\tautocrlf = false\n[init]\n\tdefaultBranch = main\n\
             [commit]\n\tgpgsign = false\n[merge]\n\tconflictstyle = merge\n",
        )
        .unwrap();
        Repo { dir }
    }

    /// An initialised git repo with no commits.
    pub fn git_init() -> Repo {
        let repo = Repo::plain();
        repo.git(&["init", "-q"]);
        repo
    }

    pub fn path(&self) -> PathBuf {
        self.dir.path().join("repo")
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path().join(relative)).unwrap()
    }

    fn command(&self, program: impl AsRef<std::ffi::OsStr>, cwd: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .current_dir(cwd)
            .env("GIT_CONFIG_GLOBAL", self.dir.path().join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", DATE)
            .env("GIT_COMMITTER_DATE", DATE)
            .env("NO_COLOR", "1")
            .env("PATH", path_with_tonka());
        command
    }

    /// Runs git and returns its output whether it succeeded or not.
    pub fn git_output(&self, args: &[&str]) -> Output {
        self.command("git", &self.path())
            .args(args)
            .output()
            .unwrap()
    }

    /// Runs git and fails the test if it fails.
    pub fn git(&self, args: &[&str]) -> String {
        let output = self.git_output(args);
        assert!(
            output.status.success(),
            "git {args:?} failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// Stages everything and commits with the given message.
    pub fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    pub fn tonka(&self, args: &[&str]) -> Run {
        self.tonka_in("", args)
    }

    /// Runs tonka from a subfolder of the repo.
    pub fn tonka_in(&self, subdir: &str, args: &[&str]) -> Run {
        let cwd = self.path().join(subdir);
        fs::create_dir_all(&cwd).unwrap();
        let output = self
            .command(env!("CARGO_BIN_EXE_tonka"), &cwd)
            .args(args)
            .output()
            .unwrap();
        Run {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            code: output.status.code().unwrap_or(-1),
        }
    }
}

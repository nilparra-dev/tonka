//! A throwaway git repo for end-to-end tests. Git runs with an isolated
//! config and fixed dates, so commit hashes are the same on every machine.

#![allow(dead_code)]

// TODO(test-mwq8): Cover real repository layouts and legacy item migration.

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

    /// `--no-local` makes Git honor the depth for a local source.
    pub fn shallow_clone(&self, extra: &[&str]) -> Repo {
        let clone = Repo::plain();
        let dest = clone.path();
        let mut args = vec!["clone", "-q", "--no-local", "--depth", "1"];
        args.extend_from_slice(extra);
        args.extend([".", dest.to_str().unwrap()]);
        self.git(&args);
        clone
    }

    pub fn path(&self) -> PathBuf {
        self.dir.path().join("repo")
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// Writes raw bytes, for encodings `write` cannot express.
    pub fn write_bytes(&self, relative: &str, bytes: &[u8]) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    pub fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path().join(relative)).unwrap()
    }

    /// Writes a complete items directory. The first line of `text` may be the
    /// old `# tonka 1` header; it is ignored.
    pub fn write_items_text(&self, text: &str) {
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .collect();
        self.write_items(&lines);
    }

    pub fn write_items(&self, lines: &[&str]) {
        // Keep the original v2 fixture stable. Its bytes affect every commit
        // hash in the snapshots. The init tests check the current template.
        self.write(
            "TONKA/README",
            "# tonka 2\n\nOne file per open item, named by its id. Delete a file to close its item.\n",
        );
        for line in lines {
            self.write_item(line);
        }
    }

    pub fn write_item(&self, line: &str) {
        let item = tonka_core::items::parse_item_line(line).unwrap();
        self.write(&format!("TONKA/{}", item.id), &format!("{line}\n"));
    }

    pub fn read_item(&self, id: &str) -> String {
        self.read(&format!("TONKA/{id}"))
    }

    pub fn has_item(&self, id: &str) -> bool {
        self.path().join("TONKA").join(id).is_file()
    }

    pub fn remove_item(&self, id: &str) {
        fs::remove_file(self.path().join("TONKA").join(id)).unwrap();
    }

    pub fn item_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        if let Ok(entries) = fs::read_dir(self.path().join("TONKA")) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with('.') && !name.eq_ignore_ascii_case("README") {
                    ids.push(name);
                }
            }
        }
        ids.sort();
        ids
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

    /// Starts `tonka` in the repo root and returns the child. Used by tests
    /// that run two commands at the same time.
    pub fn spawn_tonka(&self, args: &[&str]) -> std::process::Child {
        self.command(env!("CARGO_BIN_EXE_tonka"), &self.path())
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap()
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

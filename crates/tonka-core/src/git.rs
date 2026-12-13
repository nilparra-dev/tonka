//! Everything that touches git goes through the `Git` trait, so tests can use
//! a fake and the shell implementation can be swapped for `gix` later.
//!
//! Outside a repository, or in one without commits, the read methods return
//! empty results instead of errors, so `tonka` keeps working on plain folders.

use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::id::Id;
use crate::{Error, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// Abbreviated hash, as git prints it.
    pub hash: String,
    pub subject: String,
    /// Values of every `Work:` trailer, in order.
    pub work: Vec<String>,
}

impl Commit {
    /// Valid IDs in trailer order, including repeats. Lint reads the raw
    /// values so it can also report malformed trailers.
    pub(crate) fn work_ids(&self) -> impl Iterator<Item = Id> {
        self.work.iter().filter_map(|value| Id::parse(value))
    }
}

/// A commit with final `Work-Closed` trailers, used when a whole item
/// lifetime was squashed into one commit and its file never appeared in the
/// history reachable from `HEAD`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedCommit {
    pub hash: String,
    pub subject: String,
    /// Values of every `Work:` trailer, in order.
    pub work: Vec<String>,
    /// Values of every `Work-Closed:` trailer, in order.
    pub closed: Vec<String>,
}

/// One file's change in one commit: the lines it removed and added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChange {
    pub hash: String,
    pub subject: String,
    /// Path relative to the git root, with `/` separators.
    pub path: String,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

pub trait Git {
    /// True if the repository is a shallow clone, so items closed before the
    /// shallow boundary are missing from its history. Defaults to false for
    /// implementations that have no such concept.
    fn is_shallow(&self) -> Result<bool> {
        Ok(false)
    }

    /// The top of the working tree, or `None` outside a repository.
    fn toplevel(&self) -> Result<Option<PathBuf>>;

    /// Commits newest first. `range` is a revision range such as
    /// `abc123..HEAD`, `None` means everything reachable from `HEAD`.
    /// `max_count = None` reads all of them.
    fn log(&self, range: Option<&str>, max_count: Option<usize>) -> Result<Vec<Commit>>;

    /// Every commit reachable from `HEAD` that touched `path`, newest first,
    /// with its `Work:` trailers. When `path` is a directory, a commit that
    /// touched any path under it is included. `path` is relative to the
    /// directory git runs in.
    ///
    /// The default answers from `file_history` and reads each commit in turn.
    /// That is fine for tests and small histories; implementations should
    /// override it when they can ask git for the commit list directly.
    fn path_log(&self, path: &str, max_count: Option<usize>) -> Result<Vec<Commit>> {
        let mut seen = HashSet::new();
        let mut commits = Vec::new();
        for change in self.file_history(path, max_count)? {
            if !seen.insert(change.hash.clone()) {
                continue;
            }
            if let Some(commit) = self.commit(&change.hash)? {
                commits.push(commit);
            }
        }
        Ok(commits)
    }

    /// Every commit reachable from `HEAD` that changed `path`, newest first,
    /// with the lines it removed and added. When `path` is a directory, each
    /// changed file produces its own `FileChange`. `path` is relative to the
    /// directory git runs in.
    fn file_history(&self, path: &str, max_count: Option<usize>) -> Result<Vec<FileChange>>;

    /// The content of `path` at `rev`, or `None` if it doesn't exist there.
    fn show_file(&self, rev: &str, path: &str) -> Result<Option<String>>;

    /// The raw bytes of `path` at `rev`, or `None` if it doesn't exist there.
    /// Needed for files git calls binary and Tonka still reads, such as UTF-16.
    fn show_file_bytes(&self, rev: &str, path: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.show_file(rev, path)?.map(String::into_bytes))
    }

    /// True if `path` has any commit in the history reachable from `HEAD`.
    fn path_has_history(&self, path: &str) -> Result<bool>;

    /// The short name of the checked-out branch, `None` when detached.
    fn current_branch(&self) -> Result<Option<String>>;

    /// True if `rev` names a commit.
    fn rev_exists(&self, rev: &str) -> Result<bool>;

    /// The branch `origin/HEAD` points to, such as `origin/main`.
    fn origin_head(&self) -> Result<Option<String>>;

    /// The merge base of `HEAD` and `rev`.
    fn merge_base(&self, rev: &str) -> Result<Option<String>>;

    /// Tracked paths under `dir` at a committed revision.
    fn tree_paths(&self, rev: &str, dir: &str) -> Result<Vec<String>>;

    /// A zero-context diff from `rev` to the working tree, or between two
    /// commits when `rev` is a range such as `abc123..HEAD`.
    fn diff_from(&self, rev: &str) -> Result<String>;

    /// An isolated copy of the HEAD files needed to scan a committed diff.
    fn head_snapshot(&self, _paths: &[String]) -> Result<tempfile::TempDir> {
        Err(Error::Git("cannot read the committed tree".into()))
    }

    /// Files under `path` deleted locally since HEAD, staged or unstaged.
    fn deleted_diff(&self, _path: &str) -> Result<String> {
        Ok(String::new())
    }

    /// Untracked files that are not ignored, relative to the directory git
    /// runs in, with `/` separators.
    fn untracked_files(&self) -> Result<Vec<String>>;

    /// Where git keeps `name` inside `.git`, honouring `core.hooksPath` for
    /// hooks. `name` is something like `hooks/commit-msg`.
    fn git_path(&self, name: &str) -> Result<Option<PathBuf>>;

    /// A config value, `None` if unset.
    fn config(&self, key: &str) -> Result<Option<String>>;

    /// Adds `trailer` (`Key: value`) to the commit message in `file` unless
    /// the same trailer is already there.
    fn add_trailer(&self, file: &Path, trailer: &str) -> Result<()>;

    /// The commit that last touched `line` of `path`, following moves and
    /// copies. `None` for an uncommitted line.
    fn blame(&self, path: &str, line: u64) -> Result<Option<String>>;

    /// The commit with this hash, with its `Work:` trailers.
    fn commit(&self, hash: &str) -> Result<Option<Commit>>;

    /// Commits reachable from `HEAD` with at least one final `Work-Closed`
    /// trailer, newest first. `id` narrows the git query to commits whose
    /// message mentions it; the caller still validates the trailer values.
    fn closed_trailers(&self, _id: Option<&str>) -> Result<Vec<ClosedCommit>> {
        Ok(Vec::new())
    }
}

/// Runs the `git` binary. A missing binary counts as "no repository".
#[derive(Clone, Debug)]
pub struct ShellGit {
    dir: PathBuf,
    head_attributes: bool,
}

/// Options that make git's output the same whatever the user's config says.
const STABLE: &[&str] = &[
    "-c",
    "core.quotepath=off",
    "-c",
    "log.showSignature=false",
    "-c",
    "color.ui=false",
];

impl ShellGit {
    pub fn new(dir: impl Into<PathBuf>) -> ShellGit {
        ShellGit {
            dir: dir.into(),
            head_attributes: false,
        }
    }

    // Even a diff between commits consults local .gitattributes by default.
    // A local `-diff` rule can hide the patch that closed an item.
    fn with_head_attributes(&self) -> Self {
        Self {
            dir: self.dir.clone(),
            head_attributes: true,
        }
    }

    /// Runs git and returns its output, or `None` if git is not installed.
    fn run(&self, args: &[&str]) -> Result<Option<Output>> {
        let mut git = Command::new("git");
        if self.head_attributes {
            git.env("GIT_ATTR_SOURCE", "HEAD");
        }
        match git.args(STABLE).args(args).current_dir(&self.dir).output() {
            Ok(output) => Ok(Some(output)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(Error::Git(format!("could not run git: {err}"))),
        }
    }

    /// Stdout on success, `None` on failure or if git is not installed.
    fn stdout_if_ok(&self, args: &[&str]) -> Result<Option<String>> {
        Ok(self
            .run(args)?
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned()))
    }

    /// Stdout on success, empty if git is not installed, an error otherwise.
    fn stdout_or_error(&self, args: &[&str]) -> Result<String> {
        let Some(output) = self.run(args)? else {
            return Ok(String::new());
        };
        if !output.status.success() {
            return Err(Error::Git(
                String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    pub(crate) fn version(&self) -> Result<Option<String>> {
        let version = self.stdout_or_error(&["--version"])?;
        Ok((!version.is_empty()).then(|| version.trim().to_owned()))
    }

    /// Unlike `toplevel`, doctor must distinguish a broken repository from
    /// a missing one. Git uses exit 128 for both, so pin the diagnostic locale.
    pub(crate) fn worktree_shallow(&self) -> Result<Option<bool>> {
        let output = Command::new("git")
            .current_dir(&self.dir)
            .env("LC_ALL", "C")
            .args(STABLE)
            .args([
                "rev-parse",
                "--is-inside-work-tree",
                "--is-shallow-repository",
            ])
            .output()
            .map_err(|err| Error::Git(format!("could not run git: {err}")))?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            if message.starts_with("fatal: not a git repository") {
                return Ok(None);
            }
            return Err(Error::Git(message.trim().to_owned()));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut lines = stdout.lines();
        match (lines.next(), lines.next()) {
            (Some("false"), _) => Ok(None),
            (Some("true"), Some("true")) => Ok(Some(true)),
            (Some("true"), Some("false")) => Ok(Some(false)),
            _ => Err(Error::Git("unexpected output from git rev-parse".into())),
        }
    }

    fn has_head(&self) -> Result<bool> {
        self.rev_exists("HEAD")
    }

    /// Keep a single git process for the whole review and stream large blobs.
    fn copy_blobs(&self, blobs: &[(&str, PathBuf)]) -> Result<()> {
        let mut child = Command::new("git")
            .args(["cat-file", "--batch"])
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|err| Error::Git(format!("could not run git cat-file: {err}")))?;
        let result: Result<()> = (|| {
            let mut input = child.stdin.take().expect("piped stdin");
            let mut output = BufReader::new(child.stdout.take().expect("piped stdout"));
            for (oid, path) in blobs {
                copy_blob(&mut input, &mut output, oid, path)
                    .map_err(|err| Error::io(path, err))?;
            }
            Ok(())
        })();
        let status = child.wait().map_err(|err| Error::Git(err.to_string()))?;
        result?;
        if !status.success() {
            return Err(Error::Git(format!("git cat-file exited with {status}")));
        }
        Ok(())
    }
}

fn copy_blob(
    input: &mut impl Write,
    output: &mut impl BufRead,
    oid: &str,
    path: &Path,
) -> io::Result<()> {
    writeln!(input, "{oid}")?;
    let mut header = String::new();
    output.read_line(&mut header)?;
    let size = header
        .trim_end()
        .strip_prefix(&format!("{oid} blob "))
        .and_then(|size| size.parse::<u64>().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid git blob header"))?;
    std::fs::create_dir_all(path.parent().expect("snapshot file has a parent"))?;
    let mut file = std::fs::File::create_new(path)?;
    let copied = io::copy(&mut output.by_ref().take(size), &mut file)?;
    let mut end = [0];
    output.read_exact(&mut end)?;
    if copied != size || end[0] != b'\n' {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "incomplete git blob",
        ));
    }
    Ok(())
}

/// A pathspec git must read as a path, not as a glob. A folder named `[id]`
/// is a real folder in routes such as `app/[id]/page.tsx`.
fn literal(path: &str) -> String {
    format!(":(literal){path}")
}

/// Fields are split by 0x1f, records by 0x1e, trailer values by 0x1d.
const LOG_FORMAT: &str = "--format=%x1e%h%x1f%s%x1f%(trailers:key=Work,valueonly,separator=%x1d)";
/// Same framing, but with the `Work-Closed` values after the `Work` ones.
const CLOSED_FORMAT: &str = "--format=%x1e%h%x1f%s%x1f%(trailers:key=Work,valueonly,separator=%x1d)%x1f%(trailers:key=Work-Closed,valueonly,separator=%x1d)";

impl Git for ShellGit {
    fn is_shallow(&self) -> Result<bool> {
        Ok(self
            .stdout_if_ok(&["rev-parse", "--is-shallow-repository"])?
            .is_some_and(|out| out.trim() == "true"))
    }

    fn toplevel(&self) -> Result<Option<PathBuf>> {
        Ok(self
            .stdout_if_ok(&["rev-parse", "--show-toplevel"])?
            .map(|out| PathBuf::from(out.trim_end())))
    }

    fn log(&self, range: Option<&str>, max_count: Option<usize>) -> Result<Vec<Commit>> {
        if !self.has_head()? {
            return Ok(Vec::new());
        }
        let max = max_count.map(|n| format!("--max-count={n}"));
        let mut args = vec!["log", LOG_FORMAT];
        args.extend(max.as_deref());
        args.push(range.unwrap_or("HEAD"));
        args.push("--");
        Ok(parse_log(&self.stdout_or_error(&args)?))
    }

    fn file_history(&self, path: &str, max_count: Option<usize>) -> Result<Vec<FileChange>> {
        if !self.has_head()? {
            return Ok(Vec::new());
        }
        let max = max_count.map(|n| format!("--max-count={n}"));
        // Without --full-history, git's path simplification follows only one
        // parent of a merge when the path is TREESAME to it. An item created
        // and closed on a branch merged with --no-ff then looks like it never
        // existed, because it is absent from both the merge and main.
        let mut args = vec![
            "log",
            "--full-history",
            "--format=%x1e%h%x1f%s",
            "--patch",
            "--unified=0",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ];
        args.extend(max.as_deref());
        let spec = literal(path);
        args.extend(["HEAD", "--", &spec]);
        Ok(parse_file_history(
            &self.with_head_attributes().stdout_or_error(&args)?,
        ))
    }

    fn path_log(&self, path: &str, max_count: Option<usize>) -> Result<Vec<Commit>> {
        if !self.has_head()? {
            return Ok(Vec::new());
        }
        let max = max_count.map(|n| format!("--max-count={n}"));
        // One log for the whole path: asking the default implementation would
        // cost one `git log` per commit. --full-history keeps commits that
        // touched the path on a merged branch; see file_history.
        let mut args = vec!["log", "--full-history", LOG_FORMAT];
        args.extend(max.as_deref());
        let spec = literal(path);
        args.extend(["HEAD", "--", &spec]);
        Ok(parse_log(&self.stdout_or_error(&args)?))
    }

    fn show_file(&self, rev: &str, path: &str) -> Result<Option<String>> {
        if !self.has_head()? {
            return Ok(None);
        }
        self.stdout_if_ok(&["show", &format!("{rev}:./{path}")])
    }

    fn show_file_bytes(&self, rev: &str, path: &str) -> Result<Option<Vec<u8>>> {
        if !self.has_head()? {
            return Ok(None);
        }
        Ok(self
            .run(&["show", &format!("{rev}:./{path}")])?
            .filter(|output| output.status.success())
            .map(|output| output.stdout))
    }

    fn path_has_history(&self, path: &str) -> Result<bool> {
        if !self.has_head()? {
            return Ok(false);
        }
        let spec = literal(path);
        // --full-history keeps a path that only exists on a merged branch;
        // see file_history.
        let out = self.stdout_or_error(&[
            "log",
            "--full-history",
            "--max-count=1",
            "--format=%H",
            "HEAD",
            "--",
            &spec,
        ])?;
        Ok(!out.trim().is_empty())
    }

    fn current_branch(&self) -> Result<Option<String>> {
        Ok(self
            .stdout_if_ok(&["symbolic-ref", "--quiet", "--short", "HEAD"])?
            .map(|out| out.trim().to_owned())
            .filter(|branch| !branch.is_empty()))
    }

    fn rev_exists(&self, rev: &str) -> Result<bool> {
        let spec = format!("{rev}^{{commit}}");
        Ok(self
            .stdout_if_ok(&["rev-parse", "--verify", "--quiet", &spec])?
            .is_some())
    }

    fn origin_head(&self) -> Result<Option<String>> {
        Ok(self
            .stdout_if_ok(&["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"])?
            .and_then(|out| out.trim().strip_prefix("refs/remotes/").map(str::to_owned)))
    }

    fn merge_base(&self, rev: &str) -> Result<Option<String>> {
        Ok(self
            .stdout_if_ok(&["merge-base", "HEAD", rev])?
            .map(|out| out.trim().to_owned())
            .filter(|hash| !hash.is_empty()))
    }

    fn tree_paths(&self, rev: &str, dir: &str) -> Result<Vec<String>> {
        let paths =
            self.stdout_or_error(&["ls-tree", "-r", "-z", "--name-only", rev, "--", dir])?;
        Ok(paths.split_terminator('\0').map(str::to_owned).collect())
    }

    fn diff_from(&self, rev: &str) -> Result<String> {
        let args = [
            "diff",
            "--unified=0",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--relative",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            rev,
            "--",
        ];
        if rev.ends_with("..HEAD") {
            self.with_head_attributes().stdout_or_error(&args)
        } else {
            self.stdout_or_error(&args)
        }
    }

    fn head_snapshot(&self, paths: &[String]) -> Result<tempfile::TempDir> {
        let snapshot = tempfile::tempdir().map_err(|err| Error::io(std::env::temp_dir(), err))?;
        let mut wanted = HashSet::new();
        for path in paths {
            let path = Path::new(path);
            wanted.insert(path.to_owned());
            for dir in path.ancestors().skip(1) {
                wanted.insert(dir.join(".ignore"));
                wanted.insert(dir.join(".gitignore"));
            }
        }

        // Read raw blobs, not checkout filters, symlinks or submodules.
        let tree = self.stdout_or_error(&["ls-tree", "-r", "-z", "HEAD"])?;
        let mut blobs = Vec::new();
        for entry in tree.split('\0').filter(|entry| !entry.is_empty()) {
            let Some((meta, name)) = entry.split_once('\t') else {
                return Err(Error::Git("invalid ls-tree entry".into()));
            };
            if !meta.starts_with("100") {
                continue;
            }
            let path = Path::new(name);
            if !wanted.contains(path) && !path.starts_with(crate::items::FILE_NAME) {
                continue;
            }
            if path
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                return Err(Error::Git(format!("invalid tree path {name:?}")));
            }
            let oid = meta
                .split_whitespace()
                .last()
                .ok_or_else(|| Error::Git("missing blob ID".into()))?;
            blobs.push((oid, snapshot.path().join(path)));
        }
        if !blobs.is_empty() {
            self.copy_blobs(&blobs)?;
        }
        Ok(snapshot)
    }

    fn deleted_diff(&self, path: &str) -> Result<String> {
        if !self.has_head()? {
            return Ok(String::new());
        }
        self.stdout_or_error(&[
            "diff",
            "--diff-filter=D",
            "--text",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "HEAD",
            "--",
            &literal(path),
        ])
    }

    fn untracked_files(&self) -> Result<Vec<String>> {
        let out = self.stdout_or_error(&["ls-files", "--others", "--exclude-standard", "-z"])?;
        Ok(out
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn git_path(&self, name: &str) -> Result<Option<PathBuf>> {
        Ok(self
            .stdout_if_ok(&["rev-parse", "--git-path", name])?
            .map(|out| self.dir.join(out.trim_end())))
    }

    fn config(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .stdout_if_ok(&["config", "--get", key])?
            .map(|out| out.trim_end().to_owned()))
    }

    fn add_trailer(&self, file: &Path, trailer: &str) -> Result<()> {
        let file = file.to_string_lossy();
        self.stdout_or_error(&[
            "interpret-trailers",
            "--in-place",
            "--if-exists",
            "addIfDifferent",
            "--trailer",
            trailer,
            &file,
        ])
        .map(drop)
    }

    fn blame(&self, path: &str, line: u64) -> Result<Option<String>> {
        let range = format!("{line},{line}");
        // `blame` takes a plain file, not a pathspec: no `:(literal)` here.
        let out = self.stdout_or_error(&[
            "blame",
            "--line-porcelain",
            "-L",
            &range,
            "-M",
            "-C",
            "--",
            path,
        ])?;
        let first = out.lines().next().unwrap_or("");
        let hash = first
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_start_matches('^');
        if hash.is_empty() || hash.bytes().all(|byte| byte == b'0') {
            Ok(None)
        } else {
            Ok(Some(hash.to_owned()))
        }
    }

    fn commit(&self, hash: &str) -> Result<Option<Commit>> {
        if !self.has_head()? {
            return Ok(None);
        }
        let Some(out) = self.stdout_if_ok(&["log", "-1", LOG_FORMAT, hash, "--"])? else {
            return Ok(None);
        };
        Ok(parse_log(&out).into_iter().next())
    }

    fn closed_trailers(&self, id: Option<&str>) -> Result<Vec<ClosedCommit>> {
        if !self.has_head()? {
            return Ok(Vec::new());
        }
        // Git accepts varying case and spacing around the trailer separator.
        // A narrower grep would make `show` miss items listed by `ls --done`.
        let grep = format!(
            "--grep=^Work-Closed[[:blank:]]*:[[:blank:]]*{}",
            regex::escape(id.unwrap_or_default())
        );
        let args = [
            "log",
            CLOSED_FORMAT,
            "--extended-regexp",
            "--regexp-ignore-case",
            grep.as_str(),
            "HEAD",
            "--",
        ];
        Ok(parse_closed_log(&self.stdout_or_error(&args)?))
    }
}

/// Both log formats start with the same three fields. Only CLOSED_FORMAT
/// asks Git for a fourth field containing the `Work-Closed` trailers.
fn log_records(out: &str) -> impl Iterator<Item = (Commit, &str)> {
    out.split('\x1e').filter_map(|record| {
        let mut fields = record.trim_end_matches(['\n', '\r']).split('\x1f');
        let hash = fields.next()?.trim();
        if hash.is_empty() {
            return None;
        }
        let commit = Commit {
            hash: hash.to_owned(),
            subject: fields.next().unwrap_or("").to_owned(),
            work: split_values(fields.next().unwrap_or("")),
        };
        Some((commit, fields.next().unwrap_or("")))
    })
}

fn parse_log(out: &str) -> Vec<Commit> {
    log_records(out).map(|(commit, _)| commit).collect()
}

fn parse_closed_log(out: &str) -> Vec<ClosedCommit> {
    log_records(out)
        .filter_map(|(commit, trailers)| {
            let closed = split_values(trailers);
            // --grep also selects commits that mention the trailer in prose.
            // Their formatted trailer field is empty, so drop them here.
            (!closed.is_empty()).then_some(ClosedCommit {
                hash: commit.hash,
                subject: commit.subject,
                work: commit.work,
                closed,
            })
        })
        .collect()
}

fn split_values(field: &str) -> Vec<String> {
    field
        .split('\x1d')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_file_history(out: &str) -> Vec<FileChange> {
    let mut changes = Vec::new();
    for record in out.split('\x1e').filter(|record| !record.is_empty()) {
        let mut lines = record.lines();
        let header = lines.next().unwrap_or("");
        let Some((hash, subject)) = header.split_once('\x1f') else {
            continue;
        };
        let mut current: Option<FileChange> = None;
        let mut in_hunk = false;
        for line in lines {
            if let Some(rest) = line.strip_prefix("diff --git ") {
                in_hunk = false;
                flush_change(&mut current, &mut changes);
                current = Some(FileChange {
                    hash: hash.trim().to_owned(),
                    subject: subject.to_owned(),
                    path: diff_path(rest).unwrap_or_default(),
                    ..FileChange::default()
                });
            } else if line.starts_with("@@ ") {
                in_hunk = true;
            } else if !in_hunk {
                // Inside a hunk, `+++` and `---` can be ordinary content.
                if let Some(path) = line.strip_prefix("+++ b/")
                    && let Some(change) = &mut current
                {
                    change.path = path.trim_end_matches('\t').to_owned();
                }
            } else if let Some(text) = line.strip_prefix('-')
                && let Some(change) = &mut current
            {
                change.removed.push(text.to_owned());
            } else if let Some(text) = line.strip_prefix('+')
                && let Some(change) = &mut current
            {
                change.added.push(text.to_owned());
            }
        }
        flush_change(&mut current, &mut changes);
    }
    changes
}

fn flush_change(current: &mut Option<FileChange>, changes: &mut Vec<FileChange>) {
    if let Some(change) = current.take()
        && (!change.removed.is_empty() || !change.added.is_empty())
    {
        changes.push(change);
    }
}

/// The `b/` path from a `diff --git a/... b/...` line.
pub(crate) fn diff_path(rest: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_logs_keep_trailers_with_their_commits() {
        let values = [
            vec![],
            vec!["auth-7f3k".to_owned()],
            vec!["bill-2m9q".to_owned(), "auth-7f3k".to_owned()],
        ];
        let mut log = String::new();
        let mut closed_log = String::new();
        let mut commits = Vec::new();
        let mut closures = Vec::new();
        for subject in ["", "café Work-Closed: prose"] {
            for work in &values {
                for closed in &values {
                    let hash = format!("{:07x}", commits.len() + 1);
                    let record = format!("\x1e{hash}\x1f{subject}\x1f{}", work.join(" \x1d\t"));
                    log.push_str(&format!("{record}\n"));
                    closed_log.push_str(&format!("{record}\x1f{}\n", closed.join("\x1d")));
                    commits.push(Commit {
                        hash: hash.clone(),
                        subject: subject.into(),
                        work: work.clone(),
                    });
                    if !closed.is_empty() {
                        closures.push(ClosedCommit {
                            hash,
                            subject: subject.into(),
                            work: work.clone(),
                            closed: closed.clone(),
                        });
                    }
                }
            }
        }
        for ending in ["\n", "\r\n"] {
            assert_eq!(parse_log(&log.replace('\n', ending)), commits);
            assert_eq!(
                parse_closed_log(&closed_log.replace('\n', ending)),
                closures
            );
        }
    }

    #[test]
    fn generated_file_history_keeps_each_patch_with_its_file_and_commit() {
        let mut history = String::new();
        let mut expected = Vec::new();
        for (hash, subject) in [("abc1234", "first"), ("def5678", "第二")] {
            history.push_str(&format!("\x1e{hash}\x1f{subject}\n\n"));
            for (path, old, new, hunk) in [
                ("a", "/dev/null", "b/a", "-0,0 +1"),
                ("two words", "a/two words", "b/two words", "-1 +1"),
                ("c", "a/c", "/dev/null", "-1 +0,0"),
            ] {
                history.push_str(&format!(
                    "diff --git a/{path} b/{path}\n--- {old}\n+++ {new}\n@@ {hunk} @@\n"
                ));
                let mut change = FileChange {
                    hash: hash.into(),
                    subject: subject.into(),
                    path: path.into(),
                    ..Default::default()
                };
                if old != "/dev/null" {
                    change.removed.push(format!("old {hash} {path}"));
                    history.push_str(&format!("-old {hash} {path}\n"));
                }
                if new != "/dev/null" {
                    change.added.push(format!("new {hash} {path}"));
                    history.push_str(&format!("+new {hash} {path}\n"));
                }
                expected.push(change);
            }
        }
        assert_eq!(parse_file_history(&history), expected);
        assert_eq!(parse_file_history(&history.replace('\n', "\r\n")), expected);
    }

    #[test]
    fn history_preserves_hunk_lines_that_look_like_file_headers() {
        let history = "\x1eabc\x1fs\ndiff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n--- a/old\n+++ b/new\n";
        let changes = parse_file_history(history);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, "f");
        assert_eq!(changes[0].removed, ["-- a/old"]);
        assert_eq!(changes[0].added, ["++ b/new"]);
    }

    #[test]
    fn parses_log_records() {
        let out =
            "\x1ea1b2c3d\x1fadd model\x1fauth-7f3k\x1dbill-2m9q\n\x1e9f8e7d6\x1fskeleton\x1f\n";
        assert_eq!(
            parse_log(out),
            [
                Commit {
                    hash: "a1b2c3d".into(),
                    subject: "add model".into(),
                    work: vec!["auth-7f3k".into(), "bill-2m9q".into()],
                },
                Commit {
                    hash: "9f8e7d6".into(),
                    subject: "skeleton".into(),
                    work: vec![],
                },
            ]
        );
        assert!(parse_log("").is_empty());
    }

    #[test]
    fn parses_closed_trailer_records() {
        let out = "\x1ea1b2c3d\x1fsquash passkey\x1fauth-7f3k\x1fauth-7f3k  Passkey login\x1dbill-2m9q  PDF invoices\n\
                   \x1e9f8e7d6\x1fprose only\x1fbill-2m9q\x1f\n";
        assert_eq!(
            parse_closed_log(out),
            [ClosedCommit {
                hash: "a1b2c3d".into(),
                subject: "squash passkey".into(),
                work: vec!["auth-7f3k".into()],
                closed: vec![
                    "auth-7f3k  Passkey login".into(),
                    "bill-2m9q  PDF invoices".into()
                ],
            }]
        );
        assert!(parse_closed_log("").is_empty());
    }

    #[test]
    fn parses_file_history() {
        let out = "\x1eb2\x1fclose bill\n\n\
                   diff --git a/TONKA/bill-2m9q b/TONKA/bill-2m9q\n\
                   deleted file mode 100644\n\
                   --- a/TONKA/bill-2m9q\n\
                   +++ /dev/null\n\
                   @@ -1 +0,0 @@\n\
                   -bill-2m9q  PDF invoices\r\n\
                   \x1ea1\x1fadd two\n\n\
                   diff --git a/TONKA/auth-7f3k b/TONKA/auth-7f3k\n\
                   new file mode 100644\n\
                   --- /dev/null\n\
                   +++ b/TONKA/auth-7f3k\n\
                   @@ -0,0 +1,2 @@\n\
                   +auth-7f3k  Passkey\n\
                   +bill-2m9q  PDF invoices\n";
        assert_eq!(
            parse_file_history(out),
            [
                FileChange {
                    hash: "b2".into(),
                    subject: "close bill".into(),
                    path: "TONKA/bill-2m9q".into(),
                    removed: vec!["bill-2m9q  PDF invoices".into()],
                    added: vec![],
                },
                FileChange {
                    hash: "a1".into(),
                    subject: "add two".into(),
                    path: "TONKA/auth-7f3k".into(),
                    removed: vec![],
                    added: vec![
                        "auth-7f3k  Passkey".into(),
                        "bill-2m9q  PDF invoices".into()
                    ],
                },
            ]
        );
    }

    #[test]
    fn default_path_log_reads_each_commit_once() {
        use crate::fake::FakeGit;

        let git = FakeGit {
            commits: vec![
                Commit {
                    hash: "c2".into(),
                    subject: "two".into(),
                    work: vec!["auth-7f3k".into()],
                },
                Commit {
                    hash: "c1".into(),
                    subject: "one".into(),
                    work: vec![],
                },
            ],
            items_history: vec![
                FileChange {
                    hash: "c2".into(),
                    subject: "two".into(),
                    path: "src/a.ts".into(),
                    ..FileChange::default()
                },
                FileChange {
                    hash: "c2".into(),
                    subject: "two".into(),
                    path: "src/b.ts".into(),
                    ..FileChange::default()
                },
                FileChange {
                    hash: "c1".into(),
                    subject: "one".into(),
                    path: "src/a.ts".into(),
                    ..FileChange::default()
                },
            ],
            ..FakeGit::default()
        };

        let commits = git.path_log("src", None).unwrap();
        assert_eq!(
            commits.iter().map(|c| c.hash.as_str()).collect::<Vec<_>>(),
            ["c2", "c1"]
        );
        assert_eq!(commits[0].work, ["auth-7f3k"]);
    }

    #[test]
    fn reads_a_path_from_a_diff_header() {
        assert_eq!(
            diff_path("a/TONKA/auth-7f3k b/TONKA/auth-7f3k").as_deref(),
            Some("TONKA/auth-7f3k")
        );
        assert_eq!(diff_path("a/x b/y").as_deref(), Some("y"));
    }
}

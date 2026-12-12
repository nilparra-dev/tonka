//! The `tonka` command line. Argument parsing, output and exit codes live
//! here. Everything else is in `tonka-core`.

mod output;

use std::env;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use tonka_core::Error;
use tonka_core::adopt;
use tonka_core::check;
use tonka_core::git::{Git, ShellGit};
use tonka_core::history::{DEFAULT_HISTORY, ItemsHistory};
use tonka_core::hook;
use tonka_core::id::{Id, normalize_area};
use tonka_core::items::FILE_NAME;
use tonka_core::list;
use tonka_core::near;
use tonka_core::review;
use tonka_core::show;
use tonka_core::why;
use tonka_core::workspace::{Closed, Workspace};

/// Exit code when `lint` finds problems.
const EXIT_PROBLEMS: u8 = 1;
/// Exit code for usage and environment errors. Clap uses it too.
const EXIT_ERROR: u8 = 2;

#[derive(Parser)]
#[command(
    name = "tonka",
    version,
    about = "Track work where it lives in the code.",
    disable_help_subcommand = true
)]
struct Cli {
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create TONKA/ and add the work-tracking section to AGENTS.md.
    Init,
    /// Create an item and print its ID.
    New {
        /// One-line title.
        title: String,
        /// Area prefix for the ID. Defaults to the folder you are in, then to
        /// the repository name.
        #[arg(long)]
        area: Option<String>,
        /// Owner, with or without `@`. Repeat for several.
        #[arg(long)]
        owner: Vec<String>,
        /// One-line description.
        #[arg(long = "desc")]
        description: Option<String>,
    },
    /// List open items with their anchor count.
    Ls {
        /// Only items in this area.
        #[arg(long)]
        area: Option<String>,
        /// List closed items from git history instead.
        #[arg(long)]
        done: bool,
        /// Print at most N items after filtering by area.
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
    },
    /// Show the description, anchors and commits of one item.
    Show {
        id: String,
        /// Read the whole git history instead of the latest commits.
        #[arg(long)]
        all_history: bool,
        /// Print trailers to preserve a closed item in a squash commit.
        #[arg(long, conflicts_with = "all_history")]
        trailers: bool,
        /// Print at most N anchors and N commits. Use zero for counts only.
        #[arg(long, value_name = "N", conflicts_with = "trailers")]
        limit: Option<usize>,
    },
    /// Follow git blame and the Work: trailer back to the item behind a line.
    Why {
        /// `file:line`, relative to the repo root or absolute.
        location: String,
        /// Show whether an item comes from an anchor on the line or only from
        /// the commit's Work: trailer.
        #[arg(long)]
        explain: bool,
    },
    /// Review a branch, including local changes and untracked files.
    Review {
        /// Branch or commit to compare against. Defaults to the repository's
        /// default branch.
        #[arg(long, value_name = "REF")]
        base: Option<String>,
        /// Compare the merge base to HEAD only, ignoring local changes.
        #[arg(long)]
        committed: bool,
        /// Print at most N entries in each list. Use zero for counts only.
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
    },
    /// Show the compact context for an item in a new session.
    Resume {
        /// Item ID. Defaults to the ID at the start of the current branch.
        id: Option<String>,
        /// Print at most N anchors and N commits. Use zero for counts only.
        #[arg(long, value_name = "N", default_value_t = 5)]
        limit: usize,
    },
    /// Find work related to a path or line.
    Near {
        /// Path, optionally followed by :line. Spaces are allowed.
        target: String,
        /// Print at most N matches and N reasons per match. Zero gives counts only.
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
    },
    /// Give plain TODOs an ID. Dry run unless --write is passed.
    Adopt {
        /// File or directory to adopt, resolved from the current directory.
        /// Defaults to the repository root.
        path: Option<String>,
        /// Area prefix for every new item. Defaults to the path area.
        #[arg(long)]
        area: Option<String>,
        /// Scan again and apply the changes. Preview IDs are not reserved.
        #[arg(long)]
        write: bool,
        /// Match TODO anywhere, strings and code included, as plain text.
        #[arg(long)]
        text: bool,
        /// List skipped binary files instead of just counting them.
        #[arg(long)]
        verbose: bool,
    },
    /// Remove the item file. Commit the deletion to record the closure.
    /// Fails if anchors remain or the item text has not been committed.
    Done {
        id: String,
        /// Close even if the item's title or description was never committed.
        #[arg(long)]
        discard: bool,
    },
    /// Check anchors, the items directory and trailers. Exits with 1 on problems.
    Lint {
        /// Only check lines and commits that differ from the default branch.
        #[arg(long)]
        changed: bool,
        /// Branch or commit to compare with for --changed.
        #[arg(long, value_name = "REF", requires = "changed")]
        base: Option<String>,
        /// Output format.
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
        /// Check trailers in the whole git history instead of the latest commits.
        #[arg(long)]
        all_history: bool,
    },
    /// Manage the commit-msg hook that adds Work: trailers.
    Hook {
        #[command(subcommand)]
        command: HookCommand,
    },
    /// Print help. `tonka help agents` prints a short guide for coding agents.
    Help {
        /// `agents`, or a command name.
        topic: Vec<String>,
    },
}

#[derive(Subcommand)]
enum HookCommand {
    /// Install the hook that adds `Work: <id>` from branch names like `<id>-topic`.
    Install {
        /// Replace an existing commit-msg hook that tonka didn't install.
        #[arg(long)]
        force: bool,
    },
    /// Run the hook on a commit message file. Called by git.
    #[command(hide = true)]
    CommitMsg { file: PathBuf },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// `file:line:col: message`
    Text,
    /// GitHub Actions annotations.
    Github,
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => return clap_error(&err, wants_json()),
    };
    let json = cli.json;
    match run(cli) {
        Ok(code) => code,
        Err(err) => failure(json, output::error_code(&err), &[err.to_string()]),
    }
}

fn failure(json: bool, code: &str, messages: &[String]) -> ExitCode {
    if json {
        let _ = emit(&output::error_json(code, &messages.join("\n")));
    }
    for message in messages {
        eprintln!("tonka: {message}");
    }
    ExitCode::from(EXIT_ERROR)
}

/// Whether `--json` was asked for, even when clap rejects the rest of the
/// command line. Arguments after `--` are values, not flags.
fn wants_json() -> bool {
    env::args_os()
        .skip(1)
        .take_while(|arg| arg != "--")
        .any(|arg| arg == "--json")
}

/// Prints a clap error the way clap does. Help and version keep their text and
/// exit code; only usage errors become JSON, and only with `--json`.
fn clap_error(err: &clap::Error, json: bool) -> ExitCode {
    if json && err.use_stderr() {
        let _ = emit(&output::error_json("usage", err.to_string().trim_end()));
    }
    if !err.use_stderr() {
        return emit(&err.to_string());
    }
    let _ = err.print();
    ExitCode::from(EXIT_ERROR)
}

fn run(cli: Cli) -> Result<ExitCode, Error> {
    if let Command::Help { topic } = &cli.command {
        return Ok(help(topic, cli.json));
    }

    let cwd = env::current_dir()
        .map_err(|err| Error::Invalid(format!("cannot read the current directory: {err}")))?;
    let workspace = Workspace::discover(&cwd, &ShellGit::new(&cwd))?;
    let git = ShellGit::new(workspace.root());
    let json = cli.json;

    // Commands that answer from history say so when the clone is shallow,
    // instead of presenting a partial answer as the whole one.
    let hidden = match &cli.command {
        Command::Ls { done: true, .. } => {
            Some("items closed in older commits may be missing from `ls --done`")
        }
        Command::Show { .. } => Some("older commits and a closed item's history may be missing"),
        Command::Why { .. } => Some("`git blame` and older `Work:` trailers may be missing"),
        Command::Review { .. } => {
            Some("items closed in older commits may be missing from the review")
        }
        Command::Resume { .. } => Some("older commits and a closed item's history may be missing"),
        Command::Near { .. } => Some("older commits for this path may be missing"),
        Command::New { .. } | Command::Adopt { .. } => {
            Some("older closed items may be missing, so an ID could be reused")
        }
        _ => None,
    };
    if let Some(hidden) = hidden
        && let Some(warning) = check::shallow_warning(&git, hidden)?
    {
        warn(&[warning]);
    }

    let code = match cli.command {
        Command::Init => {
            let init = workspace.init()?;
            emit(&output::init(&init, workspace.root(), json))
        }
        Command::New {
            title,
            area,
            owner,
            description,
        } => {
            let area = match area {
                Some(area) => area,
                None => workspace
                    .area_for(&cwd)
                    .or_else(|| {
                        workspace
                            .root()
                            .file_name()
                            .and_then(|name| normalize_area(&name.to_string_lossy()))
                    })
                    .unwrap_or_else(|| "misc".to_owned()),
            };
            let item =
                workspace.create_item(&git, &area, &title, &owner, description.as_deref())?;
            emit(&output::new_item(&item, json))
        }
        Command::Ls { area, done, limit } => {
            let items = workspace.load_items()?;
            if done {
                let history = ItemsHistory::read(&git, None)?;
                let closed = list::closed_items(items.as_ref(), &history, area.as_deref());
                emit(&output::ls_done(&closed, limit, json))
            } else {
                let scan = workspace.scan();
                warn(&scan.warnings);
                let open = list::open_items(items.as_ref(), &scan.anchors, area.as_deref());
                emit(&output::ls_open(&open, limit, json))
            }
        }
        Command::Show {
            id,
            all_history,
            trailers,
            limit,
        } => {
            let id = parse_id(&id)?;
            let items = workspace.query_items(&git)?;
            if trailers {
                if workspace.item_path(&id).exists()
                    || items.as_ref().is_some_and(|items| items.contains(&id))
                {
                    return Err(Error::Invalid(format!(
                        "{id} is still open, close it and commit the deletion before exporting trailers"
                    )));
                }
                let closed = ItemsHistory::read_item(&git, &id)?
                    .closed_item(&id)
                    .ok_or_else(|| Error::Invalid(format!(
                        "no recorded closure for {id}, run this on the branch that committed the deletion"
                    )))?;
                return Ok(emit(&output::closure_trailers(&closed.item, json)));
            }
            let scan = workspace.scan();
            warn(&scan.warnings);
            let history = (!all_history).then_some(DEFAULT_HISTORY);
            let report = show::build(&id, items.as_ref(), &scan.anchors, &git, history)?
                .ok_or_else(|| Error::Invalid(format!("no item {id}")))?;
            emit(&output::show(&report, limit, json))
        }
        Command::Why { location, explain } => {
            let (path, line) = parse_location(&location, workspace.root())?;
            let items = workspace.query_items(&git)?;
            let report = if explain {
                why::explain(&git, items.as_ref(), workspace.root(), &path, line)?
            } else {
                why::trace(&git, items.as_ref(), workspace.root(), &path, line)?
            };
            emit(&output::why(&report, json, explain))
        }
        Command::Review {
            base,
            committed,
            limit,
        } => {
            let report = review::build(
                &workspace,
                &git,
                review::Options {
                    base: base.as_deref(),
                    committed,
                },
            )?;
            warn(&report.warnings);
            emit(&output::review(&report, limit, json))
        }
        Command::Resume { id, limit } => {
            let id = match id {
                Some(text) => parse_id(&text)?,
                None => {
                    let branch = git.current_branch()?.ok_or_else(|| {
                        Error::Invalid(
                            "pass an item id or run this on a branch named <id>-topic".into(),
                        )
                    })?;
                    hook::branch_id(&branch).ok_or_else(|| {
                        Error::Invalid(format!(
                            "branch {branch:?} does not start with an item id; \
                             pass an item id or use a branch named <id>-topic"
                        ))
                    })?
                }
            };
            let items = workspace.query_items(&git)?;
            let scan = workspace.scan();
            warn(&scan.warnings);
            let report = show::build(
                &id,
                items.as_ref(),
                &scan.anchors,
                &git,
                Some(DEFAULT_HISTORY),
            )?
            .ok_or_else(|| Error::Invalid(format!("no item {id}")))?;
            emit(&output::resume(&report, limit, json))
        }
        Command::Near { target, limit } => {
            let (path, line) = parse_near_target(&target, workspace.root())?;
            let report = near::build(&workspace, &git, &path, line)?;
            warn(&report.warnings);
            emit(&output::near(&report, limit, json))
        }
        Command::Adopt {
            path,
            area,
            write,
            text,
            verbose,
        } => {
            let path = match path {
                Some(text) => parse_adopt_path(&text, workspace.root(), &cwd)?,
                None => None,
            };
            let report = adopt::run(
                &workspace,
                &git,
                adopt::Options {
                    path: path.as_deref(),
                    area: area.as_deref(),
                    write,
                    text,
                },
            )?;
            warn(&report.warnings);
            let count = report.binaries.len();
            if count > 0 {
                let noun = if count == 1 { "file" } else { "files" };
                if verbose {
                    eprintln!("tonka: skipped {count} binary {noun}:");
                    for path in &report.binaries {
                        eprintln!("  {path}");
                    }
                } else {
                    eprintln!("tonka: skipped {count} binary {noun} (use --verbose for paths)");
                }
            }
            emit(&output::adopt(&report, json))
        }
        Command::Done { id, discard } => {
            let id = parse_id(&id)?;
            let closed = if discard {
                workspace.discard_item(&id)?
            } else {
                workspace.close_item(&id)?
            };
            match closed {
                Closed::Closed(item) => emit(&output::done(&item, json)),
                Closed::AnchorsLeft(anchors) => {
                    let message = output::anchors_left_message(&id, &anchors);
                    return Ok(failure(json, "anchors_left", &[message]));
                }
                Closed::Warnings(warnings) => {
                    let mut messages = vec![format!(
                        "cannot close {id}, the scan could not read every file:"
                    )];
                    messages.extend(warnings.iter().map(|warning| format!("warning: {warning}")));
                    return Ok(failure(json, "scan_warnings", &messages));
                }
                Closed::Uncommitted { modified } => {
                    let reason = if modified {
                        "has uncommitted changes"
                    } else {
                        "is not recorded in HEAD"
                    };
                    return Ok(failure(
                        json,
                        "uncommitted_item",
                        &[
                            format!("cannot close {id}, {FILE_NAME}/{id} {reason}"),
                            format!(
                                "commit it first to keep its text, or run `tonka done {id} --discard` to discard it"
                            ),
                        ],
                    ));
                }
            }
        }
        Command::Lint {
            changed,
            base,
            format,
            all_history,
        } => {
            let options = check::Options {
                changed,
                base: base.as_deref(),
                all_history,
            };
            let report = check::run(&workspace, &git, options)?;
            print_lint(&report, format, json)
        }
        Command::Hook { command } => match command {
            HookCommand::Install { force } => {
                let installed = hook::install(&git, force)?;
                emit(&output::hook_installed(&installed, workspace.root(), json))
            }
            HookCommand::CommitMsg { file } => {
                hook::commit_msg(&workspace, &git, &cwd.join(file))?;
                ExitCode::SUCCESS
            }
        },
        Command::Help { .. } => unreachable!("handled above"),
    };
    Ok(code)
}

fn print_lint(report: &check::Report, format: Format, json: bool) -> ExitCode {
    let text = match (json, format) {
        (true, _) => output::lint_json(&report.problems, report.incomplete_history.as_deref()),
        (false, Format::Text) => output::lint_text(&report.problems),
        (false, Format::Github) => output::lint_github(&report.problems),
    };
    let output_status = emit(&text);
    if output_status != ExitCode::SUCCESS {
        return output_status;
    }
    if !report.problems.is_empty() {
        let noun = if report.problems.len() == 1 {
            "problem"
        } else {
            "problems"
        };
        eprintln!("tonka: {} {noun}", report.problems.len());
    }
    if let Some(diagnostic) = &report.incomplete_history {
        eprintln!("tonka: {diagnostic}");
        return ExitCode::from(EXIT_ERROR);
    }
    if !report.problems.is_empty() {
        return ExitCode::from(EXIT_PROBLEMS);
    }
    ExitCode::SUCCESS
}

/// `tonka help agents` prints the agent guide. Anything else is passed to
/// clap as `tonka <topic> --help`.
fn help(topic: &[String], json: bool) -> ExitCode {
    if topic == ["agents"] {
        return emit(output::AGENT_GUIDE);
    }
    let args = std::iter::once("tonka")
        .chain(topic.iter().map(String::as_str))
        .chain(std::iter::once("--help"));
    match Cli::try_parse_from(args) {
        Err(err) => clap_error(&err, json),
        Ok(_) => ExitCode::SUCCESS,
    }
}

fn parse_id(text: &str) -> Result<Id, Error> {
    Id::parse(text).ok_or_else(|| Error::Invalid(format!("invalid id {text:?}")))
}

/// Resolves an absolute path inside the repository, following symlinks so a
/// temp directory such as macOS `/var` matches git's `/private/var`.
fn relative_to_root(candidate: &Path, root: &Path) -> Result<PathBuf, Error> {
    // TODO(core-twmd): Share path handling and document each command's base.
    if !candidate.is_absolute() {
        return Ok(candidate.to_path_buf());
    }
    // Each side resolves on its own: a missing target must not downgrade the
    // root to its unresolved spelling, or Windows short names stop matching.
    let (root, candidate) = (resolve_path(root), resolve_path(candidate));
    let relative = candidate
        .strip_prefix(&root)
        .map_err(|_| Error::Invalid("path is outside the repository".into()))?;
    if relative
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return Err(Error::Invalid("path is outside the repository".into()));
    }
    Ok(relative.to_path_buf())
}

/// Drops `.` and folds `..` without reading the filesystem.
fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The canonical spelling of a path, following symlinks. A path that does not
/// exist yet resolves through its deepest existing ancestor, so a missing file
/// still compares equal through symlinks and Windows short names.
fn resolve_path(path: &Path) -> PathBuf {
    let folded = normalize_lexical(path);
    let mut prefix = folded.as_path();
    let mut missing: Vec<&std::ffi::OsStr> = Vec::new();
    loop {
        if let Ok(canonical) = std::fs::canonicalize(prefix) {
            let mut out = canonical;
            for part in missing.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (prefix.file_name(), prefix.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name);
                prefix = parent;
            }
            _ => return folded,
        }
    }
}

/// Normalizes an adopt target. A relative path resolves from the current
/// directory, so `.` inside a subfolder means that subfolder. No target and
/// `.` at the root both mean the whole repository.
fn parse_adopt_path(text: &str, root: &Path, cwd: &Path) -> Result<Option<String>, Error> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let normalized = text.replace('\\', "/");
    let candidate = Path::new(&normalized);
    let absolute = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        cwd.join(candidate)
    };
    let relative = relative_to_root(&absolute, root)?;
    let path = relative.to_string_lossy().replace('\\', "/");
    if path.is_empty() || path == "." {
        return Ok(None);
    }
    if !root.join(&path).exists() {
        return Err(Error::Invalid(format!("path {path:?} does not exist")));
    }
    Ok(Some(path))
}

/// Splits an optional `:line` suffix and normalizes a path inside the repo.
fn parse_near_target(text: &str, root: &Path) -> Result<(String, Option<u64>), Error> {
    if text.trim().is_empty() {
        return Err(Error::Invalid(
            "expected a path, optionally followed by :line".into(),
        ));
    }
    let (path, line) = match text.rsplit_once(':') {
        Some((path, suffix))
            if !path.is_empty()
                && !suffix.is_empty()
                && suffix.chars().all(|c| c.is_ascii_digit()) =>
        {
            let line: u64 = suffix
                .parse()
                .map_err(|_| Error::Invalid(format!("invalid line number {suffix:?}")))?;
            if line == 0 {
                return Err(Error::Invalid("line numbers start at 1".into()));
            }
            (path, Some(line))
        }
        _ => (text, None),
    };
    let normalized = path.replace('\\', "/");
    let normalized = normalized.strip_prefix("./").unwrap_or(&normalized);
    if normalized.split('/').any(|component| component == "..") {
        return Err(Error::Invalid("path is outside the repository".into()));
    }
    let candidate = Path::new(normalized);
    let relative = relative_to_root(candidate, root)?;
    let path = relative.to_string_lossy().replace('\\', "/");
    if path.is_empty() || path == "." {
        return Err(Error::Invalid(
            "expected a path, optionally followed by :line".into(),
        ));
    }
    Ok((path, line))
}

/// Splits `file:line` and returns a path relative to `root` when possible.
fn parse_location(text: &str, root: &Path) -> Result<(String, u64), Error> {
    let (path, line) = text
        .rsplit_once(':')
        .ok_or_else(|| Error::Invalid(format!("expected file:line, got {text:?}")))?;
    let line: u64 = line
        .parse()
        .map_err(|_| Error::Invalid(format!("invalid line number {line:?}")))?;
    if line == 0 {
        return Err(Error::Invalid("line numbers start at 1".into()));
    }
    let path = path.replace('\\', "/");
    let path = path.strip_prefix("./").unwrap_or(&path);
    let path = Path::new(path);
    let relative = if path.is_absolute() {
        path.strip_prefix(root).unwrap_or(path)
    } else {
        path
    };
    Ok((relative.to_string_lossy().replace('\\', "/"), line))
}

/// Writes data to stdout. A closed pipe (`tonka lint | head`) is not an error.
fn emit(text: &str) -> ExitCode {
    write_output(io::stdout().lock(), text)
}

fn write_output(mut stdout: impl Write, text: &str) -> ExitCode {
    if let Err(err) = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
        && err.kind() != io::ErrorKind::BrokenPipe
    {
        eprintln!("tonka: cannot write output: {err}");
        return ExitCode::from(EXIT_ERROR);
    }
    ExitCode::SUCCESS
}

fn warn(warnings: &[String]) {
    for warning in warnings {
        eprintln!("tonka: warning: {warning}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_errors_fail_except_for_closed_pipes() {
        struct Sink(io::ErrorKind);
        impl Write for Sink {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(self.0.into())
            }
        }
        let failed = ExitCode::from(2);
        assert_eq!(write_output(&mut [0u8; 1][..], "abc"), failed);
        assert_eq!(write_output(Sink(io::ErrorKind::Other), "ok"), failed);
        assert_eq!(
            write_output(Sink(io::ErrorKind::BrokenPipe), "ok"),
            ExitCode::SUCCESS
        );
    }

    /// A missing file still resolves through the real folder it belongs to,
    /// so a Windows short name on the root side does not break the match.
    #[test]
    fn a_missing_target_resolves_through_its_existing_ancestor() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("web")).unwrap();
        let canonical = std::fs::canonicalize(dir.path()).unwrap();

        let missing = dir
            .path()
            .join("web")
            .join("..")
            .join("nope")
            .join("file.ts");
        assert_eq!(
            resolve_path(&missing),
            canonical.join("nope").join("file.ts")
        );
    }

    /// `.` is the current folder, `..` may stay inside and the root still
    /// means the whole repository.
    #[test]
    fn adopt_targets_resolve_from_the_current_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("api")).unwrap();
        std::fs::create_dir_all(root.join("web/src")).unwrap();
        std::fs::write(root.join("api/code.rs"), "").unwrap();
        std::fs::write(root.join("web/src/app.ts"), "").unwrap();
        let web = root.join("web");

        let target = |text: &str, cwd: &Path| parse_adopt_path(text, root, cwd).unwrap();

        assert_eq!(target(".", root), None);
        assert_eq!(target("./", root), None);
        assert_eq!(target("", root), None);
        assert_eq!(target(".", &web).as_deref(), Some("web"));
        assert_eq!(target("./", &web).as_deref(), Some("web"));
        assert_eq!(target("src", &web).as_deref(), Some("web/src"));
        assert_eq!(target("../api", &web).as_deref(), Some("api"));
        assert_eq!(target("api/../web", root).as_deref(), Some("web"));

        let absolute = root.join("api");
        let absolute = absolute.to_str().unwrap();
        assert_eq!(target(absolute, &web).as_deref(), Some("api"));

        assert_eq!(
            parse_adopt_path("nope", root, &web)
                .unwrap_err()
                .to_string(),
            "path \"web/nope\" does not exist"
        );
        assert_eq!(
            parse_adopt_path("../../..", root, &web)
                .unwrap_err()
                .to_string(),
            "path is outside the repository"
        );
    }
}

//! The `tonka` command line. Argument parsing, output and exit codes live
//! here. Everything else is in `tonka-core`.

mod output;

use std::collections::HashSet;
use std::env;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use tonka_core::Error;
use tonka_core::changes;
use tonka_core::git::{Commit, Git, ShellGit};
use tonka_core::history::{DEFAULT_HISTORY, ItemsHistory};
use tonka_core::hook;
use tonka_core::id::{Id, normalize_area};
use tonka_core::items::FILE_NAME;
use tonka_core::lint::{self, Problem};
use tonka_core::list;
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
    },
    /// Follow git blame and the Work: trailer back to the item behind a line.
    Why {
        /// `file:line`, relative to the repo root or absolute.
        location: String,
    },
    /// Close an item. Fails while anchors still point to it.
    Done { id: String },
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
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("tonka: {err}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, Error> {
    if let Command::Help { topic } = &cli.command {
        return Ok(help(topic));
    }

    let cwd = env::current_dir()
        .map_err(|err| Error::Invalid(format!("cannot read the current directory: {err}")))?;
    let workspace = Workspace::discover(&cwd, &ShellGit::new(&cwd))?;
    let git = ShellGit::new(workspace.root());
    let json = cli.json;

    match cli.command {
        Command::Init => {
            let init = workspace.init()?;
            emit(&output::init(&init, workspace.root(), json));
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
            emit(&output::new_item(&item, json));
        }
        Command::Ls { area, done } => {
            let items = workspace.load_items()?;
            if done {
                let history = ItemsHistory::read(&git, None)?;
                let closed = list::closed_items(items.as_ref(), &history, area.as_deref());
                emit(&output::ls_done(&closed, json));
            } else {
                let scan = workspace.scan();
                warn(&scan.warnings);
                let open = list::open_items(items.as_ref(), &scan.anchors, area.as_deref());
                emit(&output::ls_open(&open, json));
            }
        }
        Command::Show {
            id,
            all_history,
            trailers,
        } => {
            let id = parse_id(&id)?;
            let items = workspace.load_items()?;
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
                emit(&output::closure_trailers(&closed.item, json));
                return Ok(ExitCode::SUCCESS);
            }
            let scan = workspace.scan();
            warn(&scan.warnings);
            let history = (!all_history).then_some(DEFAULT_HISTORY);
            let report = show::build(&id, items.as_ref(), &scan.anchors, &git, history)?
                .ok_or_else(|| Error::Invalid(format!("no item {id}")))?;
            emit(&output::show(&report, json));
        }
        Command::Why { location } => {
            let (path, line) = parse_location(&location, workspace.root())?;
            let items = workspace.load_items()?;
            let report = why::trace(&git, items.as_ref(), &path, line)?;
            emit(&output::why(&report, json));
        }
        Command::Done { id } => {
            let id = parse_id(&id)?;
            match workspace.close_item(&id)? {
                Closed::Closed(item) => emit(&output::done(&item, json)),
                Closed::AnchorsLeft(anchors) => {
                    eprint!("{}", output::anchors_left(&id, &anchors));
                    return Ok(ExitCode::from(EXIT_ERROR));
                }
                Closed::Warnings(warnings) => {
                    eprintln!("tonka: cannot close {id}, the scan could not read every file:");
                    for warning in warnings {
                        eprintln!("tonka: warning: {warning}");
                    }
                    return Ok(ExitCode::from(EXIT_ERROR));
                }
            }
        }
        Command::Lint {
            changed,
            base,
            format,
            all_history,
        } => {
            return run_lint(
                &workspace,
                &git,
                changed,
                base.as_deref(),
                format,
                all_history,
                json,
            );
        }
        Command::Hook { command } => match command {
            HookCommand::Install { force } => {
                let installed = hook::install(&git, force)?;
                emit(&output::hook_installed(&installed, workspace.root(), json));
            }
            HookCommand::CommitMsg { file } => {
                hook::commit_msg(&workspace, &git, &cwd.join(file))?;
            }
        },
        Command::Help { .. } => unreachable!("handled above"),
    }
    Ok(ExitCode::SUCCESS)
}

fn run_lint(
    workspace: &Workspace,
    git: &dyn Git,
    changed: bool,
    base: Option<&str>,
    format: Format,
    all_history: bool,
    json: bool,
) -> Result<ExitCode, Error> {
    let items = workspace.load_items()?;
    let current_open: HashSet<Id> = items
        .iter()
        .flat_map(|items| items.items())
        .map(|(_, item)| item.id.clone())
        .collect();

    let (mut problems, commits, known) = if changed {
        let base = changes::resolve_base(git, base)?;
        let (merge_base, changed_lines) = changes::changed_since(git, &base)?;
        let base_open = changes::open_ids_with_removed(&current_open, &changed_lines);
        // Scanning every file is only needed when an item disappeared and its
        // anchors could be anywhere. For normal changes, scan the diff only.
        let scan = if base_open.difference(&current_open).next().is_some() {
            workspace.scan()
        } else {
            workspace.scan_paths(&changed_lines.paths())
        };
        let mut problems = lint::lint(items.as_ref(), &scan.anchors);
        add_scan_warnings(&mut problems, &scan.warnings);
        problems = lint::only_changed(problems, &changed_lines, &base_open, &current_open);
        let commits = git.log(Some(&format!("{merge_base}..HEAD")), None)?;
        let known = known_for_changed(git, &current_open, &base_open, &commits)?;
        (problems, commits, known)
    } else {
        let scan = workspace.scan();
        let mut problems = lint::lint(items.as_ref(), &scan.anchors);
        add_scan_warnings(&mut problems, &scan.warnings);
        let commits = git.log(None, (!all_history).then_some(DEFAULT_HISTORY))?;
        let mut known = current_open.clone();
        known.extend(ItemsHistory::read(git, None)?.ever_added());
        (problems, commits, known)
    };

    problems.extend(lint::lint_trailers(&commits, &known));

    let text = match (json, format) {
        (true, _) => output::lint_json(&problems),
        (false, Format::Text) => output::lint_text(&problems),
        (false, Format::Github) => output::lint_github(&problems),
    };
    emit(&text);
    if problems.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    let noun = if problems.len() == 1 {
        "problem"
    } else {
        "problems"
    };
    eprintln!("tonka: {} {noun}", problems.len());
    Ok(ExitCode::from(EXIT_PROBLEMS))
}

fn add_scan_warnings(problems: &mut Vec<Problem>, warnings: &[String]) {
    for warning in warnings {
        problems.push(Problem {
            path: FILE_NAME.to_owned(),
            line: 0,
            column: 0,
            rule: lint::rule::SCAN_WARNING,
            id: None,
            message: warning.clone(),
        });
    }
}

/// Check file history and paired squash trailers only for unresolved links.
fn known_for_changed(
    git: &dyn Git,
    current: &HashSet<Id>,
    base: &HashSet<Id>,
    commits: &[Commit],
) -> Result<HashSet<Id>, Error> {
    let mut known = current.clone();
    known.extend(base.iter().cloned());
    if commits
        .iter()
        .flat_map(|commit| &commit.work)
        .filter_map(|value| Id::parse(value))
        .any(|id| !known.contains(&id))
    {
        known.extend(ItemsHistory::read(git, None)?.ever_added());
    }
    Ok(known)
}

/// `tonka help agents` prints the agent guide. Anything else is passed to
/// clap as `tonka <topic> --help`.
fn help(topic: &[String]) -> ExitCode {
    if topic == ["agents"] {
        emit(output::AGENT_GUIDE);
        return ExitCode::SUCCESS;
    }
    let args = std::iter::once("tonka")
        .chain(topic.iter().map(String::as_str))
        .chain(std::iter::once("--help"));
    match Cli::try_parse_from(args) {
        Err(err) => {
            let _ = err.print();
            ExitCode::from(if err.use_stderr() { EXIT_ERROR } else { 0 })
        }
        Ok(_) => ExitCode::SUCCESS,
    }
}

fn parse_id(text: &str) -> Result<Id, Error> {
    Id::parse(text).ok_or_else(|| Error::Invalid(format!("invalid id {text:?}")))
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
fn emit(text: &str) {
    let mut stdout = io::stdout().lock();
    if let Err(err) = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
        && err.kind() != io::ErrorKind::BrokenPipe
    {
        eprintln!("tonka: cannot write output: {err}");
    }
}

fn warn(warnings: &[String]) {
    for warning in warnings {
        eprintln!("tonka: warning: {warning}");
    }
}

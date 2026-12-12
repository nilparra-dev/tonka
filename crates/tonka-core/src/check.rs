//! The work behind `tonka lint`: load the items, scan the code, run every rule
//! and check the trailers against the history. The CLI and the perf example
//! call this module, so the measured path is the one users run.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::changes::{self, ChangedLines};
use crate::git::{Commit, Git};
use crate::history::{DEFAULT_HISTORY, ItemsHistory};
use crate::id::Id;
use crate::items::{FILE_NAME, Items};
use crate::lint::{self, Problem};
use crate::workspace::Workspace;
use crate::{Error, Result};

/// What to check. `changed` limits the work to the diff against `base`;
/// `all_history` reads every commit for trailers instead of the latest ones.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    pub changed: bool,
    pub base: Option<&'a str>,
    pub all_history: bool,
}

/// How long each stage took. Zero for stages a mode does not run, so the perf
/// example can print one line for both modes without guessing.
#[derive(Clone, Debug, Default)]
pub struct Timings {
    pub items: Duration,
    pub base: Duration,
    pub diff: Duration,
    pub base_items: Duration,
    pub scan: Duration,
    pub rules: Duration,
    pub filter: Duration,
    pub log: Duration,
    pub known: Duration,
    pub trailers: Duration,
    pub total: Duration,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub problems: Vec<Problem>,
    /// A diagnostic instead of a problem when a shallow clone cannot tell
    /// whether a valid `Work:` trailer ever named an item. The caller prints
    /// it and exits with the environment error code: the answer is unknown,
    /// not wrong.
    pub incomplete_history: Option<String>,
    /// Valid anchors in all scanned files, before line filtering.
    pub anchors: usize,
    /// Files with changed lines. Zero when `changed` is false.
    pub changed_paths: usize,
    pub timings: Timings,
}

/// Runs every check and returns the problems in output order. The items are
/// read even when there is no `TONKA/` directory, because anchors then all
/// point to nothing.
pub fn run(workspace: &Workspace, git: &dyn Git, options: Options<'_>) -> Result<Report> {
    let total = Instant::now();

    let start = Instant::now();
    let items = workspace.load_items()?;
    let mut timings = Timings {
        items: start.elapsed(),
        ..Timings::default()
    };
    let current_open: HashSet<Id> = items
        .iter()
        .flat_map(|items| items.items())
        .map(|(_, item)| item.id.clone())
        .collect();

    let (mut problems, commits, known, anchors, changed_paths) = if options.changed {
        let start = Instant::now();
        let base = with_shallow_hint(git, changes::resolve_base(git, options.base))?;
        timings.base = start.elapsed();

        let start = Instant::now();
        let (merge_base, changed_lines) =
            with_shallow_hint(git, changes::changed_since(git, &base, workspace.root()))?;
        timings.diff = start.elapsed();

        let start = Instant::now();
        let base_open = changes::open_ids_with_removed(&current_open, &changed_lines);
        let touched_items = touched_items(items.as_ref(), &changed_lines);
        timings.base_items = start.elapsed();

        // Scanning every file is only needed when an item disappeared and its
        // anchors could be anywhere. For normal changes, scan the diff only.
        let start = Instant::now();
        let paths = changed_lines.paths();
        let scan = if !base_open.is_subset(&current_open) {
            workspace.scan()
        } else {
            workspace.scan_paths(&paths)
        };
        timings.scan = start.elapsed();

        let start = Instant::now();
        let mut problems = scan_problems(items.as_ref(), &scan);
        timings.rules = start.elapsed();

        let start = Instant::now();
        problems = lint::only_changed_with_touched_items(
            problems,
            &changed_lines,
            &base_open,
            &current_open,
            &touched_items,
        );
        timings.filter = start.elapsed();

        let start = Instant::now();
        let commits = git.log(Some(&format!("{merge_base}..HEAD")), None)?;
        timings.log = start.elapsed();

        let start = Instant::now();
        let known = known_for_changed(git, current_open, &changed_lines, &commits)?;
        timings.known = start.elapsed();

        let anchors = scan.anchors.len();
        (problems, commits, known, anchors, paths.len())
    } else {
        let start = Instant::now();
        let scan = workspace.scan();
        timings.scan = start.elapsed();

        let start = Instant::now();
        let problems = scan_problems(items.as_ref(), &scan);
        timings.rules = start.elapsed();

        let start = Instant::now();
        let commits = git.log(None, (!options.all_history).then_some(DEFAULT_HISTORY))?;
        timings.log = start.elapsed();

        let start = Instant::now();
        let mut known = current_open;
        known.extend(ItemsHistory::read(git, None)?.ever_added());
        timings.known = start.elapsed();

        let anchors = scan.anchors.len();
        (problems, commits, known, anchors, 0)
    };

    let start = Instant::now();
    problems.extend(lint::lint_trailers(&commits, &known));
    timings.trailers = start.elapsed();

    // A shallow clone has no old commits, so it cannot tell "this ID never
    // existed" from "its history was never fetched". Keep the real problems
    // and report the unverifiable trailers separately, for exit code 2.
    let incomplete_history = incomplete_history(git, &mut problems)?;
    timings.total = total.elapsed();

    Ok(Report {
        problems,
        incomplete_history,
        anchors,
        changed_paths,
        timings,
    })
}

/// A warning for commands that answer from history, or `None` when the clone
/// is complete. `missing` says what a shallow clone hides from that command.
pub fn shallow_warning(git: &dyn Git, missing: &str) -> Result<Option<String>> {
    if !git.is_shallow()? {
        return Ok(None);
    }
    Ok(Some(format!(
        "this is a shallow clone, so {missing}; run `git fetch --unshallow` or fetch the \
         full history (`fetch-depth: 0` in CI)"
    )))
}

/// Either the base itself or the common ancestor may be outside the clone.
pub(crate) fn with_shallow_hint<T>(git: &dyn Git, result: Result<T>) -> Result<T> {
    if let Err(Error::Invalid(message)) = &result
        && let Some(hint) = shallow_warning(git, "the base or common ancestor may be missing")?
    {
        return Err(Error::invalid(format!("{message}; {hint}")));
    }
    result
}

/// Replaces the "never an item" verdicts of a shallow clone with one
/// diagnostic. Only `Work:` trailers whose value is a syntactically valid ID
/// are affected: a malformed trailer stays a normal problem.
fn incomplete_history(git: &dyn Git, problems: &mut Vec<Problem>) -> Result<Option<String>> {
    let unverified: Vec<&Problem> = problems
        .iter()
        .filter(|problem| problem.rule == lint::rule::UNKNOWN_TRAILER && problem.id.is_some())
        .collect();
    if unverified.is_empty() || !git.is_shallow()? {
        return Ok(None);
    }

    let listed = unverified
        .iter()
        .map(|problem| {
            let id = problem.id.as_ref().expect("filtered on an id");
            format!("{id} (commit {})", problem.path)
        })
        .collect::<Vec<_>>()
        .join(", ");
    let noun = if unverified.len() == 1 {
        "trailer"
    } else {
        "trailers"
    };
    problems
        .retain(|problem| !(problem.rule == lint::rule::UNKNOWN_TRAILER && problem.id.is_some()));
    Ok(Some(format!(
        "history is incomplete: this is a shallow clone, so the Work: {noun} {listed} could \
         not be checked against the full items history; run `git fetch --unshallow` or fetch \
         the full history (`fetch-depth: 0` in CI)"
    )))
}

/// The current IDs of the touched item files, which may hold a duplicate of
/// another item's ID.
fn touched_items(items: Option<&Items>, changed: &ChangedLines) -> HashSet<Id> {
    items
        .map(|items| {
            items
                .items()
                .filter(|(file, item)| {
                    let path = format!("{FILE_NAME}/{file}");
                    changed.touches(&path) && changed.old_item_id(&path) != Some(&item.id)
                })
                .map(|(_, item)| item.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn scan_problems(items: Option<&Items>, scan: &crate::scan::Scan) -> Vec<Problem> {
    let mut problems = lint::lint(items, &scan.anchors);
    if !scan.malformed.is_empty() {
        problems.extend(lint::malformed_anchors(items, scan));
        problems.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    }
    for warning in &scan.warnings {
        problems.push(Problem {
            path: FILE_NAME.to_owned(),
            line: 0,
            column: 0,
            rule: lint::rule::SCAN_WARNING,
            id: None,
            message: warning.clone(),
        });
    }
    problems
}

/// A file name alone is enough to recheck possibly orphaned anchors, but it
/// doesn't prove a valid item ever existed. Only trust parsed item lines here.
fn known_for_changed(
    git: &dyn Git,
    mut known: HashSet<Id>,
    changed: &ChangedLines,
    commits: &[Commit],
) -> Result<HashSet<Id>> {
    known.extend(changed.old_item_ids().cloned());
    let needs_history = commits
        .iter()
        .flat_map(|commit| &commit.work)
        .filter_map(|value| Id::parse(value))
        .any(|id| !known.contains(&id));
    if needs_history {
        // One history read for the whole range, including squashed items and
        // items whose file name did not match their ID.
        known.extend(ItemsHistory::read(git, None)?.ever_added());
    }
    Ok(known)
}

//! Text and JSON output. Both are a contract with agents and scripts
//! (ADR-0006): any change here has to show up in a reviewed snapshot diff.
//! Every JSON document carries `"schema": 1`.

use std::fmt::Write;
use std::path::Path;

use serde_json::{Value, json};
use tonka_core::Error;
use tonka_core::adopt::Report as AdoptReport;
use tonka_core::git::Commit;
use tonka_core::history::ClosedItem;
use tonka_core::hook::Installed;
use tonka_core::id::Id;
use tonka_core::items::Item;
use tonka_core::lint::Problem;
use tonka_core::list::OpenItem;
use tonka_core::near::{Reason as NearReason, Report as NearReport};
use tonka_core::review::{ItemChange, Report as ReviewReport};
use tonka_core::scan::Anchor;
use tonka_core::show::Report;
use tonka_core::why::Evidence;

const SCHEMA: u32 = 1;

pub fn doctor(
    binary: &Path,
    root: &Path,
    report: &tonka_core::doctor::Report,
    json: bool,
) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let binary = binary.to_string_lossy();
    let root = root.to_string_lossy();
    let path = report.hook_path.as_deref().map(Path::to_string_lossy);
    if json {
        return to_line(json!({
            "schema": SCHEMA,
            "binary": binary,
            "version": version,
            "revision": option_env!("TONKA_REVISION"),
            "root": root,
            "git": {"version": report.git_version, "repository": report.repository},
            "shallow": report.shallow,
            "format": report.format,
            "hook": {"path": path, "status": report.hook_status},
            "issues": report.issues,
        }));
    }
    let mut text = format!("binary: {binary}\nversion: {version}\nroot: {root}\n");
    let _ = writeln!(
        text,
        "git: {}",
        report.git_version.as_deref().unwrap_or("not found")
    );
    let _ = writeln!(text, "repository: {}", report.repository);
    let _ = writeln!(
        text,
        "shallow: {}",
        report.shallow.map_or("unknown".into(), |v| v.to_string())
    );
    let _ = writeln!(
        text,
        "format: {}",
        report.format.as_deref().unwrap_or("missing or invalid")
    );
    let _ = write!(text, "commit-msg: {}", report.hook_status);
    if let Some(path) = path {
        let _ = write!(text, " ({path})");
    }
    text.push('\n');
    for issue in &report.issues {
        let _ = writeln!(text, "issue: {issue}");
    }
    text
}

/// Stable code for an error from `tonka-core`, for `--json`. Scripts branch on
/// this instead of the message, which is for people.
pub fn error_code(error: &Error) -> &'static str {
    match error {
        Error::Io { .. } => "io_error",
        Error::Git(_) => "git_error",
        Error::Invalid(_) => "invalid_input",
    }
}

/// A JSON error document. Errors print one object on stdout, so a script can
/// read stdout as one document even when the command fails.
pub fn error_json(code: &str, message: &str) -> String {
    to_line(json!({
        "schema": SCHEMA,
        "error": error_fields(code, message),
    }))
}

fn error_fields(code: &str, message: &str) -> Value {
    json!({"code": code, "message": message})
}

/// `tonka help agents`. Agents read this once and then rely on it, so it is
/// part of the output contract too.
pub const AGENT_GUIDE: &str = "\
tonka tracks work in three places: TODO(<id>) comments in the code, one file
per open item in TONKA/, and \"Work: <id>\" trailers in commits.
An id is an area, a dash and 4 characters, like auth-7f3k.

tonka show <id> [--limit N]  title, description, anchors (file:line), commits
tonka why <file:line>        items linked to the commit; --explain checks line anchors
tonka review [--base REF]    includes local changes; --committed for HEAD only
tonka review --trailers      export the closures a squash would lose against --base REF
tonka resume [id]            title, description, anchors and commits; --limit N
tonka near <path[:line]>     items anchored in the file and commits that touched it
tonka adopt [path]           plain TODOs in comments to items; --area A; --write
tonka ls [--area A]          open items: id, anchor count, title, owners
tonka ls --done              closed items: id, closing commit, title, owners
tonka init                   create TONKA/ and add the work-tracking line to AGENTS.md
tonka doctor                 check the binary, Git, TONKA/ and the commit-msg hook
tonka new \"title\" [--area A] create an item and print its id
tonka edit <id>              change --title, --desc or the list of --owner values
tonka done <id>              close a committed item once all anchors are gone
tonka reopen <id>            restore a committed closure with the same id
tonka lint [--changed]       check anchors, TONKA/ and trailers; exit 1 on problems

adopt paths resolve from the current folder; no path means the repo root.
adopt reads the comment syntax of the file's language, so a TODO in a string,
a regex or a doc comment stays. --text matches anywhere as plain text.
Use adopt --verbose to list skipped binaries. Preview IDs can change on write.
Use --limit N with near and review, or --limit 0 for counts only.

Commit the item with its `TODO(<id>): <step>` comments. Remove each comment
when its step is done. A closure is pending until you commit the deletion.
On a branch named <id>-topic, tonka hook install adds the trailer to commits.
Before a squash, put the output of `tonka review --base REF --trailers`
in one trailer block. Use `tonka show <id> --trailers` for a single item.
";

pub fn new_item(item: &Item, as_json: bool) -> String {
    if as_json {
        return to_line(json!({ "schema": SCHEMA, "id": item.id.as_str() }));
    }
    format!("{}\n", item.id)
}

pub fn init(report: &tonka_core::workspace::Init, root: &Path, as_json: bool) -> String {
    let items = report
        .items_path
        .strip_prefix(root)
        .unwrap_or(&report.items_path)
        .to_string_lossy()
        .replace('\\', "/");
    let agents = report
        .agents_path
        .strip_prefix(root)
        .unwrap_or(&report.agents_path)
        .to_string_lossy()
        .replace('\\', "/");
    if as_json {
        return to_line(json!({
            "schema": SCHEMA,
            "items": items,
            "agents": agents,
            "agents_changed": report.agents_changed,
        }));
    }
    let action = if report.agents_changed {
        "updated"
    } else {
        "kept"
    };
    format!(
        "ready {items}/\n{action} {agents}\nnext: tonka new \"First task\"\n      tonka hook install\n"
    )
}

fn first<T>(rows: &[T], limit: Option<usize>) -> &[T] {
    &rows[..limit.unwrap_or(rows.len()).min(rows.len())]
}

fn with_totals(value: Value, limit: Option<usize>, totals: Value) -> String {
    to_line(counted(value, limit, totals))
}

fn counted(mut value: Value, limit: Option<usize>, totals: Value) -> Value {
    if limit.is_some() {
        value["totals"] = totals;
    }
    value
}

fn remaining(shown: usize, total: usize) -> String {
    if shown == total {
        String::new()
    } else {
        format!("  ... {} more\n", total - shown)
    }
}

/// ```text
/// auth-7f3k  3  Passkey login  @nil
/// bill-2m9q  0  PDF invoices
/// ```
pub fn ls_open(items: &[OpenItem], limit: Option<usize>, as_json: bool) -> String {
    let total = items.len();
    let items = first(items, limit);
    if as_json {
        return with_totals(
            json!({
                "schema": SCHEMA,
                "items": items.iter().map(|o| {
                    let mut value = with_item_fields(json!({}), &o.item, "open");
                    value["anchors"] = json!(o.anchors);
                    value
                }).collect::<Vec<_>>(),
            }),
            limit,
            json!({"items": total}),
        );
    }
    let id_width = width(items.iter().map(|o| o.item.id.as_str().len()));
    let count_width = width(items.iter().map(|o| o.anchors.to_string().len()));
    items
        .iter()
        .map(|o| {
            format!(
                "{:<id_width$}  {:>count_width$}  {}\n",
                o.item.id.as_str(),
                o.anchors,
                title_and_owners(&o.item)
            )
        })
        .chain(std::iter::once(remaining(items.len(), total)))
        .collect()
}

/// ```text
/// bill-2m9q  d5d8341  PDF invoices
/// ```
pub fn ls_done(items: &[ClosedItem], limit: Option<usize>, as_json: bool) -> String {
    let total = items.len();
    let items = first(items, limit);
    if as_json {
        return with_totals(
            json!({
                "schema": SCHEMA,
                "items": items.iter().map(|c| {
                    let mut value = with_item_fields(json!({}), &c.item, "done");
                    value["commit"] = json!(c.hash);
                    value
                }).collect::<Vec<_>>(),
            }),
            limit,
            json!({"items": total}),
        );
    }
    let id_width = width(items.iter().map(|c| c.item.id.as_str().len()));
    let hash_width = width(items.iter().map(|c| c.hash.chars().count()));
    items
        .iter()
        .map(|c| {
            format!(
                "{:<id_width$}  {:<hash_width$}  {}\n",
                c.item.id.as_str(),
                c.hash,
                title_and_owners(&c.item)
            )
        })
        .chain(std::iter::once(remaining(items.len(), total)))
        .collect()
}

/// ```text
/// auth-7f3k open  Passkey login  @nil
///   Store WebAuthn credentials per user, fall back to password.
/// anchors 2
///   src/auth/webauthn.ts:42  TODO validate challenge before saving
///   src/db/schema.sql:120    TODO credentials table
/// commits 1
///   a1b2c3d add credentials model
/// ```
pub fn show(report: &Report, limit: Option<usize>, as_json: bool) -> String {
    if as_json {
        return with_totals(report_json(report, limit), limit, report_totals(report));
    }
    let mut out = String::new();
    let _ = write!(out, "{} {}", report.id, report.status.as_str());
    if let Some(item) = &report.item {
        let _ = writeln!(out, "  {}", title_and_owners(item));
        if let Some(description) = &item.description {
            let _ = writeln!(out, "  {description}");
        }
    } else {
        out.push('\n');
    }
    let _ = writeln!(out, "anchors {}", report.anchors.len());
    let anchors = first(&report.anchors, limit);
    out.push_str(&anchor_lines(anchors));
    out.push_str(&remaining(anchors.len(), report.anchors.len()));
    let _ = writeln!(out, "commits {}", report.commits.len());
    let commits = first(&report.commits, limit);
    for commit in commits {
        let _ = writeln!(out, "  {} {}", commit.hash, commit.subject);
    }
    out.push_str(&remaining(commits.len(), report.commits.len()));
    out
}

fn report_json(report: &Report, limit: Option<usize>) -> Value {
    let item = report.item.as_ref();
    json!({
        "schema": SCHEMA,
        "id": report.id.as_str(),
        "status": report.status.as_str(),
        "title": item.map(|i| i.title.as_str()),
        "owners": item.map_or(&[][..], |i| &i.owners[..]),
        "description": item.and_then(|i| i.description.as_deref()),
        "anchors": anchors_json(first(&report.anchors, limit)),
        "commits": first(&report.commits, limit).iter().map(commit_ref_json).collect::<Vec<_>>(),
    })
}

fn report_totals(report: &Report) -> Value {
    json!({"anchors": report.anchors.len(), "commits": report.commits.len()})
}

/// Plain TODOs to item IDs, as a plan or as applied changes.
pub fn adopt(report: &AdoptReport, as_json: bool) -> String {
    if as_json {
        return to_line(json!({
            "schema": SCHEMA,
            "write": report.write,
            "items": report.items.iter().map(|item| json!({
                "id": item.id.as_str(),
                "area": item.area,
                "title": item.title,
                "path": item.path,
                "line": item.line,
            })).collect::<Vec<_>>(),
            "files": report.files.iter().map(|file| json!({
                "path": file.path,
                "diff": file.diff,
            })).collect::<Vec<_>>(),
        }));
    }

    if report.items.is_empty() {
        return "no plain TODOs found\n".to_owned();
    }
    let verb = if report.write {
        "adopted"
    } else {
        "would adopt"
    };
    let item_noun = if report.items.len() == 1 {
        "item"
    } else {
        "items"
    };
    let file_noun = if report.files.len() == 1 {
        "file"
    } else {
        "files"
    };
    let mut out = format!(
        "{verb} {} {item_noun} in {} {file_noun}\n",
        report.items.len(),
        report.files.len()
    );
    for item in &report.items {
        let _ = writeln!(
            out,
            "  {}  {}:{}  {}",
            item.id, item.path, item.line, item.title
        );
    }
    if !report.write {
        for file in &report.files {
            out.push('\n');
            out.push_str(&file.diff);
            if !file.diff.ends_with('\n') {
                out.push('\n');
            }
        }
    }
    out
}

/// Work related to a path or line.
pub fn near(report: &NearReport, limit: Option<usize>, as_json: bool) -> String {
    let matches = first(&report.matches, limit);
    if as_json {
        return with_totals(
            json!({
                "schema": SCHEMA,
                "path": report.path,
                "line": report.line,
                "matches": matches.iter().map(|found| counted(json!({
                    "id": found.id.as_str(),
                    "status": found.status.as_str(),
                    "title": found.item.as_ref().map(|item| item.title.as_str()),
                    "reasons": first(&found.reasons, limit).iter().map(near_reason_json).collect::<Vec<_>>(),
                }), limit, json!({"reasons": found.reasons.len()}))).collect::<Vec<_>>(),
            }),
            limit,
            json!({"matches": report.matches.len()}),
        );
    }

    let mut out = String::new();
    match report.line {
        Some(line) => {
            let _ = writeln!(out, "{}:{}", report.path, line);
        }
        None => {
            let _ = writeln!(out, "{}", report.path);
        }
    }
    let _ = writeln!(out, "matches {}", report.matches.len());
    for found in matches {
        out.push('\n');
        let _ = write!(out, "{}  {}", found.id, found.status.as_str());
        if let Some(item) = &found.item {
            let _ = write!(out, "  {}", item.title);
        }
        out.push('\n');
        let reasons = first(&found.reasons, limit);
        for reason in reasons {
            match reason {
                NearReason::AnchorLine(anchor) | NearReason::AnchorFile(anchor) => {
                    let _ = writeln!(
                        out,
                        "  anchor {}:{}  {}",
                        anchor.path,
                        anchor.line,
                        anchor_label(anchor)
                    );
                }
                NearReason::Commit(commit) => {
                    let _ = writeln!(out, "  commit {} {}", commit.hash, commit.subject);
                }
            }
        }
        out.push_str(&remaining(reasons.len(), found.reasons.len()));
    }
    if limit != Some(0) && matches.len() < report.matches.len() {
        let _ = writeln!(
            out,
            "\n... {} more matches",
            report.matches.len() - matches.len()
        );
    }
    out
}

fn near_reason_json(reason: &NearReason) -> Value {
    match reason {
        NearReason::AnchorLine(anchor) => anchor_json(anchor, Some("anchor-line")),
        NearReason::AnchorFile(anchor) => anchor_json(anchor, Some("anchor-file")),
        NearReason::Commit(commit) => json!({
            "reason": "commit",
            "hash": commit.hash,
            "subject": commit.subject,
        }),
    }
}

/// The bounded context for a new session.
pub fn resume(report: &Report, limit: usize, as_json: bool) -> String {
    if as_json {
        let mut result = report_json(report, Some(limit));
        result["closed_by"] = report.closed.as_ref().map_or(
            Value::Null,
            |closed| json!({"hash": closed.hash, "subject": closed.subject}),
        );
        result["totals"] = report_totals(report);
        return to_line(result);
    }

    let mut out = String::new();
    let _ = write!(out, "{} {}", report.id, report.status.as_str());
    if let Some(item) = &report.item {
        let _ = write!(out, "  {}", title_and_owners(item));
    }
    out.push('\n');
    if let Some(description) = report
        .item
        .as_ref()
        .and_then(|item| item.description.as_deref())
    {
        let _ = writeln!(out, "  {description}");
    }
    if let Some(closed) = &report.closed {
        let _ = writeln!(out, "closed by {} {}", closed.hash, closed.subject);
    }
    let _ = writeln!(out, "anchors {}", report.anchors.len());
    let anchors = first(&report.anchors, Some(limit));
    out.push_str(&anchor_lines(anchors));
    if limit > 0 {
        out.push_str(&remaining(anchors.len(), report.anchors.len()));
    }
    let _ = writeln!(out, "commits {}", report.commits.len());
    let commits = first(&report.commits, Some(limit));
    for commit in commits {
        let _ = writeln!(out, "  {} {}", commit.hash, commit.subject);
    }
    if limit > 0 {
        out.push_str(&remaining(commits.len(), report.commits.len()));
    }
    out
}

/// ```text
/// auth-7f3k  Passkey login  (open)  a1b2c3d add credentials model
/// ```
pub fn why(report: &tonka_core::why::Report, as_json: bool, explain: bool) -> String {
    if as_json {
        return to_line(json!({
            "schema": SCHEMA,
            "path": report.path,
            "line": report.line,
            "commit": report.commit.as_ref().map(commit_ref_json),
            "items": report.items.iter().map(|trace| {
                let mut item = json!({
                    "id": trace.id.as_str(),
                    "status": trace.status.as_str(),
                    "title": trace.item.as_ref().map(|item| item.title.as_str()),
                });
                if explain {
                    item["evidence"] = match trace.evidence {
                        Evidence::Anchor => json!(["anchor"]),
                        Evidence::Trailer => json!(["trailer"]),
                        Evidence::Both => json!(["anchor", "trailer"]),
                    };
                }
                item
            }).collect::<Vec<_>>(),
        }));
    }

    let commit = match &report.commit {
        Some(commit) => format!("{} {}", commit.hash, commit.subject),
        None => "uncommitted".to_owned(),
    };
    if report.items.is_empty() {
        return format!("{}:{}  unknown  {commit}\n", report.path, report.line);
    }
    let mut out = String::new();
    for trace in &report.items {
        let _ = write!(out, "{}  ", trace.id);
        if let Some(item) = &trace.item {
            let _ = write!(out, "{}  ", item.title);
        }
        let _ = write!(out, "({})  ", trace.status.as_str());
        if explain {
            out.push_str(match trace.evidence {
                Evidence::Anchor => "anchor  ",
                Evidence::Trailer => "commit-only  ",
                Evidence::Both => "anchor+trailer  ",
            });
        }
        let _ = writeln!(out, "{commit}");
    }
    out
}

/// ```text
/// base main  merge-base c53e4a5
/// commits 3  items 2  anchors +2 -1  unlinked 1
///
/// auth-7f3k  open  Passkey login
///   item edited
///   anchors +1 -1
///     + src/auth.ts:42  TODO validate challenge
///     - src/auth.ts:38  TODO old challenge
///   commits 2
///     02a21bd feat(auth): validate challenge
///     c53e4a5 feat(auth): start challenge
///
/// unlinked commits
///   feedbee refactor scanner
/// ```
pub fn review(report: &ReviewReport, limit: Option<usize>, as_json: bool) -> String {
    let items = first(&report.items, limit);
    let unlinked = first(&report.unlinked, limit);
    let added: usize = report.items.iter().map(|item| item.added.len()).sum();
    let removed: usize = report.items.iter().map(|item| item.removed.len()).sum();
    if as_json {
        return with_totals(
            json!({
                "schema": SCHEMA,
                "base": report.base,
                "merge_base": report.merge_base,
                "commits": first(&report.commits, limit).iter().map(|commit| json!({
                    "hash": commit.hash,
                    "subject": commit.subject,
                    "work": commit.work,
                })).collect::<Vec<_>>(),
                "items": items.iter().map(|item| counted(json!({
                    "id": item.id.as_str(),
                    "status": item.status.as_str(),
                    "title": item.item.as_ref().map(|item| item.title.as_str()),
                    "change": item.change.map(ItemChange::as_str),
                    "anchors": {
                        "added": anchors_json(first(&item.added, limit)),
                        "removed": anchors_json(first(&item.removed, limit)),
                    },
                    "commits": first(&item.commits, limit).iter().map(commit_ref_json).collect::<Vec<_>>(),
                }), limit, json!({
                    "anchors": {"added": item.added.len(), "removed": item.removed.len()},
                    "commits": item.commits.len(),
                }))).collect::<Vec<_>>(),
                "unlinked": unlinked.iter().map(commit_ref_json).collect::<Vec<_>>(),
            }),
            limit,
            json!({
                "items": report.items.len(),
                "commits": report.commits.len(),
                "unlinked": report.unlinked.len(),
                "anchors": {"added": added, "removed": removed},
            }),
        );
    }

    let short = &report.merge_base[..report.merge_base.len().min(7)];
    let mut out = String::new();
    let _ = writeln!(out, "base {}  merge-base {short}", report.base);
    let _ = writeln!(
        out,
        "commits {}  items {}  anchors +{added} -{removed}  unlinked {}",
        report.commits.len(),
        report.items.len(),
        report.unlinked.len()
    );

    if limit == Some(0) {
        return out;
    }
    for item in items {
        out.push('\n');
        let _ = write!(out, "{}  {}", item.id, item.status.as_str());
        if let Some(found) = &item.item {
            let _ = write!(out, "  {}", found.title);
        }
        out.push('\n');
        if let Some(change) = item.change {
            let _ = writeln!(out, "  item {}", change.as_str());
        }
        if !item.added.is_empty() || !item.removed.is_empty() {
            let _ = writeln!(
                out,
                "  anchors +{} -{}",
                item.added.len(),
                item.removed.len()
            );
            for anchor in first(&item.added, limit) {
                let _ = writeln!(
                    out,
                    "    + {}:{}  {}",
                    anchor.path,
                    anchor.line,
                    anchor_label(anchor)
                );
            }
            for anchor in first(&item.removed, limit) {
                let _ = writeln!(
                    out,
                    "    - {}:{}  {}",
                    anchor.path,
                    anchor.line,
                    anchor_label(anchor)
                );
            }
        }
        if !item.commits.is_empty() {
            let _ = writeln!(out, "  commits {}", item.commits.len());
            for commit in first(&item.commits, limit) {
                let _ = writeln!(out, "    {} {}", commit.hash, commit.subject);
            }
        }
    }

    if items.len() < report.items.len() {
        let _ = writeln!(out, "\n... {} more items", report.items.len() - items.len());
    }
    if !unlinked.is_empty() {
        out.push('\n');
        out.push_str("unlinked commits\n");
        for commit in unlinked {
            let _ = writeln!(out, "  {} {}", commit.hash, commit.subject);
        }
        out.push_str(&remaining(unlinked.len(), report.unlinked.len()));
    }
    out
}

fn anchors_json(anchors: &[Anchor]) -> Vec<Value> {
    anchors
        .iter()
        .map(|anchor| anchor_json(anchor, None))
        .collect()
}

fn anchor_json(anchor: &Anchor, reason: Option<&str>) -> Value {
    let mut value = json!({});
    if let Some(reason) = reason {
        value["reason"] = json!(reason);
    }
    value["path"] = json!(anchor.path);
    value["line"] = json!(anchor.line);
    value["column"] = json!(anchor.column);
    value["kind"] = json!(anchor.kind);
    value["text"] = json!(anchor.text);
    value
}

fn commit_ref_json(commit: &Commit) -> Value {
    json!({ "hash": commit.hash, "subject": commit.subject })
}

fn anchor_label(anchor: &Anchor) -> String {
    if anchor.text.is_empty() {
        anchor.kind.clone()
    } else {
        format!("{} {}", anchor.kind, anchor.text)
    }
}

pub fn closure_trailers(items: &[Item], as_json: bool) -> String {
    let lines = items
        .iter()
        .flat_map(|item| [format!("Work: {}", item.id), format!("Work-Closed: {item}")]);
    if as_json {
        return to_line(json!({ "schema": SCHEMA, "trailers": lines.collect::<Vec<_>>() }));
    }
    let mut out = String::new();
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
    out
}

pub fn open_item_change(item: &Item, action: &str, as_json: bool) -> String {
    if as_json {
        return to_line(with_item_fields(json!({ "schema": SCHEMA }), item, "open"));
    }
    format!("{} {action}\n", item.id)
}

pub fn done(item: &Item, as_json: bool) -> String {
    if as_json {
        return to_line(json!({ "schema": SCHEMA, "id": item.id.as_str(), "status": "done" }));
    }
    format!("{} done\n", item.id)
}

/// The refusal without the `tonka: ` prefix, for the JSON error message.
pub fn anchors_left_message(id: &Id, anchors: &[Anchor]) -> String {
    let noun = if anchors.len() == 1 {
        "anchor"
    } else {
        "anchors"
    };
    format!(
        "{id} still has {} {noun}, remove them first\n{}",
        anchors.len(),
        anchor_lines(anchors).trim_end_matches('\n')
    )
}

pub fn hook_installed(installed: &Installed, root: &Path, as_json: bool) -> String {
    let (action, path) = match installed {
        Installed::Created(path) => ("created", path),
        Installed::Updated(path) => ("updated", path),
    };
    let path = path.strip_prefix(root).unwrap_or(path);
    let path = path.to_string_lossy().replace('\\', "/");
    if as_json {
        return to_line(json!({ "schema": SCHEMA, "action": action, "path": path }));
    }
    format!("{action} {path}\n")
}

/// One `file:line:col: message` per problem, which editors and CI pick up.
/// Problems in commit messages print as `hash: message`.
pub fn lint_text(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(|p| {
            if p.line == 0 {
                format!("{}: {}\n", p.path, p.message)
            } else {
                format!("{}:{}:{}: {}\n", p.path, p.line, p.column, p.message)
            }
        })
        .collect()
}

/// GitHub Actions workflow commands, one annotation per problem.
pub fn lint_github(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(|p| {
            let title = escape_property(&format!("tonka {}", p.rule));
            if p.line == 0 {
                let message = if p.rule == tonka_core::lint::rule::SCAN_WARNING {
                    escape_data(&p.message)
                } else {
                    escape_data(&format!("commit {}: {}", p.path, p.message))
                };
                format!("::error title={title}::{message}\n")
            } else {
                format!(
                    "::error file={},line={},col={},title={title}::{}\n",
                    escape_property(&p.path),
                    p.line,
                    p.column,
                    escape_data(&p.message)
                )
            }
        })
        .collect()
}

pub fn lint_json(problems: &[Problem], incomplete: Option<&str>) -> String {
    let mut result = json!({
        "schema": SCHEMA,
        "problems": problems_json(problems),
    });
    if let Some(message) = incomplete {
        result["error"] = error_fields("incomplete_history", message);
    }
    to_line(result)
}

/// One JSON value per problem, with the item's ID when the problem has one.
fn problems_json(problems: &[Problem]) -> Vec<Value> {
    problems
        .iter()
        .map(|p| {
            let position = |n: u64| if n == 0 { Value::Null } else { json!(n) };
            json!({
                "path": p.path,
                "line": position(p.line),
                "column": position(p.column),
                "rule": p.rule,
                "id": p.id.as_ref().map(Id::as_str),
                "message": p.message,
            })
        })
        .collect()
}

fn with_item_fields(mut value: Value, item: &Item, status: &str) -> Value {
    value["id"] = json!(item.id.as_str());
    value["status"] = json!(status);
    value["title"] = json!(item.title);
    value["owners"] = json!(item.owners);
    value["description"] = json!(item.description);
    value
}

fn title_and_owners(item: &Item) -> String {
    if item.owners.is_empty() {
        item.title.clone()
    } else {
        format!("{}  {}", item.title, item.owners_display())
    }
}

/// `  path:line  TODO text` lines, with locations padded to one width.
fn anchor_lines(anchors: &[Anchor]) -> String {
    let locations: Vec<String> = anchors
        .iter()
        .map(|a| format!("{}:{}", a.path, a.line))
        .collect();
    let width = width(locations.iter().map(|l| l.chars().count()));
    let mut out = String::new();
    for (location, anchor) in locations.iter().zip(anchors) {
        let label = if anchor.text.is_empty() {
            anchor.kind.clone()
        } else {
            format!("{} {}", anchor.kind, anchor.text)
        };
        let _ = writeln!(out, "  {location:<width$}  {label}");
    }
    out
}

fn width(lengths: impl Iterator<Item = usize>) -> usize {
    lengths.max().unwrap_or(0)
}

/// Escaping for the message part of a GitHub workflow command.
fn escape_data(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Escaping for property values (`file=`, `title=`) of a workflow command.
fn escape_property(s: &str) -> String {
    escape_data(s).replace(':', "%3A").replace(',', "%2C")
}

/// Compact JSON on one line, so agents pay as few tokens as possible.
fn to_line(value: Value) -> String {
    format!("{value}\n")
}

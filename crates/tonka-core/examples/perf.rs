//! Generates a repository of 10k or 100k files and measures the two operations
//! with a budget: `show` and `lint --changed`. Run with:
//!
//! ```text
//! cargo run --release -p tonka-core --example perf -- --files 10000
//! cargo run --release -p tonka-core --example perf -- --files 100000
//! ```
//!
//! Exits with 1 when a measurement is over the budget in DESIGN.md.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use tonka_core::changes;
use tonka_core::git::{Git, ShellGit};
use tonka_core::history::DEFAULT_HISTORY;
use tonka_core::id::Id;
use tonka_core::items::README_CONTENT;
use tonka_core::lint;
use tonka_core::show;
use tonka_core::workspace::Workspace;

fn main() {
    let files = parse_files();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let root = dir.path();
    init_repo(root);
    generate(root, files);

    let workspace = Workspace::new(root);
    let git = ShellGit::new(root);
    let id = Id::parse("perf-ny7x").unwrap();

    let start = Instant::now();
    let items = workspace.load_items().expect("items").expect("TONKA/");
    let scan = workspace.scan();
    let report = show::build(
        &id,
        Some(&items),
        &scan.anchors,
        &git,
        Some(DEFAULT_HISTORY),
    )
    .expect("show")
    .expect("the benchmark item is open");
    let show_time = start.elapsed();
    assert!(!report.anchors.is_empty());

    // Make the working tree differ from HEAD so lint --changed has work.
    fs::write(root.join("src/file-0.ts"), "// changed\n").expect("write a changed file");

    let start = Instant::now();
    let t = Instant::now();
    let items = workspace.load_items().expect("items").expect("TONKA/");
    let load_time = t.elapsed();

    let t = Instant::now();
    let base = changes::resolve_base(&git, None).expect("a base branch");
    let resolve_time = t.elapsed();

    let t = Instant::now();
    let (merge_base, changed) = changes::changed_since(&git, &base).expect("a changed set");
    let diff_time = t.elapsed();

    let t = Instant::now();
    let current_open: HashSet<Id> = items.items().map(|(_, item)| item.id.clone()).collect();
    let base_open = changes::open_ids_with_removed(&current_open, &changed);
    let base_items_time = t.elapsed();

    let t = Instant::now();
    let scan = workspace.scan_paths(&changed.paths());
    let scan_time = t.elapsed();

    let t = Instant::now();
    let mut problems = lint::lint(Some(&items), &scan.anchors);
    let rules_time = t.elapsed();

    let t = Instant::now();
    problems = lint::only_changed(problems, &changed, &base_open, &current_open);
    let filter_time = t.elapsed();

    let t = Instant::now();
    let commits = git
        .log(Some(&format!("{merge_base}..HEAD")), None)
        .expect("commits");
    let log_time = t.elapsed();

    let t = Instant::now();
    let mut known = current_open;
    known.extend(base_open.iter().cloned());
    for commit in &commits {
        for value in &commit.work {
            if let Some(id) = Id::parse(value)
                && !known.contains(&id)
                && git
                    .path_has_history(&format!("TONKA/{}", id.as_str()))
                    .expect("path history")
            {
                known.insert(id);
            }
        }
    }
    let known_time = t.elapsed();

    let t = Instant::now();
    problems.extend(lint::lint_trailers(&commits, &known));
    let trailers_time = t.elapsed();
    let lint_time = start.elapsed();

    let factor = if cfg!(windows) { 1.5 } else { 1.0 };
    let base_show = if files <= 10_000 {
        Duration::from_millis(300)
    } else {
        Duration::from_secs(2)
    };
    let base_lint = if files <= 10_000 {
        Duration::from_millis(300)
    } else {
        Duration::from_secs(1)
    };
    let show_budget = Duration::from_secs_f64(base_show.as_secs_f64() * factor);
    let lint_budget = Duration::from_secs_f64(base_lint.as_secs_f64() * factor);

    println!("files: {files}");
    println!(
        "show:          {:>8.1?}  budget {:>8.1?}",
        show_time, show_budget
    );
    println!(
        "lint --changed: {:>8.1?}  budget {:>8.1?}",
        lint_time, lint_budget
    );
    if factor != 1.0 {
        println!("  (budgets include the {factor}x Windows factor)");
    }
    println!(
        "  load {load_time:.1?}, base {resolve_time:.1?}, diff {diff_time:.1?}, \
         base items {base_items_time:.1?}"
    );
    println!(
        "  scan {scan_time:.1?}, rules {rules_time:.1?}, filter {filter_time:.1?}, \
         log {log_time:.1?}, known {known_time:.1?}, trailers {trailers_time:.1?}"
    );
    println!("anchors: {}", scan.anchors.len());

    if show_time > show_budget || lint_time > lint_budget {
        eprintln!("over budget");
        std::process::exit(1);
    }
}

fn parse_files() -> usize {
    let mut args = std::env::args().skip(1);
    let mut files = 10_000;
    while let Some(arg) = args.next() {
        if arg == "--files" {
            files = args
                .next()
                .expect("--files needs a number")
                .parse()
                .expect("--files needs a number");
        }
    }
    files
}

fn init_repo(root: &Path) {
    let items = root.join("TONKA");
    fs::create_dir(&items).unwrap();
    fs::write(items.join("README"), README_CONTENT).unwrap();
    fs::write(
        items.join("perf-ny7x"),
        "perf-ny7x  Benchmark show and lint on generated 10k and 100k file repos\n",
    )
    .unwrap();
    fs::create_dir(root.join("src")).unwrap();

    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.name", "Perf"]);
    git(root, &["config", "user.email", "perf@example.com"]);
    git(root, &["config", "commit.gpgsign", "false"]);
}

fn generate(root: &Path, files: usize) {
    for index in 0..files {
        let mut content = format!("export const value{index} = {index};\n");
        if index % 1000 == 0 {
            // Split the marker so this source file is not itself an anchor.
            content.push_str("// TODO(");
            content.push_str("perf-ny7x): measure\n");
        }
        fs::write(root.join(format!("src/file-{index}.ts")), content).unwrap();
    }
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "perf base"]);
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?} failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

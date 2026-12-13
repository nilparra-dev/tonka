//! Generates a repository of 10k or 100k files and measures the two operations
//! with a budget: `show` and `lint --changed`. Run with:
//!
//! ```text
//! cargo run --release -p tonka-core --example perf -- --files 10000
//! cargo run --release -p tonka-core --example perf -- --files 100000
//! ```
//!
//! Exits with 1 when a warm median reaches the budget in docs/design.md.

use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use tonka_core::check;
use tonka_core::git::ShellGit;
use tonka_core::history::DEFAULT_HISTORY;
use tonka_core::id::Id;
use tonka_core::items::README_CONTENT;
use tonka_core::show;
use tonka_core::workspace::Workspace;

fn main() -> ExitCode {
    let files = parse_files();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let root = dir.path();
    init_repo(root);
    generate(root, files);

    let workspace = Workspace::new(root);
    let git = ShellGit::new(root);
    let id = Id::parse("perf-ny7x").unwrap();

    let (show_time, ()) = median(|| {
        let items = workspace.load_items().expect("items").expect("TONKA/");
        let scan = workspace.scan();
        assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
        let report = show::build(
            &id,
            Some(&items),
            &scan.anchors,
            &git,
            Some(DEFAULT_HISTORY),
        )
        .expect("show")
        .expect("the benchmark item is open");
        assert_eq!(report.anchors.len(), files.div_ceil(1000));
    });

    // Make the working tree differ from HEAD so lint --changed has work.
    fs::write(
        root.join("src/file-0.ts"),
        format!("// TODO({id}): changed\n"),
    )
    .expect("write a changed file");

    let (lint_time, timings) = median(|| {
        let lint = check::run(
            &workspace,
            &git,
            check::Options {
                changed: true,
                base: None,
                all_history: false,
            },
        )
        .expect("lint --changed");
        assert!(lint.problems.is_empty(), "{:?}", lint.problems);
        assert!(lint.incomplete_history.is_none());
        assert_eq!(lint.changed_paths, 1, "the benchmark change is missing");
        assert_eq!(lint.anchors, 1, "expected only the changed file's anchor");
        lint.timings
    });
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

    println!("files: {files}, median of 5 warm runs");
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
        "  load {:.1?}, base {:.1?}, diff {:.1?}, base items {:.1?}",
        timings.items, timings.base, timings.diff, timings.base_items
    );
    println!(
        "  scan {:.1?}, rules {:.1?}, filter {:.1?}, log {:.1?}, known {:.1?}, trailers {:.1?}",
        timings.scan, timings.rules, timings.filter, timings.log, timings.known, timings.trailers
    );
    if show_time >= show_budget || lint_time >= lint_budget {
        eprintln!("over budget");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

// Keep the stage breakdown from the run that produced the median.
fn median<T>(mut operation: impl FnMut() -> T) -> (Duration, T) {
    operation();
    let mut samples = std::array::from_fn::<_, 5, _>(|_| {
        let start = Instant::now();
        let result = operation();
        (start.elapsed(), result)
    });
    samples.sort_unstable_by_key(|sample| sample.0);
    let [_, _, middle, _, _] = samples;
    middle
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

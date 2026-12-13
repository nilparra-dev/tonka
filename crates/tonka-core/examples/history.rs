//! `cargo run --release -p tonka-core --example history -- --items 2500 --runs 5`
//! Times the history reads only. Load the working tree once before measuring.

use std::env;
use std::io::{Seek, Write};
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use tonka_core::git::ShellGit;
use tonka_core::history::{DEFAULT_HISTORY, ItemsHistory};
use tonka_core::id::Id;
use tonka_core::items::README_CONTENT;
use tonka_core::list;
use tonka_core::show::{self, Status};
use tonka_core::why;
use tonka_core::workspace::Workspace;

const USAGE: &str = "history [--items 1..10000] [--commits N] [--runs 1..100]";
const OPEN: &str = "open-0000";
const SOURCE: &str = "src/oldest.rs";

fn main() -> ExitCode {
    let mut count = 2500;
    let mut runs = 5;
    let mut requested = None;
    let mut args = env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().and_then(|n| n.parse::<usize>().ok());
        match (flag.as_str(), value) {
            ("--items", Some(n @ 1..=10_000)) => count = n,
            ("--commits", Some(n)) => requested = Some(n),
            ("--runs", Some(n @ 1..=100)) => runs = n,
            ("--help" | "-h", _) => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    // The first closure must predate the default window. One item is
    // squashed into a single commit when there are at least two closed items.
    let minimum = (2 * count).max(DEFAULT_HISTORY + 2);
    let commits = requested.unwrap_or(minimum);
    if commits < minimum {
        eprintln!("--commits must be at least {minimum} for {count} items");
        return ExitCode::from(2);
    }

    // ShellGit starts its own subprocesses. Run the entire fixture with an
    // empty Git config, outside any worktree inherited from a hook.
    let temp = tempfile::tempdir().expect("temporary directory");
    if env::var_os("TONKA_HISTORY_WORKER").is_none() {
        let mut worker = Command::new(env::current_exe().unwrap());
        for (key, _) in env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                worker.env_remove(key);
            }
        }
        let status = worker
            .args(env::args_os().skip(1))
            .env("TONKA_HISTORY_WORKER", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", temp.path().join("empty.gitconfig"))
            .status()
            .expect("run isolated benchmark");
        return ExitCode::from(status.code().unwrap_or(1) as u8);
    }
    let root = temp.path();
    generate(root, count, commits);
    let git = ShellGit::new(root);
    let workspace = Workspace::new(root);
    let items = workspace.load_items().unwrap().unwrap();
    let scan = workspace.scan();
    assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
    let open = Id::parse(OPEN).unwrap();
    let oldest = Id::parse("pay-0000").unwrap();
    let lookup = |id| {
        show::build(id, Some(&items), &scan.anchors, &git, Some(DEFAULT_HISTORY))
            .unwrap()
            .unwrap()
    };
    println!("{count} closed items, 1 open, {commits} commits. Median of {runs} warm runs:");
    measure("show open", runs, || {
        let report = lookup(&open);
        assert_eq!(report.status, Status::Open);
        assert_eq!(report.anchors.len(), 1);
        assert_eq!(report.commits[0].subject, "open work");
    });
    measure("show oldest", runs, || {
        let report = lookup(&oldest);
        assert_eq!(report.status, Status::Done);
        assert_eq!(report.item.unwrap().title, "Example 0");
        assert!(
            report.commits.is_empty(),
            "oldest trailers must be outside the log window"
        );
    });
    measure("show --all-history", runs, || {
        let report = show::build(&oldest, Some(&items), &scan.anchors, &git, None)
            .unwrap()
            .unwrap();
        assert_eq!(report.status, Status::Done);
        assert_eq!(report.commits.len(), 2);
        assert_eq!(report.commits[1].subject, "add pay-0000");
    });
    measure("ls --done", runs, || {
        let history = ItemsHistory::read(&git, None).unwrap();
        let closed = list::closed_items(Some(&items), &history, None);
        assert_eq!(closed.len(), count);
        assert_eq!(closed[0].item.id, oldest);
        assert_eq!(closed[0].subject, "close pay-0000");
        if count > 1 {
            assert_eq!(closed[1].subject, "squash pay-0001");
        }
    });
    measure("why", runs, || {
        let trace = why::trace(&git, Some(&items), root, SOURCE, 1).unwrap();
        assert_eq!(trace.commit.unwrap().subject, "add pay-0000");
        assert_eq!(trace.items[0].id, oldest);
        assert_eq!(trace.items[0].status, Status::Done);
    });
    ExitCode::SUCCESS
}

fn measure(label: &str, runs: usize, mut operation: impl FnMut()) {
    operation();
    let mut samples: Vec<Duration> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            operation();
            start.elapsed()
        })
        .collect();
    samples.sort_unstable();
    let median = (samples[(runs - 1) / 2] + samples[runs / 2]) / 2;
    println!("  {label:<12} {median:>9.1?}");
}

fn generate(root: &Path, count: usize, total: usize) {
    let git = |args: &[&str]| {
        let mut cmd = Command::new("git");
        cmd.current_dir(root).args(args);
        cmd
    };
    assert!(git(&["init", "-qb", "main"]).status().unwrap().success());
    let mut input = tempfile::tempfile().unwrap();
    let mut commits = 0;
    let commit = |out: &mut std::fs::File, n: &mut usize, message: &str| {
        writeln!(out, "commit refs/heads/main\ncommitter Bench <bench@example.com> {} +0000\ndata {}\n{message}", 1_650_000_000 + *n, message.len()).unwrap();
        *n += 1;
    };
    let add = |out: &mut std::fs::File, path: &str, content: &str| {
        writeln!(
            out,
            "M 100644 inline {path}\ndata {}\n{content}",
            content.len()
        )
        .unwrap();
    };
    for i in 0..count {
        let id = format!("pay-{i:04}");
        let item = format!("{id}  Example {i}");
        if i == 1 {
            commit(
                &mut input,
                &mut commits,
                &format!("squash {id}\n\nWork: {id}\nWork-Closed: {item}"),
            );
            continue;
        }
        commit(&mut input, &mut commits, &format!("add {id}\n\nWork: {id}"));
        add(&mut input, &format!("TONKA/{id}"), &format!("{item}\n"));
        if i == 0 {
            add(&mut input, "TONKA/README", README_CONTENT);
            add(&mut input, SOURCE, "fn oldest() {}\n");
        }
        commit(
            &mut input,
            &mut commits,
            &format!("close {id}\n\nWork: {id}"),
        );
        writeln!(input, "D TONKA/{id}").unwrap();
    }
    while commits < total - 1 {
        commit(&mut input, &mut commits, "unrelated");
    }
    commit(
        &mut input,
        &mut commits,
        &format!("open work\n\nWork: {OPEN}"),
    );
    add(
        &mut input,
        &format!("TONKA/{OPEN}"),
        &format!("{OPEN}  Current\n"),
    );
    add(
        &mut input,
        "src/open.rs",
        &format!("// TODO({OPEN}): measure\n"),
    );
    writeln!(input, "done").unwrap();
    input.rewind().unwrap();
    assert!(
        git(&["fast-import", "--quiet", "--done"])
            .stdin(input)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        git(&["restore", "--source=HEAD", "--staged", "--worktree", "."])
            .status()
            .unwrap()
            .success()
    );
    let actual = git(&["rev-list", "--count", "HEAD"]).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&actual.stdout).trim(),
        total.to_string()
    );
}

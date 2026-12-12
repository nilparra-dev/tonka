//! A shallow clone must say what it cannot see. A closed item from an older
//! commit, or a `Work:` trailer whose item file is not fetched, must not look
//! like it never existed.

mod common;

use common::Repo;

fn assert_shallow_hint(stderr: &str) {
    assert!(stderr.contains("shallow"), "{stderr}");
    assert!(stderr.contains("git fetch --unshallow"), "{stderr}");
    assert!(stderr.contains("fetch-depth: 0"), "{stderr}");
}

/// `keep-1234` is open and `gone-1234` was closed three commits back. HEAD
/// comes after the closure, so a depth-1 clone only sees an open item.
fn closed_history_repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&["keep-1234  Keep working"]);
    repo.write("src/app.ts", "export const v = 1;\n");
    repo.commit("base");
    repo.write_item("gone-1234  Finished work");
    repo.commit("add gone\n\nWork: gone-1234");
    repo.remove_item("gone-1234");
    repo.commit("close gone\n\nWork: gone-1234");
    repo.write("src/app.ts", "export const v = 2;\n");
    repo.commit("head\n\nWork: keep-1234");
    repo
}

#[test]
fn new_warns_about_hidden_ids_without_polluting_json() {
    let repo = closed_history_repo();
    let clone = repo.shallow_clone(&[]);
    let run = clone.tonka(&["new", "Next", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_shallow_hint(&run.stderr);
    assert!(run.stderr.contains("ID could be reused"));
    let doc: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert!(clone.has_item(doc["id"].as_str().unwrap()));
}

#[test]
fn ls_done_warns_about_closed_items_outside_the_clone() {
    let repo = closed_history_repo();
    let clone = repo.shallow_clone(&[]);

    let run = clone.tonka(&["ls", "--done"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!run.stdout.contains("gone-1234"), "{}", run.stdout);
    assert_shallow_hint(&run.stderr);
}

#[test]
fn a_complete_clone_keeps_ls_done_quiet() {
    let repo = closed_history_repo();

    let run = repo.tonka(&["ls", "--done"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("gone-1234"), "{}", run.stdout);
    assert_eq!(run.stderr, "");
}

#[test]
fn show_warns_when_history_is_incomplete() {
    let repo = closed_history_repo();
    let clone = repo.shallow_clone(&[]);

    // Even an open item may have older commit trailers that were not fetched.
    let run = clone.tonka(&["show", "keep-1234"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("keep-1234 open"), "{}", run.stdout);
    assert_shallow_hint(&run.stderr);

    // The closed item looks unknown, but the warning says the answer may be
    // incomplete instead of leaving it as a fact.
    let run = clone.tonka(&["show", "gone-1234"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("no item gone-1234"), "{}", run.stderr);
    assert_shallow_hint(&run.stderr);
}

#[test]
fn why_warns_about_incomplete_blame_history() {
    let repo = closed_history_repo();
    let clone = repo.shallow_clone(&[]);

    let run = clone.tonka(&["why", "src/app.ts:1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_shallow_hint(&run.stderr);
}

/// HEAD carries `Work: gone-1234`, an item that was added and closed before
/// the shallow boundary. The clone cannot tell a typo from unfetched history.
fn trailer_to_unfetched_item(with_unknown_anchor: bool) -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("src/app.ts", "export const v = 1;\n");
    repo.commit("base");
    repo.write_item("gone-1234  Finished work");
    repo.commit("add gone\n\nWork: gone-1234");
    repo.remove_item("gone-1234");
    repo.commit("close gone\n\nWork: gone-1234");
    repo.write("src/app.ts", "export const v = 2;\n");
    if with_unknown_anchor {
        repo.write("src/bad.ts", "// TODO(zzzz-0000): nobody owns this\n");
    }
    repo.commit("head\n\nWork: gone-1234");
    repo
}

#[test]
fn lint_does_not_call_an_unfetched_trailer_a_typo() {
    let repo = trailer_to_unfetched_item(false);
    let clone = repo.shallow_clone(&[]);

    let run = clone.tonka(&["lint"]);
    assert_eq!(run.code, 2, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.stdout, "", "a false trailer problem was printed");
    assert!(!run.stderr.contains("never an item"), "{}", run.stderr);
    assert!(run.stderr.contains("gone-1234"), "{}", run.stderr);
    assert_shallow_hint(&run.stderr);
}

#[test]
fn lint_keeps_real_problems_while_history_is_incomplete() {
    let repo = trailer_to_unfetched_item(true);
    let clone = repo.shallow_clone(&[]);

    let run = clone.tonka(&["lint"]);
    assert_eq!(run.code, 2, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout
            .contains("src/bad.ts:1:4: anchor zzzz-0000 points to no open item"),
        "{}",
        run.stdout
    );
    assert!(!run.stdout.contains("gone-1234"), "{}", run.stdout);
    assert!(run.stderr.contains("tonka: 1 problem"), "{}", run.stderr);
    assert_shallow_hint(&run.stderr);
}

#[test]
fn changed_lint_explains_a_base_commit_outside_the_clone() {
    let repo = closed_history_repo();
    let base = repo.git(&["rev-parse", "HEAD^"]);
    let clone = repo.shallow_clone(&[]);
    let run = clone.tonka(&["lint", "--changed", "--base", base.trim()]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("unknown base"), "{}", run.stderr);
    assert_shallow_hint(&run.stderr);
}

#[test]
fn changed_lint_explains_a_merge_base_that_was_not_fetched() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("src/app.ts", "base\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write("src/feature.ts", "feature one\n");
    repo.commit("feature one");
    repo.write("src/feature.ts", "feature two\n");
    repo.commit("feature two");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("src/app.ts", "main one\n");
    repo.commit("main one");
    repo.write("src/app.ts", "main two\n");
    repo.commit("main two");

    let clone = repo.shallow_clone(&["--no-single-branch"]);
    let run = clone.tonka(&["lint", "--changed", "--base", "origin/feature"]);
    assert_eq!(run.code, 2, "{}{}", run.stdout, run.stderr);
    assert!(run.stderr.contains("no common ancestor"), "{}", run.stderr);
    assert_shallow_hint(&run.stderr);
}

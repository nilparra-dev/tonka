//! End-to-end tests of `tonka why`: git blame, the Work: trailer and the item.

mod common;

use common::Repo;
use insta::assert_snapshot;

fn repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text("# tonka 2\nauth-7f3k  Passkey login");
    repo.write("src/a.ts", "export const x = 1;\n");
    repo.commit("add line\n\nWork: auth-7f3k");
    repo
}

#[test]
fn why_follows_blame_and_trailer() {
    let repo = repo();
    let run = repo.tonka(&["why", "src/a.ts:1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["why", "src/a.ts:1", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!("why_follows_blame_and_trailer_json", run.stdout);
}

#[test]
fn why_finds_a_line_after_a_rename() {
    let repo = repo();
    repo.git(&["mv", "src/a.ts", "src/b.ts"]);
    repo.commit("move file");
    let run = repo.tonka(&["why", "src/b.ts:1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("auth-7f3k"), "{}", run.stdout);
}

#[test]
fn why_finds_a_line_after_a_squash() {
    let repo = Repo::git_init();
    repo.write_items_text("# tonka 2\nauth-7f3k  Passkey login");
    repo.write("src/a.ts", "one\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write("src/a.ts", "two\n");
    repo.commit("change line");
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["merge", "--squash", "feature"]);
    repo.commit("squashed change\n\nWork: auth-7f3k");

    let run = repo.tonka(&["why", "src/a.ts:1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("auth-7f3k"), "{}", run.stdout);
}

#[test]
fn why_reports_a_commit_without_a_trailer() {
    let repo = Repo::git_init();
    repo.write("src/a.ts", "plain\n");
    repo.commit("plain change");
    let run = repo.tonka(&["why", "src/a.ts:1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("unknown"), "{}", run.stdout);
    assert!(!run.stdout.contains("auth-7f3k"), "{}", run.stdout);
}

#[test]
fn why_errors() {
    let repo = repo();
    assert_eq!(repo.tonka(&["why", "nope"]).code, 2);
    assert_eq!(repo.tonka(&["why", "src/a.ts:0"]).code, 2);
    assert_eq!(repo.tonka(&["why", "src/missing.ts:1"]).code, 2);
}

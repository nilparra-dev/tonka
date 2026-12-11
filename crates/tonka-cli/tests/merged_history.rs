//! Regression tests for item lifetimes that only exist on a merged branch.
//!
//! An item created and closed on a feature branch is absent from main both
//! before and after the `--no-ff` merge. Git's default history simplification
//! follows main's first parent for `git log -- TONKA/<id>` and drops the
//! branch's commits, so the item looked like it never existed. Tonka must read
//! the full path history instead.

mod common;

use common::Repo;

const ITEM: &str = "auth-7f3k  Passkey login";

/// `main` has a base commit. `feature` adds an item and a source line with a
/// `Work:` trailer, then closes the item in a second trailer commit. Main
/// merges the branch with `--no-ff`. Returns the repo and the base commit.
fn merged_feature() -> (Repo, String) {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("src/app.ts", "export const version = 1;\n");
    repo.commit("base");
    let base = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();

    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write_item(ITEM);
    repo.write("src/passkey.ts", "export const auth = true;\n");
    repo.commit("add passkey\n\nWork: auth-7f3k");
    repo.remove_item("auth-7f3k");
    repo.commit("close passkey\n\nWork: auth-7f3k");

    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "--no-edit", "feature"]);
    (repo, base)
}

#[test]
fn merged_branch_lifetime_is_visible_to_ls_show_and_why() {
    let (repo, _base) = merged_feature();

    let run = repo.tonka(&["ls", "--done"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("auth-7f3k"), "{}", run.stdout);
    assert!(run.stdout.contains("Passkey login"), "{}", run.stdout);

    let run = repo.tonka(&["show", "auth-7f3k"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("auth-7f3k done"), "{}", run.stdout);
    assert!(run.stdout.contains("Passkey login"), "{}", run.stdout);
    // Both commits with the trailer are still reachable from HEAD.
    assert!(run.stdout.contains("add passkey"), "{}", run.stdout);
    assert!(run.stdout.contains("close passkey"), "{}", run.stdout);

    let run = repo.tonka(&["why", "src/passkey.ts:1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("auth-7f3k"), "{}", run.stdout);
    assert!(run.stdout.contains("Passkey login"), "{}", run.stdout);
    assert!(run.stdout.contains("(done)"), "{}", run.stdout);
}

#[test]
fn both_lint_modes_accept_trailers_of_merged_closed_items() {
    let (repo, base) = merged_feature();
    for args in [&["lint"][..], &["lint", "--changed", "--base", &base]] {
        let run = repo.tonka(args);
        assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
        assert_eq!(run.stdout, "");
    }
}

#[test]
fn a_closed_item_with_a_utf8_bom_keeps_its_lifetime() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("README.md", "base\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write("TONKA/bom-1234", "\u{feff}bom-1234  Byte order mark\n");
    repo.commit("add bom\n\nWork: bom-1234");
    repo.remove_item("bom-1234");
    repo.commit("close bom\n\nWork: bom-1234");
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "--no-edit", "feature"]);

    let run = repo.tonka(&["ls", "--done"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("bom-1234"), "{}", run.stdout);
    assert!(run.stdout.contains("Byte order mark"), "{}", run.stdout);

    let run = repo.tonka(&["show", "bom-1234"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("bom-1234 done"), "{}", run.stdout);
}

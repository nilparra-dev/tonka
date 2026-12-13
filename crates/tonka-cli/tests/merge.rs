//! Merge tests with real git (quality attribute 2 in docs/design.md). Two branches
//! that add or close different items must merge cleanly, including adjacent
//! items. Two branches that change the same item must conflict, never lose
//! data silently.

mod common;

use common::Repo;

const BASE: &[&str] = &["auth-1111  First", "auth-5555  Middle", "auth-9999  Last"];

/// Commits `BASE`, applies one change on branch `a` and another on branch `b`,
/// then merges `a` into `b`. Returns whether the merge succeeded.
fn merge(a: impl FnOnce(&Repo), b: impl FnOnce(&Repo)) -> (Repo, bool) {
    let repo = Repo::git_init();
    repo.write_items(BASE);
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "a"]);
    a(&repo);
    repo.commit("change a");
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["checkout", "-q", "-b", "b"]);
    b(&repo);
    repo.commit("change b");
    let merged = repo
        .git_output(&["merge", "-q", "--no-edit", "a"])
        .status
        .success();
    (repo, merged)
}

#[test]
fn adding_different_items_merges_cleanly() {
    let (repo, merged) = merge(
        |r| r.write_item("auth-3333  Added on a"),
        |r| r.write_item("auth-7777  Added on b"),
    );
    assert!(merged);
    assert_eq!(
        repo.item_ids(),
        [
            "auth-1111",
            "auth-3333",
            "auth-5555",
            "auth-7777",
            "auth-9999"
        ]
    );
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

#[test]
fn closing_adjacent_items_merges_cleanly() {
    let (repo, merged) = merge(
        |r| r.remove_item("auth-1111"),
        |r| r.remove_item("auth-5555"),
    );
    assert!(merged);
    assert_eq!(repo.item_ids(), ["auth-9999"]);
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

#[test]
fn adding_next_to_a_closed_item_merges_cleanly() {
    let (repo, merged) = merge(
        |r| r.remove_item("auth-5555"),
        |r| r.write_item("auth-7777  Added next door"),
    );
    assert!(merged);
    assert_eq!(repo.item_ids(), ["auth-1111", "auth-7777", "auth-9999"]);
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

#[test]
fn adding_and_closing_different_items_merges_cleanly() {
    let (repo, merged) = merge(
        |r| r.write_item("auth-7777  Added on a"),
        |r| r.remove_item("auth-1111"),
    );
    assert!(merged);
    assert_eq!(repo.item_ids(), ["auth-5555", "auth-7777", "auth-9999"]);
}

#[test]
fn editing_and_closing_the_same_item_conflicts() {
    let (repo, merged) = merge(
        |r| r.write_item("auth-5555  Middle, renamed"),
        |r| r.remove_item("auth-5555"),
    );
    assert!(!merged);
    assert_eq!(
        repo.git(&["diff", "--name-only", "--diff-filter=U"]),
        "TONKA/auth-5555\n"
    );
}

#[test]
fn editing_the_same_item_twice_conflicts() {
    let (repo, merged) = merge(
        |r| r.write_item("auth-5555  Middle  @ana"),
        |r| r.write_item("auth-5555  Middle  | with a description"),
    );
    assert!(!merged);
    assert_eq!(
        repo.git(&["diff", "--name-only", "--diff-filter=U"]),
        "TONKA/auth-5555\n"
    );
}

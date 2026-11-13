//! Merge tests with real git (quality attribute 2 in DESIGN.md). Two branches
//! that add or close different items must merge cleanly. Two branches that
//! change the same item must conflict, never lose data silently.

mod common;

use common::Repo;
use tonka_core::id::Id;
use tonka_core::items::{Item, ItemsFile};

const BASE: &str = "# tonka 1\nauth-1111  First\nauth-5555  Middle\nauth-9999  Last\n";

fn item(id: &str, title: &str) -> Item {
    Item::new(Id::parse(id).unwrap(), title, &[], None).unwrap()
}

fn edit(repo: &Repo, change: impl FnOnce(&mut ItemsFile)) {
    let mut file = ItemsFile::parse(&repo.read("TONKA"));
    change(&mut file);
    repo.write("TONKA", &file.to_string());
}

/// Commits `BASE` on main, applies one change on branch `a` and another on
/// branch `b`, then merges `a` into `b`. Returns whether the merge succeeded.
fn merge(a: impl FnOnce(&Repo), b: impl FnOnce(&Repo)) -> (Repo, bool) {
    let repo = Repo::git_init();
    repo.write("TONKA", BASE);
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
        |r| edit(r, |f| f.insert(item("auth-3333", "Added on a"))),
        |r| edit(r, |f| f.insert(item("auth-7777", "Added on b"))),
    );
    assert!(merged);
    assert_eq!(
        repo.read("TONKA"),
        "# tonka 1\nauth-1111  First\nauth-3333  Added on a\nauth-5555  Middle\n\
         auth-7777  Added on b\nauth-9999  Last\n"
    );
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

#[test]
fn closing_different_items_merges_cleanly() {
    let (repo, merged) = merge(
        |r| edit(r, |f| drop(f.remove(&Id::parse("auth-1111").unwrap()))),
        |r| edit(r, |f| drop(f.remove(&Id::parse("auth-9999").unwrap()))),
    );
    assert!(merged);
    assert_eq!(repo.read("TONKA"), "# tonka 1\nauth-5555  Middle\n");
}

#[test]
fn adding_and_closing_different_items_merges_cleanly() {
    let (repo, merged) = merge(
        |r| edit(r, |f| f.insert(item("auth-7777", "Added on a"))),
        |r| edit(r, |f| drop(f.remove(&Id::parse("auth-1111").unwrap()))),
    );
    assert!(merged);
    assert_eq!(
        repo.read("TONKA"),
        "# tonka 1\nauth-5555  Middle\nauth-7777  Added on a\nauth-9999  Last\n"
    );
}

#[test]
fn editing_and_closing_the_same_item_conflicts() {
    let (repo, merged) = merge(
        |r| r.write("TONKA", &BASE.replace("Middle", "Middle, renamed")),
        |r| edit(r, |f| drop(f.remove(&Id::parse("auth-5555").unwrap()))),
    );
    assert!(!merged);
    assert_eq!(
        repo.git(&["diff", "--name-only", "--diff-filter=U"]),
        "TONKA\n"
    );
}

#[test]
fn editing_the_same_item_twice_conflicts() {
    let (repo, merged) = merge(
        |r| r.write("TONKA", &BASE.replace("Middle", "Middle  @ana")),
        |r| {
            r.write(
                "TONKA",
                &BASE.replace("Middle", "Middle | with a description"),
            )
        },
    );
    assert!(!merged);
    assert_eq!(
        repo.git(&["diff", "--name-only", "--diff-filter=U"]),
        "TONKA\n"
    );
}

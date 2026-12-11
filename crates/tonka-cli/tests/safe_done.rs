//! `done` must not delete item text that no commit records. These tests use
//! real git repositories so the comparison against HEAD runs through
//! `ShellGit`, the same path the CLI uses.

mod common;

use common::Repo;

fn repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&["auth-zzzz  Session timeout"]);
    repo.write("src/app.ts", "// app\n");
    repo.commit("start\n\nWork: auth-zzzz");
    repo
}

#[test]
fn done_closes_a_committed_unchanged_item() {
    let repo = repo();
    let run = repo.tonka(&["done", "auth-zzzz"]);
    assert_eq!(
        (run.code, run.stdout.as_str()),
        (0, "auth-zzzz done\n"),
        "{}",
        run.stderr
    );
    assert!(!repo.has_item("auth-zzzz"));
}

#[test]
fn done_refuses_an_item_that_was_never_committed() {
    let repo = repo();
    repo.write_item("bill-2m9q  PDF invoices");

    let run = repo.tonka(&["done", "bill-2m9q"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains("is not recorded in HEAD"),
        "{}",
        run.stderr
    );
    assert!(run.stderr.contains("commit it first"), "{}", run.stderr);
    assert!(run.stderr.contains("--discard"), "{}", run.stderr);
    assert!(repo.has_item("bill-2m9q"));

    let run = repo.tonka(&["done", "bill-2m9q", "--discard"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!repo.has_item("bill-2m9q"));
}

#[test]
fn done_refuses_uncommitted_changes_to_an_item() {
    let repo = repo();
    repo.write_item("auth-zzzz  Session expires after idle");

    let run = repo.tonka(&["done", "auth-zzzz"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains("has uncommitted changes"),
        "{}",
        run.stderr
    );
    assert!(run.stderr.contains("commit it first"), "{}", run.stderr);
    assert!(run.stderr.contains("--discard"), "{}", run.stderr);
    assert_eq!(
        repo.read_item("auth-zzzz"),
        "auth-zzzz  Session expires after idle\n"
    );

    let run = repo.tonka(&["done", "auth-zzzz", "--discard"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!repo.has_item("auth-zzzz"));
}

#[test]
fn done_accepts_crlf_and_a_bom_as_the_committed_text() {
    let repo = repo();
    repo.write("TONKA/auth-zzzz", "\u{feff}auth-zzzz  Session timeout\r\n");

    let run = repo.tonka(&["done", "auth-zzzz"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!repo.has_item("auth-zzzz"));
}

#[test]
fn done_refuses_in_a_plain_folder_but_discard_still_works() {
    let repo = Repo::plain();
    repo.write_items(&["auth-zzzz  Session timeout"]);

    let run = repo.tonka(&["done", "auth-zzzz"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains("is not recorded in HEAD"),
        "{}",
        run.stderr
    );
    assert!(run.stderr.contains("--discard"), "{}", run.stderr);
    assert!(repo.has_item("auth-zzzz"));

    let run = repo.tonka(&["done", "auth-zzzz", "--discard"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!repo.has_item("auth-zzzz"));
}

#[test]
fn discard_still_refuses_live_anchors() {
    let repo = repo();
    repo.write_item("bill-2m9q  PDF invoices");
    repo.write("src/bill.ts", "// TODO(bill-2m9q): render totals\n");

    let run = repo.tonka(&["done", "bill-2m9q", "--discard"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("still has"), "{}", run.stderr);
    assert!(run.stderr.contains("bill-2m9q"), "{}", run.stderr);
    assert!(repo.has_item("bill-2m9q"));
}

#[test]
fn anchors_are_reported_before_uncommitted_changes() {
    let repo = repo();
    repo.write_item("auth-zzzz  Edited title");
    repo.write("src/app.ts", "// TODO(auth-zzzz): finish the session\n");

    let run = repo.tonka(&["done", "auth-zzzz"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("still has"), "{}", run.stderr);
    assert!(!run.stderr.contains("uncommitted"), "{}", run.stderr);
    assert!(repo.has_item("auth-zzzz"));
}

#[test]
fn done_refuses_a_file_name_that_disagrees_with_the_id() {
    let repo = repo();
    repo.write("TONKA/auth-7f3k", "bill-2m9q  PDF invoices\n");
    repo.commit("misnamed item");

    // Asking for the file's name: the content says bill-2m9q.
    let run = repo.tonka(&["done", "auth-7f3k", "--discard"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("contains bill-2m9q"), "{}", run.stderr);
    assert!(run.stderr.contains("rename"), "{}", run.stderr);

    // Asking for the content's ID: the file is still named auth-7f3k.
    let run = repo.tonka(&["done", "bill-2m9q", "--discard"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("auth-7f3k"), "{}", run.stderr);
    assert!(
        run.stderr.contains("file name must be its ID"),
        "{}",
        run.stderr
    );

    assert!(repo.has_item("auth-7f3k"));
    assert!(!repo.has_item("bill-2m9q"));
}

#[test]
fn done_refuses_an_invalid_item_file() {
    let repo = repo();
    repo.write("TONKA/auth-yyyy", "not an item line\n");
    repo.commit("broken item");

    let run = repo.tonka(&["done", "auth-yyyy", "--discard"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains("is not a valid item file"),
        "{}",
        run.stderr
    );
    assert!(run.stderr.contains("tonka lint"), "{}", run.stderr);
    assert!(repo.has_item("auth-yyyy"));
}

#[test]
fn discard_still_refuses_duplicate_files() {
    let repo = repo();
    repo.write("TONKA/dup-0000", "auth-zzzz  Duplicate\n");
    repo.commit("duplicate");

    let run = repo.tonka(&["done", "auth-zzzz", "--discard"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("more than one file"), "{}", run.stderr);
    assert!(repo.has_item("auth-zzzz"));
    assert!(repo.has_item("dup-0000"));
}

mod common;

use common::Repo;
use serde_json::{Value, json};

const ID: &str = "auth-7f3k";
const FILE: &str = "TONKA/auth-7f3k";

#[test]
fn edits_without_git_and_reports_the_saved_item() {
    let repo = Repo::plain();
    repo.write_items(&["auth-7f3k  Sign in"]);
    let run = repo.tonka(&["edit", ID, "--title", "Login"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "auth-7f3k edited\n");
    assert_eq!(repo.read(FILE), "auth-7f3k  Login\n");

    let run = repo.tonka(&[
        "edit",
        ID,
        "--owner",
        "@nil",
        "--owner",
        "ana",
        "--desc",
        "Use  keys",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(repo.read(FILE), "auth-7f3k  Login  @nil @ana  | Use keys\n");
    let run = repo.tonka(&["edit", ID, "--clear-owners", "--clear-desc", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        serde_json::from_str::<Value>(&run.stdout).unwrap(),
        json!({
            "schema": 1, "id": ID, "status": "open", "title": "Login",
            "owners": [], "description": null
        })
    );
    assert_eq!(repo.read(FILE), "auth-7f3k  Login\n");
}

#[test]
fn replaces_only_the_requested_fields() {
    let repo = Repo::plain();
    repo.write_items(&["auth-7f3k  Sign   in  @nil  | Keep   spacing"]);
    let run = repo.tonka(&["edit", ID, "--owner", "ana"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        repo.read(FILE),
        "auth-7f3k  Sign   in  @ana  | Keep   spacing\n"
    );
    let run = repo.tonka(&["edit", ID, "--title", "Login"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        repo.read(FILE),
        "auth-7f3k  Login  @ana  | Keep   spacing\n"
    );
}

#[test]
fn rejects_invalid_edits_without_writing() {
    let repo = Repo::plain();
    repo.write_items(&["auth-7f3k  Original"]);
    for args in [
        &["edit", ID][..],
        &["edit", ID, "--title", "Login | note"],
        &["edit", ID, "--owner", "two names"],
        &["edit", ID, "--owner", "ana", "--clear-owners"],
        &["edit", ID, "--desc", "note", "--clear-desc"],
        &["edit", "bill-2m9q", "--title", "Missing"],
    ] {
        assert_eq!(repo.tonka(args).code, 2, "{args:?}");
        assert_eq!(repo.read(FILE), "auth-7f3k  Original\n");
    }
}

#[test]
fn clearing_owners_must_not_turn_part_of_the_title_into_an_owner() {
    let repo = Repo::plain();
    repo.write_items(&["auth-7f3k  Notify  @team  @ana"]);
    assert_eq!(repo.tonka(&["edit", ID, "--clear-owners"]).code, 2);
    assert_eq!(repo.read(FILE), "auth-7f3k  Notify  @team  @ana\n");
}

#[test]
fn another_editor_holds_the_item_until_after_replacement() {
    let repo = Repo::plain();
    repo.write_items(&["auth-7f3k  Original"]);
    let lock = repo.path().join("TONKA/.auth-7f3k.edit.lock");
    let guard = std::fs::File::create_new(&lock).unwrap();
    let args = ["edit", ID, "--title", "Login"];
    assert_eq!(repo.tonka(&args).code, 2);
    let close = repo.tonka(&["done", ID, "--discard", "--json"]);
    assert_eq!(close.code, 2);
    let error = serde_json::from_str::<Value>(&close.stdout).unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("locked")
    );
    assert_eq!(repo.read(FILE), "auth-7f3k  Original\n");
    drop(guard);
    std::fs::remove_file(lock).unwrap();
    assert_eq!(repo.tonka(&args).code, 0);
    assert_eq!(repo.read(FILE), "auth-7f3k  Login\n");
}

#[test]
fn refuses_invalid_duplicate_and_misplaced_items() {
    let repo = Repo::plain();
    repo.write_items(&[]);
    let args = ["edit", ID, "--title", "Login"];
    for content in ["broken\n", "bill-2m9q  Other\n"] {
        repo.write(FILE, content);
        assert_eq!(repo.tonka(&args).code, 2);
        assert_eq!(repo.read(FILE), content);
    }
    repo.write("TONKA/copy", "auth-7f3k  Copy\n");
    assert_eq!(repo.tonka(&args).code, 2);
    repo.write(FILE, "auth-7f3k  Original\n");
    assert_eq!(repo.tonka(&args).code, 2);
    assert_eq!(repo.read(FILE), "auth-7f3k  Original\n");
    assert_eq!(repo.read("TONKA/copy"), "auth-7f3k  Copy\n");
}

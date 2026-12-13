mod common;

use common::Repo;
use serde_json::{Value, json};

#[test]
fn fresh_clone_recovers_file_and_trailer_closures_after_squash() {
    let repo = Repo::git_init();
    repo.write_items(&["base-1111  Existing"]);
    repo.commit("base");
    repo.git(&["checkout", "-qb", "feature"]);
    repo.write_item("pay-7777  Facturación  @ana  | Round totals");
    repo.write_item("auth-7f3k  Login");
    repo.commit("plan");
    for id in ["base-1111", "pay-7777", "auth-7f3k"] {
        repo.remove_item(id);
    }
    repo.write("lib.rs", "fn login() {}\n");
    repo.commit("implement");

    let export = repo.tonka(&["review", "--trailers"]);
    assert_eq!(export.code, 0, "{}", export.stderr);
    assert_eq!(
        export.stdout,
        "Work: auth-7f3k\nWork-Closed: auth-7f3k  Login\n\
         Work: pay-7777\nWork-Closed: pay-7777  Facturación  @ana  | Round totals\n"
    );
    let data = repo.tonka(&["review", "--trailers", "--committed", "--json"]);
    assert_eq!(data.code, 0, "{}", data.stderr);
    assert_eq!(
        serde_json::from_str::<Value>(&data.stdout).unwrap(),
        json!({"schema": 1, "trailers": export.stdout.lines().collect::<Vec<_>>()})
    );

    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["merge", "--squash", "feature"]);
    repo.commit(&format!("ship\n\n{}", export.stdout));
    let clone = Repo::plain();
    repo.git(&[
        "clone",
        "-q",
        "--single-branch",
        "--no-local",
        ".",
        clone.path().to_str().unwrap(),
    ]);
    for (id, title) in [
        ("auth-7f3k", "Login"),
        ("pay-7777", "Facturación"),
        ("base-1111", "Existing"),
    ] {
        let show = clone.tonka(&["show", id, "--json"]);
        assert_eq!(show.code, 0, "{}", show.stderr);
        let item: Value = serde_json::from_str(&show.stdout).unwrap();
        assert_eq!(item["status"], "done");
        assert_eq!(item["title"], title);
    }
}

#[test]
fn only_new_paired_closures_absent_at_head_are_exported_once() {
    let repo = Repo::git_init();
    repo.write_items(&["old-1111  Old"]);
    repo.commit("plan");
    repo.remove_item("old-1111");
    repo.commit("base");
    repo.git(&["tag", "start"]);
    repo.write_item("api-2222  Reopen");
    repo.commit("first\n\nWork: auth-7f3k\nWork-Closed: auth-7f3k  Draft");
    repo.remove_item("api-2222");
    repo.commit("close");
    repo.write_item("api-2222  Reopen");
    repo.commit("again\n\nWork: old-1111\nWork: auth-7f3k\nWork-Closed: auth-7f3k  Login\nWork-Closed: bad-3333  Unpaired");
    repo.remove_item("api-2222");
    repo.write_item("auth-7f3k  Local");
    repo.git(&["add", "-A"]);
    let export = repo.tonka(&["review", "--trailers", "--base", "start"]);
    assert_eq!(export.code, 0, "{}", export.stderr);
    assert_eq!(
        export.stdout,
        "Work: auth-7f3k\nWork-Closed: auth-7f3k  Login\n"
    );
    let empty = repo.tonka(&["review", "--trailers", "--base", "HEAD"]);
    assert_eq!(empty.code, 0, "{}", empty.stderr);
    assert!(empty.stdout.is_empty());
}

#[test]
fn invalid_review_inputs_exit_two() {
    assert_eq!(Repo::plain().tonka(&["review", "--trailers"]).code, 2);
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.commit("base");
    for args in [["--base", "missing"], ["--limit", "1"]] {
        let run = repo.tonka(&["review", "--trailers", args[0], args[1]]);
        assert_eq!(run.code, 2, "{}", run.stderr);
    }
}

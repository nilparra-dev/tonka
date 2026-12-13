//! A squash commit has no item diff if the branch both opened and closed it.

mod common;

use common::Repo;
use serde_json::{Value, json};

#[test]
fn adopted_separators_round_trip_through_closure_trailers() {
    let repo = Repo::git_init();
    repo.write("lib.rs", "// TODO: | fix a|b | | now |\n");
    let run = repo.tonka(&["adopt", "--write"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let ids = repo.item_ids();
    assert_eq!(ids.len(), 1);
    let id = &ids[0];
    let line = format!("{id}  - fix a|b - - now -");
    assert_eq!(repo.read_item(id), format!("{line}\n"));
    assert_eq!(
        repo.read("lib.rs"),
        format!("// TODO({id}): | fix a|b | | now |\n")
    );
    repo.commit("plan");
    repo.write("lib.rs", "");
    assert_eq!(repo.tonka(&["done", id]).code, 0);
    repo.commit("implement");
    let export = repo.tonka(&["show", id, "--trailers"]);
    assert_eq!(export.code, 0, "{}", export.stderr);
    assert_eq!(export.stdout, format!("Work: {id}\nWork-Closed: {line}\n"));
}

#[test]
fn exported_trailers_survive_squash_and_branch_deletion() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.commit("base");
    repo.git(&["checkout", "-qb", "feature"]);
    let item = "pay-7777  Facturación  @ana @nil  | Round each line: before tax | after discount";
    repo.write_item(item);
    repo.commit("plan");
    let export = ["show", "pay-7777", "--trailers"];
    assert_eq!(repo.tonka(&export).code, 2);
    repo.write("total.py", "total = round(amount, 2)\n");
    assert_eq!(repo.tonka(&["done", "pay-7777"]).code, 0);
    assert_eq!(repo.tonka(&export).code, 2);
    repo.commit("implement");

    let trailers = repo.tonka(&export);
    assert_eq!(trailers.code, 0, "{}", trailers.stderr);
    assert_eq!(
        trailers.stdout,
        format!("Work: pay-7777\nWork-Closed: {item}\n")
    );
    let json_export = repo.tonka(&["--json", "show", "pay-7777", "--trailers"]);
    assert_eq!(
        serde_json::from_str::<Value>(&json_export.stdout).unwrap(),
        json!({"schema": 1, "trailers": trailers.stdout.lines().collect::<Vec<_>>()})
    );

    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["merge", "--squash", "feature"]);
    repo.commit(&format!("round totals\n\n{}", trailers.stdout));
    repo.git(&["branch", "-D", "feature"]);
    assert!(
        repo.git(&["log", "--oneline", "--", "TONKA/pay-7777"])
            .is_empty()
    );

    let show = repo.tonka(&["show", "pay-7777", "--json"]);
    let data: Value = serde_json::from_str(&show.stdout).unwrap();
    assert_eq!(data["status"], "done");
    assert_eq!(data["title"], "Facturación");
    assert_eq!(data["owners"], json!(["ana", "nil"]));
    assert_eq!(
        data["description"],
        "Round each line: before tax | after discount"
    );
    assert_eq!(repo.tonka(&export).stdout, trailers.stdout);
    assert_eq!(repo.tonka(&["lint"]).code, 0);
    assert_eq!(
        repo.tonka(&["lint", "--changed", "--base", "HEAD^"]).code,
        0
    );
    assert!(
        repo.tonka(&["why", "total.py:1"])
            .stdout
            .contains("Facturación  (done)")
    );
}

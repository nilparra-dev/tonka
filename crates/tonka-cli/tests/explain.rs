//! End-to-end tests of `tonka why --explain`: a direct anchor on the queried
//! line versus a commit-level `Work:` trailer.

mod common;

use common::Repo;
use serde_json::{Value, json};

fn repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text("# tonka 2\nauth-7f3k  Passkey login\nbill-2m9q  PDF invoices");
    repo
}

fn run_json(repo: &Repo, args: &[&str]) -> Value {
    let run = repo.tonka(args);
    assert_eq!(run.code, 0, "{}", run.stderr);
    serde_json::from_str(&run.stdout).unwrap()
}

fn line_with<'a>(stdout: &'a str, id: &str) -> &'a str {
    stdout
        .lines()
        .find(|line| line.starts_with(id))
        .unwrap_or_else(|| panic!("no line for {id}:\n{stdout}"))
}

#[test]
fn explains_an_anchor_on_the_line_and_a_commit_trailer() {
    let repo = repo();
    repo.write(
        "src/a.ts",
        "one\n// TODO(auth-7f3k): validate challenge\nthree\n",
    );
    repo.commit("add work\n\nWork: bill-2m9q");

    let report = run_json(&repo, &["why", "src/a.ts:2", "--explain", "--json"]);
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], "auth-7f3k");
    assert_eq!(items[0]["evidence"], json!(["anchor"]));
    assert_eq!(items[1]["id"], "bill-2m9q");
    assert_eq!(items[1]["evidence"], json!(["trailer"]));

    let run = repo.tonka(&["why", "src/a.ts:2", "--explain"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let anchor = line_with(&run.stdout, "auth-7f3k");
    assert!(anchor.contains("(open)  anchor  "), "{anchor}");
    assert!(!anchor.contains("commit-only"), "{anchor}");
    let trailer = line_with(&run.stdout, "bill-2m9q");
    assert!(trailer.contains("(open)  commit-only  "), "{trailer}");
}

#[test]
fn explain_merges_matching_ids_once_with_anchor_evidence_first() {
    let repo = repo();
    repo.write(
        "src/a.ts",
        "// TODO(bill-2m9q): first TODO(auth-7f3k): second\n",
    );
    repo.commit("add work\n\nWork: auth-7f3k");

    let report = run_json(&repo, &["why", "src/a.ts:1", "--explain", "--json"]);
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], "bill-2m9q");
    assert_eq!(items[0]["evidence"], json!(["anchor"]));
    assert_eq!(items[1]["id"], "auth-7f3k");
    assert_eq!(items[1]["evidence"], json!(["anchor", "trailer"]));

    let run = repo.tonka(&["why", "src/a.ts:1", "--explain"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout.matches("auth-7f3k").count(), 1, "{}", run.stdout);
    assert!(
        line_with(&run.stdout, "auth-7f3k").contains("anchor+trailer"),
        "{}",
        run.stdout
    );
}

#[test]
fn explain_works_on_a_tracked_uncommitted_line() {
    let repo = repo();
    repo.write("src/a.ts", "one\ntwo\n");
    repo.commit("base");
    repo.write("src/a.ts", "one\n// TODO(auth-7f3k): fresh\n");

    let report = run_json(&repo, &["why", "src/a.ts:2", "--explain", "--json"]);
    assert!(report["commit"].is_null());
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "auth-7f3k");
    assert_eq!(items[0]["evidence"], json!(["anchor"]));

    let run = repo.tonka(&["why", "src/a.ts:2", "--explain"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("uncommitted"), "{}", run.stdout);
    assert!(run.stdout.contains("(open)  anchor  "), "{}", run.stdout);
}

#[test]
fn explain_does_not_use_an_anchor_from_another_line() {
    let repo = repo();
    repo.write("src/a.ts", "// TODO(auth-7f3k): near\nplain\n");
    repo.commit("add work\n\nWork: bill-2m9q");

    let report = run_json(&repo, &["why", "src/a.ts:2", "--explain", "--json"]);
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "bill-2m9q");
    assert_eq!(items[0]["evidence"], json!(["trailer"]));

    let run = repo.tonka(&["why", "src/a.ts:2", "--explain"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!run.stdout.contains("auth-7f3k"), "{}", run.stdout);
    assert!(run.stdout.contains("commit-only"), "{}", run.stdout);
}

#[test]
fn explain_respects_ignore_rules() {
    let repo = repo();
    repo.write(".gitignore", "src/ignored.ts\n");
    repo.write("src/ignored.ts", "// TODO(auth-7f3k): hidden\n");
    repo.git(&["add", "-f", "src/ignored.ts"]);
    repo.commit("add work\n\nWork: bill-2m9q");

    let report = run_json(&repo, &["why", "src/ignored.ts:1", "--explain", "--json"]);
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "bill-2m9q");
    assert_eq!(items[0]["evidence"], json!(["trailer"]));
}

#[test]
fn without_explain_the_output_contract_is_unchanged() {
    let repo = repo();
    repo.write("src/a.ts", "// TODO(auth-7f3k): passkey\n");
    repo.commit("add work\n\nWork: bill-2m9q");

    let report = run_json(&repo, &["why", "src/a.ts:1", "--json"]);
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "bill-2m9q");
    assert!(items[0].get("evidence").is_none());

    let run = repo.tonka(&["why", "src/a.ts:1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!run.stdout.contains("anchor"), "{}", run.stdout);
    assert!(!run.stdout.contains("commit-only"), "{}", run.stdout);
}

/// A file git has never seen has no commit, but its working-tree anchor is
/// still the reason the line is there.
#[test]
fn explains_an_anchor_in_an_untracked_file() {
    let repo = repo();
    repo.write("src/fresh.ts", "// TODO(auth-7f3k): fresh\n");

    let report = run_json(&repo, &["why", "src/fresh.ts:1", "--explain", "--json"]);
    assert!(report["commit"].is_null(), "{report}");
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "auth-7f3k");
    assert_eq!(items[0]["evidence"], json!(["anchor"]));

    let run = repo.tonka(&["why", "src/fresh.ts:1", "--explain"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("uncommitted"), "{}", run.stdout);

    // Without --explain there is no anchor evidence, and still no error.
    let run = repo.tonka(&["why", "src/fresh.ts:1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("uncommitted"), "{}", run.stdout);
}

#[test]
fn a_missing_file_and_a_line_outside_it_are_clear_errors() {
    let repo = repo();
    repo.write("src/a.ts", "one\ntwo\n");
    repo.commit("add work\n\nWork: auth-7f3k");

    let missing = repo.tonka(&["why", "src/nope.ts:1", "--explain"]);
    assert_eq!(missing.code, 2, "{}", missing.stderr);
    assert_eq!(missing.stderr, "tonka: no such file: src/nope.ts\n");

    let mut args = vec!["why", "src/nope.ts:1", "--explain", "--json"];
    let json_run = repo.tonka(&args);
    let doc: Value = serde_json::from_str(&json_run.stdout).unwrap();
    assert_eq!(doc["error"]["code"], "invalid_input", "{doc}");
    assert_eq!(doc["error"]["message"], "no such file: src/nope.ts");

    args[1] = "src/a.ts:9";
    let beyond = repo.tonka(&args);
    assert_eq!(beyond.code, 2, "{}", beyond.stderr);
    let doc: Value = serde_json::from_str(&beyond.stdout).unwrap();
    assert_eq!(
        doc["error"]["message"], "src/a.ts has 2 lines, there is no line 9",
        "{doc}"
    );
}

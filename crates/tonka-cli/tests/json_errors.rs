//! `--json` errors are one document on stdout with a stable code, while the
//! human text and exit codes stay what they were. A shallow `lint` keeps its
//! real problems in the same document as the error, so a script never has to
//! merge two documents.

mod common;

use common::{Repo, Run};
use serde_json::Value;

const ITEMS: &str = "# tonka 1
auth-7f3k  Passkey login
bill-2m9q  PDF invoices
";

fn repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write("src/auth.ts", "// TODO(auth-7f3k): validate challenge\n");
    repo.commit("start\n\nWork: auth-7f3k");
    repo
}

/// Parses stdout as exactly one JSON document. A second document, even after
/// whitespace, fails the test.
fn single_json(stdout: &str) -> Value {
    assert_eq!(
        stdout.lines().count(),
        1,
        "JSON must be one line:\n{stdout}"
    );
    serde_json::from_str(stdout).unwrap_or_else(|err| panic!("invalid JSON: {err}\n{stdout}"))
}

fn error_code(run: &Run) -> String {
    let value = single_json(&run.stdout);
    assert_eq!(value["schema"], 1, "{}", run.stdout);
    value["error"]["code"]
        .as_str()
        .unwrap_or_else(|| panic!("no error code in:\n{}", run.stdout))
        .to_owned()
}

#[test]
fn clap_usage_errors_are_json_when_asked() {
    let repo = Repo::plain();

    let run = repo.tonka(&["--json", "frobnicate"]);
    assert_eq!(run.code, 2);
    let value = single_json(&run.stdout);
    assert_eq!(value["schema"], 1);
    assert_eq!(value["error"]["code"], "usage");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(message.contains("frobnicate"), "{message}");
    assert!(run.stderr.contains("frobnicate"), "{}", run.stderr);

    // The flag may follow the argument clap rejects.
    let run = repo.tonka(&["frobnicate", "--json"]);
    assert_eq!(run.code, 2);
    assert_eq!(error_code(&run), "usage");

    // A missing subcommand is a usage error too.
    let run = repo.tonka(&["--json"]);
    assert_eq!(run.code, 2);
    assert_eq!(error_code(&run), "usage");

    // Relations clap enforces, such as `--base` needing `--changed`, are still
    // usage errors, not run errors.
    let run = repo.tonka(&["lint", "--base", "main", "--json"]);
    assert_eq!(run.code, 2);
    assert_eq!(error_code(&run), "usage");
}

#[test]
fn plain_usage_errors_keep_their_text() {
    let repo = Repo::plain();
    let run = repo.tonka(&["frobnicate"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("frobnicate"), "{}", run.stderr);
}

#[test]
fn run_errors_are_json_and_keep_stderr() {
    let repo = repo();

    let run = repo.tonka(&["done", "gone-1234", "--json"]);
    assert_eq!(run.code, 2);
    let value = single_json(&run.stdout);
    assert_eq!(value["schema"], 1);
    assert_eq!(value["error"]["code"], "invalid_input");
    assert_eq!(value["error"]["message"], "gone-1234 is not open in TONKA");
    assert_eq!(run.stderr, "tonka: gone-1234 is not open in TONKA\n");

    let run = repo.tonka(&["done", "nope", "--json"]);
    assert_eq!(run.code, 2);
    assert_eq!(error_code(&run), "invalid_input");
    assert!(run.stderr.contains("invalid id \"nope\""), "{}", run.stderr);
}

#[test]
fn done_anchor_refusal_is_one_json_error() {
    let repo = repo();
    let run = repo.tonka(&["done", "auth-7f3k", "--json"]);
    assert_eq!(run.code, 2);
    let value = single_json(&run.stdout);
    assert_eq!(value["schema"], 1);
    assert_eq!(value["error"]["code"], "anchors_left");
    assert_eq!(
        value["error"]["message"],
        "auth-7f3k still has 1 anchor, remove them first\n  src/auth.ts:1  TODO validate challenge"
    );
    assert_eq!(
        run.stderr,
        "tonka: auth-7f3k still has 1 anchor, remove them first\n  src/auth.ts:1  TODO validate challenge\n"
    );
    assert!(repo.has_item("auth-7f3k"));
}

#[test]
fn done_uncommitted_refusal_is_json_and_discard_still_closes() {
    let repo = repo();
    repo.write_item("ship-3k7m  Ship it");

    let run = repo.tonka(&["done", "ship-3k7m", "--json"]);
    assert_eq!(run.code, 2);
    let value = single_json(&run.stdout);
    assert_eq!(value["error"]["code"], "uncommitted_item");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("TONKA/ship-3k7m is not recorded in HEAD"),
        "{message}"
    );
    assert!(message.contains("commit it first"), "{message}");
    assert!(message.contains("--discard"), "{message}");
    assert!(
        run.stderr.contains("is not recorded in HEAD"),
        "{}",
        run.stderr
    );
    assert!(repo.has_item("ship-3k7m"));

    // Success keeps the existing JSON shape.
    let run = repo.tonka(&["done", "ship-3k7m", "--discard", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        single_json(&run.stdout),
        serde_json::json!({"schema": 1, "id": "ship-3k7m", "status": "done"})
    );
    assert_eq!(run.stderr, "");
}

#[cfg(unix)]
#[test]
fn done_scan_warning_refusal_is_json() {
    use std::os::unix::fs::PermissionsExt;

    let repo = repo();
    let dir = repo.path().join("locked");
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("secret.ts");
    std::fs::write(&file, "// TODO(auth-7f3k)\n").unwrap();
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_mode(0o000);
    std::fs::set_permissions(&file, permissions).unwrap();

    let run = repo.tonka(&["done", "auth-7f3k", "--json"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    let value = single_json(&run.stdout);
    assert_eq!(value["error"]["code"], "scan_warnings");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(message.contains("could not read every file"), "{message}");
    assert!(message.contains("warning:"), "{message}");
    assert!(
        run.stderr.contains("could not read every file"),
        "{}",
        run.stderr
    );
    assert!(repo.has_item("auth-7f3k"));

    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_mode(0o644);
    std::fs::set_permissions(&file, permissions).unwrap();
}

#[test]
fn lint_problems_carry_an_id_or_null() {
    let repo = Repo::git_init();
    repo.write_items(&["auth-7f3k  Passkey login"]);
    repo.write("TONKA/broken", "not an item\n");
    repo.write("TONKA/other", "auth-7f3k  Again\n");
    repo.write("src/a.ts", "// TODO(gone-1234): closed long ago\n");

    let run = repo.tonka(&["lint", "--json"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let value = single_json(&run.stdout);
    assert!(
        value.get("error").is_none(),
        "lint problems are not an error"
    );
    let problems = value["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 4, "{}", run.stdout);
    for problem in problems {
        assert!(problem.get("id").is_some(), "{problem}");
    }

    let broken = problems
        .iter()
        .find(|p| p["rule"] == "item-syntax")
        .unwrap();
    assert!(broken["id"].is_null(), "{broken}");
    let anchor = problems
        .iter()
        .find(|p| p["rule"] == "unknown-anchor")
        .unwrap();
    assert_eq!(anchor["id"], "gone-1234");
    let duplicate = problems
        .iter()
        .find(|p| p["rule"] == "duplicate-id")
        .unwrap();
    assert_eq!(duplicate["id"], "auth-7f3k");
}

#[test]
fn help_and_version_stay_plain_text() {
    let repo = Repo::plain();

    let run = repo.tonka(&["--json", "--help"]);
    assert_eq!(run.code, 0);
    assert!(run.stdout.contains("Usage:"), "{}", run.stdout);
    assert_eq!(run.stderr, "");
    assert!(serde_json::from_str::<Value>(&run.stdout).is_err());

    let run = repo.tonka(&["--json", "--version"]);
    assert_eq!(run.code, 0);
    assert!(run.stdout.starts_with("tonka "), "{}", run.stdout);
    assert_eq!(run.stderr, "");

    // `help <command>` is clap help, not an error.
    let run = repo.tonka(&["help", "lint", "--json"]);
    assert_eq!(run.code, 0);
    assert!(run.stdout.contains("--changed"), "{}", run.stdout);
    assert_eq!(run.stderr, "");
}

#[test]
fn help_unknown_topic_is_a_json_usage_error() {
    let repo = Repo::plain();
    let run = repo.tonka(&["help", "bogus", "--json"]);
    assert_eq!(run.code, 2);
    let value = single_json(&run.stdout);
    assert_eq!(value["error"]["code"], "usage");
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("bogus")
    );
    assert!(run.stderr.contains("bogus"), "{}", run.stderr);
}

/// HEAD names `gone-1234`, which was added and closed before a depth-1
/// clone's boundary. `with_bad_anchor` adds a problem the clone can verify.
fn shallow_repo(with_bad_anchor: bool) -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("src/app.ts", "export const v = 1;\n");
    repo.commit("base");
    repo.write_item("gone-1234  Finished work");
    repo.commit("add gone\n\nWork: gone-1234");
    repo.remove_item("gone-1234");
    repo.commit("close gone\n\nWork: gone-1234");
    repo.write("src/app.ts", "export const v = 2;\n");
    if with_bad_anchor {
        repo.write("src/bad.ts", "// TODO(zzzz-0000): nobody owns this\n");
    }
    repo.commit("head\n\nWork: gone-1234");
    repo
}

#[test]
fn shallow_lint_keeps_problems_in_the_error_document() {
    let repo = shallow_repo(true);
    let clone = repo.shallow_clone(&[]);

    let run = clone.tonka(&["lint", "--json"]);
    assert_eq!(run.code, 2, "{}{}", run.stdout, run.stderr);
    let value = single_json(&run.stdout);
    assert_eq!(value["schema"], 1);
    assert_eq!(value["error"]["code"], "incomplete_history");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(message.contains("history is incomplete"), "{message}");
    assert!(message.contains("gone-1234"), "{message}");

    let problems = value["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1, "{}", run.stdout);
    assert_eq!(problems[0]["path"], "src/bad.ts");
    assert_eq!(problems[0]["rule"], "unknown-anchor");
    assert_eq!(problems[0]["id"], "zzzz-0000");

    assert!(
        run.stderr.starts_with("tonka: 1 problem\n"),
        "{}",
        run.stderr
    );
    assert!(
        run.stderr.contains("history is incomplete"),
        "{}",
        run.stderr
    );
}

#[test]
fn shallow_lint_without_real_problems_has_an_empty_problems_array() {
    let repo = shallow_repo(false);
    let clone = repo.shallow_clone(&[]);

    let run = clone.tonka(&["lint", "--json"]);
    assert_eq!(run.code, 2, "{}{}", run.stdout, run.stderr);
    let value = single_json(&run.stdout);
    assert_eq!(value["error"]["code"], "incomplete_history");
    assert_eq!(value["problems"], serde_json::json!([]));
    assert_eq!(run.stderr.lines().count(), 1, "{}", run.stderr);
    assert!(
        run.stderr.contains("history is incomplete"),
        "{}",
        run.stderr
    );
}

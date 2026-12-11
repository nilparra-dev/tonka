//! End-to-end tests of `tonka resume`: the branch-name fallback, the bounded
//! list, a closed item's closure and the JSON contract.

mod common;

use common::Repo;
use insta::assert_snapshot;
use serde_json::{Value, json};

const ITEMS: &str = "# tonka 1
auth-7f3k  Passkey login  @nil  | Store WebAuthn credentials per user, fall back to password.
bill-2m9q  PDF invoices
";

/// `auth-7f3k` has six anchors and six commits, so the default limit of five
/// truncates both lists. The branch infers the item when no ID is passed.
fn open_repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write(
        "src/auth/webauthn.ts",
        "// TODO(auth-7f3k): validate challenge\n\
         // FIXME(auth-7f3k): store counter\n\
         // TODO(auth-7f3k): handle timeout\n\
         // HACK(auth-7f3k): temporary flag\n",
    );
    repo.write(
        "src/db/schema.sql",
        "-- TODO(auth-7f3k): credentials table\n\
         -- TODO(auth-7f3k): add index\n",
    );
    repo.commit("add credentials model\n\nWork: auth-7f3k");
    for subject in [
        "wire challenge endpoint",
        "persist counter",
        "expire sessions",
        "index credentials",
        "document passkeys",
    ] {
        repo.write("src/auth/progress.ts", &format!("// {subject}\n"));
        repo.commit(&format!("{subject}\n\nWork: auth-7f3k"));
    }
    repo.git(&["checkout", "-q", "-b", "auth-7f3k-topic"]);
    repo
}

/// `bill-2m9q` is renamed and then closed, so its title and owners come from
/// the last commit before the deletion.
fn done_repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&["bill-2m9q  PDF invoices"]);
    repo.write("src/bill.ts", "export const invoice = 1;\n");
    repo.commit("add invoice model\n\nWork: bill-2m9q");
    repo.write_item("bill-2m9q  PDF invoices for customers  @ana");
    repo.commit("rename invoice item\n\nWork: bill-2m9q");
    repo.remove_item("bill-2m9q");
    std::fs::remove_file(repo.path().join("src/bill.ts")).unwrap();
    repo.commit("render totals\n\nWork: bill-2m9q");
    repo
}

/// `ghost-0000` exists only as an anchor and `queue-9z8y` only in a trailer.
fn unknown_repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("src/app.ts", "export const v = 1;\n");
    repo.commit("start");
    repo.write("src/queue.ts", "// TODO(ghost-0000): retry failed jobs\n");
    repo.commit("ghost anchor");
    repo.write("src/worker.ts", "export const w = 1;\n");
    repo.commit("trailer only\n\nWork: queue-9z8y");
    repo
}

fn json_doc(stdout: &str) -> Value {
    assert_eq!(
        stdout.lines().count(),
        1,
        "JSON must be one line:\n{stdout}"
    );
    serde_json::from_str(stdout).unwrap_or_else(|err| panic!("invalid JSON: {err}\n{stdout}"))
}

#[test]
fn resume_infers_the_item_and_bounds_both_lists() {
    let repo = open_repo();
    let run = repo.tonka(&["resume"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");

    assert!(
        run.stdout
            .starts_with("auth-7f3k open  Passkey login  @nil\n"),
        "{}",
        run.stdout
    );
    assert!(run.stdout.contains("\nanchors 6\n"), "{}", run.stdout);
    assert!(run.stdout.contains("\ncommits 6\n"), "{}", run.stdout);
    assert_eq!(
        run.stdout.matches("  ... 1 more\n").count(),
        2,
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("  src/auth/webauthn.ts:1  TODO validate challenge\n"),
        "{}",
        run.stdout
    );
    // The sixth anchor and the oldest commit are the ones left out.
    assert!(run.stdout.contains("temporary flag"), "{}", run.stdout);
    assert!(!run.stdout.contains("add index"), "{}", run.stdout);
    assert!(
        run.stdout.contains("wire challenge endpoint"),
        "{}",
        run.stdout
    );
    assert!(
        !run.stdout.contains("add credentials model"),
        "{}",
        run.stdout
    );

    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["resume", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!(
        "resume_infers_the_item_and_bounds_both_lists_json",
        run.stdout
    );
}

#[test]
fn resume_limit_truncates_or_suppresses_details() {
    let repo = open_repo();

    let run = repo.tonka(&["resume", "--limit", "2"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("\nanchors 6\n"), "{}", run.stdout);
    assert!(run.stdout.contains("\ncommits 6\n"), "{}", run.stdout);
    assert_eq!(
        run.stdout.matches("  ... 4 more\n").count(),
        2,
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("  src/auth/webauthn.ts:2  FIXME store counter\n"),
        "{}",
        run.stdout
    );
    assert!(!run.stdout.contains("temporary flag"), "{}", run.stdout);
    assert!(run.stdout.contains("index credentials"), "{}", run.stdout);
    assert!(!run.stdout.contains("expire sessions"), "{}", run.stdout);

    let run = repo.tonka(&["resume", "--limit", "0"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "auth-7f3k open  Passkey login  @nil\n  Store WebAuthn credentials per user, fall back to password.\nanchors 6\ncommits 6\n"
    );
    assert!(!run.stdout.contains("... more"), "{}", run.stdout);

    let run = repo.tonka(&["resume", "--limit", "0", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["anchors"], json!([]));
    assert_eq!(doc["commits"], json!([]));
    assert_eq!(doc["totals"], json!({"anchors": 6, "commits": 6}));
}

#[test]
fn resume_explicit_id_wins_over_the_branch_name() {
    let repo = open_repo();
    repo.git(&["checkout", "-q", "-b", "bill-2m9q-elsewhere"]);

    let run = repo.tonka(&["resume"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout.lines().next(),
        Some("bill-2m9q open  PDF invoices")
    );

    let run = repo.tonka(&["resume", "auth-7f3k"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout.lines().next(),
        Some("auth-7f3k open  Passkey login  @nil")
    );

    repo.git(&["checkout", "-q", "main"]);
    let run = repo.tonka(&["resume", "auth-7f3k"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout.lines().next(),
        Some("auth-7f3k open  Passkey login  @nil")
    );
}

#[test]
fn resume_without_an_id_explains_the_branch_convention() {
    let repo = open_repo();
    repo.git(&["checkout", "-q", "main"]);

    let run = repo.tonka(&["resume"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "tonka: branch \"main\" does not start with an item id; \
         pass an item id or use a branch named <id>-topic\n"
    );

    let run = repo.tonka(&["resume", "--json"]);
    assert_eq!(run.code, 2);
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["error"]["code"], "invalid_input");

    repo.git(&["checkout", "-q", "-b", "feature/topic"]);
    let run = repo.tonka(&["resume"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("\"feature/topic\""), "{}", run.stderr);
    assert!(
        run.stderr
            .contains("pass an item id or use a branch named <id>-topic"),
        "{}",
        run.stderr
    );

    repo.git(&["checkout", "-q", "--detach"]);
    let run = repo.tonka(&["resume"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        "tonka: pass an item id or run this on a branch named <id>-topic\n"
    );
}

#[test]
fn resume_done_item_shows_the_closure() {
    let repo = done_repo();
    let head = repo.git(&["rev-parse", "HEAD"]);
    let hash = &head.trim()[..7];

    let run = repo.tonka(&["resume", "bill-2m9q"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout.lines().next(),
        Some("bill-2m9q done  PDF invoices for customers  @ana")
    );
    assert!(
        run.stdout
            .contains(&format!("\nclosed by {hash} render totals\n")),
        "{}",
        run.stdout
    );
    assert!(run.stdout.contains("\nanchors 0\n"), "{}", run.stdout);
    assert!(run.stdout.contains("\ncommits 3\n"), "{}", run.stdout);
    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["resume", "bill-2m9q", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["id"], "bill-2m9q");
    assert_eq!(doc["status"], "done");
    assert_eq!(doc["title"], "PDF invoices for customers");
    assert_eq!(doc["owners"], json!(["ana"]));
    assert!(doc["description"].is_null());
    assert_eq!(
        doc["closed_by"],
        json!({"hash": hash, "subject": "render totals"})
    );
    assert_eq!(doc["totals"], json!({"anchors": 0, "commits": 3}));
    assert_snapshot!("resume_done_item_shows_the_closure_json", run.stdout);
}

#[test]
fn resume_unknown_item_keeps_the_trace_without_a_title() {
    let repo = unknown_repo();

    let run = repo.tonka(&["resume", "ghost-0000"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "ghost-0000 unknown\nanchors 1\n  src/queue.ts:1  TODO retry failed jobs\ncommits 0\n"
    );
    let doc = json_doc(&repo.tonka(&["resume", "ghost-0000", "--json"]).stdout);
    assert_eq!(doc["status"], "unknown");
    assert!(doc["title"].is_null());
    assert_eq!(doc["owners"], json!([]));
    assert!(doc["description"].is_null());
    assert_eq!(
        doc["anchors"],
        json!([{
            "path": "src/queue.ts",
            "line": 1,
            "column": 4,
            "kind": "TODO",
            "text": "retry failed jobs",
        }])
    );
    assert_eq!(doc["totals"], json!({"anchors": 1, "commits": 0}));

    let run = repo.tonka(&["resume", "queue-9z8y"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout.lines().next(), Some("queue-9z8y unknown"));
    assert!(!run.stdout.contains("queue-9z8y  "), "{}", run.stdout);
    let doc = json_doc(&repo.tonka(&["resume", "queue-9z8y", "--json"]).stdout);
    assert_eq!(doc["status"], "unknown");
    assert!(doc["title"].is_null());
    assert_eq!(doc["commits"][0]["subject"], "trailer only");
    assert_eq!(doc["totals"], json!({"anchors": 0, "commits": 1}));
}

#[test]
fn resume_errors_when_nothing_mentions_the_id() {
    let repo = open_repo();

    let run = repo.tonka(&["resume", "zzz-0000"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, "tonka: no item zzz-0000\n");

    let run = repo.tonka(&["resume", "zzz-0000", "--json"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stderr, "tonka: no item zzz-0000\n");
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["error"]["code"], "invalid_input");
    assert_eq!(doc["error"]["message"], "no item zzz-0000");
}

#[test]
fn resume_json_has_the_documented_shape() {
    let repo = open_repo();
    let run = repo.tonka(&["resume", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout
            .starts_with("{\"schema\":1,\"id\":\"auth-7f3k\",\"status\":\"open\""),
        "{}",
        run.stdout
    );

    let doc = json_doc(&run.stdout);
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["id"], "auth-7f3k");
    assert_eq!(doc["status"], "open");
    assert_eq!(doc["title"], "Passkey login");
    // Owners are raw, without the `@` that the text output prints.
    assert_eq!(doc["owners"], json!(["nil"]));
    assert_eq!(
        doc["description"],
        "Store WebAuthn credentials per user, fall back to password."
    );
    assert_eq!(
        doc["anchors"],
        json!([
            {"path": "src/auth/webauthn.ts", "line": 1, "column": 4, "kind": "TODO", "text": "validate challenge"},
            {"path": "src/auth/webauthn.ts", "line": 2, "column": 4, "kind": "FIXME", "text": "store counter"},
            {"path": "src/auth/webauthn.ts", "line": 3, "column": 4, "kind": "TODO", "text": "handle timeout"},
            {"path": "src/auth/webauthn.ts", "line": 4, "column": 4, "kind": "HACK", "text": "temporary flag"},
            {"path": "src/db/schema.sql", "line": 1, "column": 4, "kind": "TODO", "text": "credentials table"},
        ])
    );
    assert_eq!(doc["commits"].as_array().unwrap().len(), 5);
    assert_eq!(doc["commits"][0]["subject"], "document passkeys");
    assert_eq!(doc["commits"][4]["subject"], "wire challenge endpoint");
    assert!(doc["closed_by"].is_null());
    // Truncated arrays, complete counts.
    assert_eq!(doc["totals"], json!({"anchors": 6, "commits": 6}));
}

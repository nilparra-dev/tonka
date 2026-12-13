//! End-to-end tests of `tonka near`: file and directory targets, the optional
//! line suffix, the order of the reasons and the text and JSON contracts.

mod common;

use common::Repo;
use insta::assert_snapshot;
use serde_json::{Value, json};

const ITEMS: &str = "# tonka 1
auth-7f3k  Passkey login
bill-2m9q  PDF invoices
";

/// `auth-7f3k` has anchors and history in one file; `bill-2m9q` has an anchor
/// in the same file and no commit of its own.
fn mixed_repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write(
        "src/auth/webauthn.ts",
        "// TODO(auth-7f3k): validate challenge\n\
         // TODO(auth-7f3k): handle timeout\n\
         // FIXME(bill-2m9q): render totals\n",
    );
    repo.commit("add credentials model\n\nWork: auth-7f3k");
    repo.write(
        "src/auth/webauthn.ts",
        "// TODO(auth-7f3k): validate challenge\n\
         // TODO(auth-7f3k): handle timeout\n\
         // FIXME(bill-2m9q): render totals\n\
         // TODO(auth-7f3k): verify signature\n",
    );
    repo.commit("wire challenge endpoint\n\nWork: auth-7f3k");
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

fn short_hash(repo: &Repo, rev: &str) -> String {
    repo.git(&["rev-parse", "--short", rev]).trim().to_owned()
}

fn match_entry<'a>(doc: &'a Value, id: &str) -> &'a Value {
    doc["matches"]
        .as_array()
        .unwrap_or_else(|| panic!("no matches array in {doc}"))
        .iter()
        .find(|found| found["id"] == id)
        .unwrap_or_else(|| panic!("match {id} missing from {}", doc["matches"]))
}

/// The whole output as one string, so the header, the blank line and every
/// reason are checked exactly. The last line carries the trailing newline.
fn text(lines: &[&str]) -> String {
    format!("{}\n", lines.join("\n"))
}

#[test]
fn near_limits_matches_and_reasons_after_ranking() {
    let repo = mixed_repo();
    let path = "src/auth/webauthn.ts";
    let run = repo.tonka(&["near", path, "--limit", "1", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["totals"]["matches"], 2);
    assert_eq!(doc["matches"].as_array().unwrap().len(), 1);
    let found = match_entry(&doc, "auth-7f3k");
    assert_eq!(found["totals"]["reasons"], 5);
    assert_eq!(found["reasons"].as_array().unwrap().len(), 1);
    assert_eq!(found["reasons"][0]["line"], 1);
    let zero = repo.tonka(&["near", path, "--limit", "0", "--json"]);
    let counts = json_doc(&zero.stdout);
    assert_eq!(counts["matches"], json!([]));
    assert_eq!(counts["totals"], doc["totals"]);
    assert_eq!(
        repo.tonka(&["near", path, "--limit", "0"]).stdout,
        format!("{path}\nmatches 2\n")
    );
}

#[test]
fn near_explains_file_anchors_and_commits() {
    let repo = mixed_repo();
    let newest = short_hash(&repo, "HEAD");
    let oldest = short_hash(&repo, "HEAD~1");

    let run = repo.tonka(&["near", "src/auth/webauthn.ts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let expected = text(&[
        "src/auth/webauthn.ts",
        "matches 2",
        "",
        "auth-7f3k  open  Passkey login",
        "  anchor src/auth/webauthn.ts:1  TODO validate challenge",
        "  anchor src/auth/webauthn.ts:2  TODO handle timeout",
        "  anchor src/auth/webauthn.ts:4  TODO verify signature",
        &format!("  commit {newest} wire challenge endpoint"),
        &format!("  commit {oldest} add credentials model"),
        "",
        "bill-2m9q  open  PDF invoices",
        "  anchor src/auth/webauthn.ts:3  FIXME render totals",
    ]);
    assert_eq!(run.stdout, expected, "{}", run.stdout);
}

#[test]
fn near_line_puts_the_exact_anchor_first() {
    let repo = mixed_repo();
    let newest = short_hash(&repo, "HEAD");
    let oldest = short_hash(&repo, "HEAD~1");

    let run = repo.tonka(&["near", "src/auth/webauthn.ts:2"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let expected = text(&[
        "src/auth/webauthn.ts:2",
        "matches 2",
        "",
        "auth-7f3k  open  Passkey login",
        "  anchor src/auth/webauthn.ts:2  TODO handle timeout",
        "  anchor src/auth/webauthn.ts:1  TODO validate challenge",
        "  anchor src/auth/webauthn.ts:4  TODO verify signature",
        &format!("  commit {newest} wire challenge endpoint"),
        &format!("  commit {oldest} add credentials model"),
        "",
        "bill-2m9q  open  PDF invoices",
        "  anchor src/auth/webauthn.ts:3  FIXME render totals",
    ]);
    assert_eq!(run.stdout, expected, "{}", run.stdout);

    let doc = json_doc(
        &repo
            .tonka(&["near", "src/auth/webauthn.ts:2", "--json"])
            .stdout,
    );
    let reasons = doc["matches"][0]["reasons"].as_array().unwrap();
    // Only the requested line is an exact-line anchor; the rest of the file
    // ranks below it even though it comes first in the file.
    assert_eq!(
        reasons
            .iter()
            .map(|reason| reason["reason"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "anchor-line",
            "anchor-file",
            "anchor-file",
            "commit",
            "commit"
        ],
        "{}",
        doc["matches"][0]
    );
    assert_eq!(reasons[0]["line"], 2);
    assert_eq!(reasons[0]["text"], "handle timeout");
}

#[test]
fn near_shared_line_ties_break_by_id() {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    // `bill-2m9q` comes first in the file, so ID order is not scan order.
    repo.write(
        "src/shared.ts",
        "// TODO(bill-2m9q): second first TODO(auth-7f3k): first second\n",
    );
    repo.commit("start");

    let run = repo.tonka(&["near", "src/shared.ts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let expected = text(&[
        "src/shared.ts",
        "matches 2",
        "",
        "auth-7f3k  open  Passkey login",
        "  anchor src/shared.ts:1  TODO first second",
        "",
        "bill-2m9q  open  PDF invoices",
        "  anchor src/shared.ts:1  TODO second first",
    ]);
    assert_eq!(run.stdout, expected, "{}", run.stdout);

    let doc = json_doc(&repo.tonka(&["near", "src/shared.ts", "--json"]).stdout);
    let ids: Vec<&str> = doc["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|found| found["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["auth-7f3k", "bill-2m9q"]);
    for found in doc["matches"].as_array().unwrap() {
        assert_eq!(found["reasons"][0]["reason"], "anchor-file");
        assert_eq!(found["reasons"][0]["line"], 1);
    }
}

#[test]
fn near_path_with_spaces_and_a_line() {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write(
        "docs/my plan.md",
        "Notes\n// TODO(auth-7f3k): plan the work\n",
    );
    repo.commit("write plan\n\nWork: auth-7f3k");
    let hash = short_hash(&repo, "HEAD");

    let run = repo.tonka(&["near", "docs/my plan.md:2"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let expected = text(&[
        "docs/my plan.md:2",
        "matches 1",
        "",
        "auth-7f3k  open  Passkey login",
        "  anchor docs/my plan.md:2  TODO plan the work",
        &format!("  commit {hash} write plan"),
    ]);
    assert_eq!(run.stdout, expected, "{}", run.stdout);

    let doc = json_doc(&repo.tonka(&["near", "docs/my plan.md:2", "--json"]).stdout);
    assert_eq!(doc["path"], "docs/my plan.md");
    assert_eq!(doc["line"], 2);
    assert_eq!(doc["matches"][0]["reasons"][0]["reason"], "anchor-line");
    assert_eq!(doc["matches"][0]["reasons"][0]["path"], "docs/my plan.md");
}

#[test]
fn near_directory_reads_anchors_and_commits_under_it() {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write("src/auth.ts", "// TODO(auth-7f3k): challenge\n");
    repo.commit("add auth\n\nWork: auth-7f3k");
    repo.write("src/bill/pdf.ts", "// FIXME(bill-2m9q): totals\n");
    repo.commit("add bill\n\nWork: bill-2m9q");
    // A commit that only touched a path outside `src` is not near the folder.
    repo.write("docs/note.md", "TODO(note-0000): outside\n");
    repo.commit("write note\n\nWork: note-0000");
    let auth = short_hash(&repo, "HEAD~2");
    let bill = short_hash(&repo, "HEAD~1");

    let run = repo.tonka(&["near", "src"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let expected = text(&[
        "src",
        "matches 2",
        "",
        "auth-7f3k  open  Passkey login",
        "  anchor src/auth.ts:1  TODO challenge",
        &format!("  commit {auth} add auth"),
        "",
        "bill-2m9q  open  PDF invoices",
        "  anchor src/bill/pdf.ts:1  FIXME totals",
        &format!("  commit {bill} add bill"),
    ]);
    assert_eq!(run.stdout, expected, "{}", run.stdout);
    assert!(!run.stdout.contains("note-0000"), "{}", run.stdout);
}

#[test]
fn near_without_matches_succeeds() {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write("src/empty.ts", "export const empty = 1;\n");
    repo.commit("start");

    let run = repo.tonka(&["near", "src/empty.ts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(run.stdout, "src/empty.ts\nmatches 0\n");

    // A path that never existed is not an error either.
    let run = repo.tonka(&["near", "src/never.ts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(run.stdout, "src/never.ts\nmatches 0\n");

    let doc = json_doc(&repo.tonka(&["near", "src/empty.ts", "--json"]).stdout);
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["path"], "src/empty.ts");
    assert!(doc["line"].is_null());
    assert_eq!(doc["matches"], json!([]));
}

#[test]
fn near_skips_anchors_in_ignored_files_but_keeps_history() {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write(".ignore", "docs/\n");
    repo.commit("ignore docs");
    repo.write("docs/guide.md", "Example: TODO(auth-7f3k): copy me\n");
    repo.commit("add docs");

    // The example anchor is ignored and its commit has no trailer.
    let run = repo.tonka(&["near", "docs/guide.md"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(run.stdout, "docs/guide.md\nmatches 0\n");

    // History still relates the path: the anchor stays out, the commit does
    // not.
    repo.write(
        "docs/guide.md",
        "Example: TODO(auth-7f3k): copy me\nMore text.\n",
    );
    repo.commit("link docs\n\nWork: auth-7f3k");

    let doc = json_doc(&repo.tonka(&["near", "docs/guide.md", "--json"]).stdout);
    assert_eq!(doc["matches"].as_array().unwrap().len(), 1, "{doc}");
    assert_eq!(doc["matches"][0]["id"], "auth-7f3k");
    let reasons = doc["matches"][0]["reasons"].as_array().unwrap();
    assert_eq!(reasons.len(), 1, "{}", doc["matches"][0]);
    assert_eq!(reasons[0]["reason"], "commit");
    assert_eq!(reasons[0]["subject"], "link docs");
    assert!(!doc.to_string().contains("copy me"), "{doc}");

    let run = repo.tonka(&["near", "docs/guide.md"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!run.stdout.contains("anchor "), "{}", run.stdout);
    assert!(!run.stdout.contains("copy me"), "{}", run.stdout);
}

#[test]
fn near_closed_and_unknown_items_keep_status_and_title() {
    let repo = Repo::git_init();
    repo.write_items(&["bill-2m9q  PDF invoices", "auth-7f3k  Passkey login"]);
    repo.write("src/bill.ts", "export const invoice = 1;\n");
    repo.commit("add invoice\n\nWork: bill-2m9q");
    repo.remove_item("bill-2m9q");
    repo.commit("close bill\n\nWork: bill-2m9q");
    repo.write(
        "src/mixed.ts",
        "// TODO(bill-2m9q): closed but related\n\
         // TODO(ghost-0000): never filed\n",
    );
    repo.commit("mix anchors");

    let run = repo.tonka(&["near", "src/mixed.ts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert!(
        run.stdout.contains("\nbill-2m9q  done  PDF invoices\n"),
        "{}",
        run.stdout
    );
    // An unknown item keeps its ID and status but never a title, so the
    // header has no trailing spaces.
    assert!(
        run.stdout.lines().any(|line| line == "ghost-0000  unknown"),
        "{}",
        run.stdout
    );
    assert!(
        !run.stdout.contains("ghost-0000  unknown  "),
        "{}",
        run.stdout
    );

    let doc = json_doc(&repo.tonka(&["near", "src/mixed.ts", "--json"]).stdout);
    let bill = match_entry(&doc, "bill-2m9q");
    assert_eq!(bill["status"], "done");
    assert_eq!(bill["title"], "PDF invoices");
    let ghost = match_entry(&doc, "ghost-0000");
    assert_eq!(ghost["status"], "unknown");
    assert!(ghost["title"].is_null());
}

#[test]
fn near_json_has_the_documented_shape() {
    let repo = mixed_repo();
    let newest = short_hash(&repo, "HEAD");
    let oldest = short_hash(&repo, "HEAD~1");

    let doc = json_doc(
        &repo
            .tonka(&["near", "src/auth/webauthn.ts", "--json"])
            .stdout,
    );
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["path"], "src/auth/webauthn.ts");
    assert!(doc["line"].is_null());
    assert_eq!(doc.as_object().unwrap().len(), 4, "{doc}");

    let matches = doc["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2, "{doc}");
    assert_eq!(
        matches[0],
        json!({
            "id": "auth-7f3k",
            "status": "open",
            "title": "Passkey login",
            "reasons": [
                {"reason": "anchor-file", "path": "src/auth/webauthn.ts", "line": 1, "column": 4, "kind": "TODO", "text": "validate challenge"},
                {"reason": "anchor-file", "path": "src/auth/webauthn.ts", "line": 2, "column": 4, "kind": "TODO", "text": "handle timeout"},
                {"reason": "anchor-file", "path": "src/auth/webauthn.ts", "line": 4, "column": 4, "kind": "TODO", "text": "verify signature"},
                {"reason": "commit", "hash": newest, "subject": "wire challenge endpoint"},
                {"reason": "commit", "hash": oldest, "subject": "add credentials model"},
            ],
        }),
        "{}",
        matches[0]
    );
    assert_eq!(
        matches[1],
        json!({
            "id": "bill-2m9q",
            "status": "open",
            "title": "PDF invoices",
            "reasons": [
                {"reason": "anchor-file", "path": "src/auth/webauthn.ts", "line": 3, "column": 4, "kind": "FIXME", "text": "render totals"},
            ],
        }),
        "{}",
        matches[1]
    );

    let doc = json_doc(
        &repo
            .tonka(&["near", "src/auth/webauthn.ts:2", "--json"])
            .stdout,
    );
    assert_eq!(doc["line"], 2);
    assert_eq!(doc["matches"][0]["reasons"][0]["reason"], "anchor-line");
    assert_eq!(doc["matches"][0]["reasons"][0]["line"], 2);
}

#[test]
fn near_line_report_snapshots() {
    let repo = mixed_repo();

    let run = repo.tonka(&["near", "src/auth/webauthn.ts:2"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["near", "src/auth/webauthn.ts:2", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_snapshot!("near_line_report_snapshots_json", run.stdout);
}

#[test]
fn near_rejects_bad_targets() {
    let repo = mixed_repo();
    let outside = repo.path().parent().unwrap().join("outside.ts");
    let outside = outside.to_str().unwrap();
    let cases: [(&[&str], &str); 4] = [
        (
            &["near", ""],
            "expected a path, optionally followed by :line",
        ),
        (
            &["near", "src/auth/webauthn.ts:0"],
            "line numbers start at 1",
        ),
        (
            &["near", "src/../outside.ts"],
            "path is outside the repository",
        ),
        (&["near", outside], "path is outside the repository"),
    ];

    for (args, message) in cases {
        let run = repo.tonka(args);
        assert_eq!(run.code, 2, "{args:?}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, format!("tonka: {message}\n"), "{args:?}");

        let mut json_args = args.to_vec();
        json_args.push("--json");
        let run = repo.tonka(&json_args);
        assert_eq!(run.code, 2, "{json_args:?}: {}", run.stderr);
        assert_eq!(run.stderr, format!("tonka: {message}\n"), "{json_args:?}");
        let doc = json_doc(&run.stdout);
        assert_eq!(doc["schema"], 1, "{args:?}");
        assert_eq!(doc["error"]["code"], "invalid_input", "{args:?}");
        assert_eq!(doc["error"]["message"], message, "{args:?}");
    }
}

/// A folder named `[id]` is a real route folder, not a character class.
#[test]
fn brackets_in_a_path_are_not_a_git_glob() {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write("app/[id]/page.tsx", "// TODO(auth-7f3k): bracket route\n");
    repo.commit("bracket route\n\nWork: auth-7f3k");
    repo.write("app/i/page.tsx", "// TODO(bill-2m9q): plain route\n");
    repo.commit("plain route\n\nWork: bill-2m9q");

    let doc = json_doc(&repo.tonka(&["near", "app/[id]/page.tsx", "--json"]).stdout);
    let ids: Vec<&str> = doc["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["auth-7f3k"], "{doc}");

    // The directory still covers everything under it.
    let doc = json_doc(&repo.tonka(&["near", "app", "--json"]).stdout);
    let ids: Vec<&str> = doc["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["auth-7f3k", "bill-2m9q"], "{doc}");
}

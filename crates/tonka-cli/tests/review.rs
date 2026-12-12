//! End-to-end tests of `tonka review`: the merge-base diff, item statuses,
//! anchors, commits and the text and JSON contracts.

mod common;

use common::Repo;
use insta::assert_snapshot;
use serde_json::Value;

const ITEMS: &str = "# tonka 1
auth-7f3k  Passkey login
bill-2m9q  PDF invoices
";

fn base_repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write(
        "src/auth.ts",
        "// TODO(auth-7f3k): start challenge\n\
         // TODO(auth-7f3k): old challenge\n\
         // TODO(auth-7f3k): keep this\n",
    );
    repo.write("src/bill/pdf.ts", "// TODO(bill-2m9q): render totals\n");
    repo.commit("start\n\nWork: auth-7f3k");
    repo
}

/// A branch with every kind of finding: a new, an edited and a removed item,
/// added and removed anchors, two items in one commit, an unlinked commit and
/// an unknown item. `main` moves on after the branch point.
fn mixed_repo() -> Repo {
    let repo = base_repo();
    repo.git(&["checkout", "-q", "-b", "feature-passkeys"]);

    repo.write_item("auth-0001  Passkey challenge");
    repo.write(
        "src/auth.ts",
        "// TODO(auth-7f3k): start challenge\n\
         // TODO(auth-7f3k): validate challenge\n\
         // TODO(auth-7f3k): keep this\n\
         // TODO(auth-7f3k): verify signature\n",
    );
    repo.commit("add challenge item\n\nWork: auth-0001");

    repo.write_item("auth-7f3k  Passkey sign-in");
    repo.commit("rename passkey item\n\nWork: auth-7f3k");

    repo.remove_item("bill-2m9q");
    std::fs::remove_file(repo.path().join("src/bill/pdf.ts")).unwrap();
    repo.commit("close bill\n\nWork: bill-2m9q");

    repo.write("src/shared.ts", "export const shared = 1;\n");
    repo.commit("share flow\n\nWork: auth-7f3k\nWork: bill-2m9q");

    repo.write("src/unlinked.ts", "export const scanner = 1;\n");
    repo.commit("refactor scanner");

    repo.write("src/next.ts", "// TODO(next-0000): wire the queue\n");
    repo.commit("queue next steps\n\nWork: next-0000");

    // The base advances after the branch point. None of this is part of the
    // branch under review.
    repo.git(&["checkout", "-q", "main"]);
    repo.write("docs/base-only.md", "the base moved on\n");
    repo.commit("base work");
    repo.git(&["checkout", "-q", "feature-passkeys"]);
    repo
}

fn json_doc(stdout: &str) -> Value {
    serde_json::from_str(stdout)
        .unwrap_or_else(|err| panic!("stdout is not one JSON document: {err}\n{stdout}"))
}

fn item<'a>(doc: &'a Value, id: &str) -> &'a Value {
    doc["items"]
        .as_array()
        .unwrap_or_else(|| panic!("no items array in {doc}"))
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("item {id} missing from {}", doc["items"]))
}

fn commit_with_subject<'a>(doc: &'a Value, subject: &str) -> &'a Value {
    doc["commits"]
        .as_array()
        .unwrap_or_else(|| panic!("no commits array in {doc}"))
        .iter()
        .find(|commit| commit["subject"] == subject)
        .unwrap_or_else(|| panic!("commit {subject:?} missing from {}", doc["commits"]))
}

fn commit_hashes(item: &Value) -> Vec<String> {
    item["commits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|commit| commit["hash"].as_str().unwrap().to_owned())
        .collect()
}

/// `(path, line, column, kind, text)` for every anchor in the array.
fn anchors(value: &Value) -> Vec<(String, u64, u64, String, String)> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|anchor| {
            (
                anchor["path"].as_str().unwrap().to_owned(),
                anchor["line"].as_u64().unwrap(),
                anchor["column"].as_u64().unwrap(),
                anchor["kind"].as_str().unwrap().to_owned(),
                anchor["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn review_mixed_branch() {
    let repo = mixed_repo();

    let run = repo.tonka(&["review"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["review", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_snapshot!("review_mixed_branch_json", run.stdout);
}

#[test]
fn divergent_base_uses_the_merge_base() {
    let repo = mixed_repo();
    let merge_base = repo.git(&["merge-base", "HEAD", "main"]).trim().to_owned();
    let main_tip = repo.git(&["rev-parse", "main"]).trim().to_owned();
    assert_ne!(merge_base, main_tip);

    let run = repo.tonka(&["review", "--base", "main"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout
            .starts_with(&format!("base main  merge-base {}\n", &merge_base[..7])),
        "{}",
        run.stdout
    );
    assert!(!run.stdout.contains("base work"), "{}", run.stdout);
    assert!(!run.stdout.contains("docs/base-only.md"), "{}", run.stdout);

    let run = repo.tonka(&["review", "--base", "main", "--json"]);
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["base"].as_str(), Some("main"));
    assert_eq!(doc["merge_base"].as_str(), Some(merge_base.as_str()));
    assert_ne!(doc["merge_base"].as_str(), Some(main_tip.as_str()));

    let commits = doc["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 6, "{}", doc["commits"]);
    for commit in commits {
        assert_ne!(commit["hash"].as_str(), Some(main_tip.as_str()));
        assert_ne!(commit["subject"], "base work");
    }
    assert!(
        !doc["unlinked"]
            .as_array()
            .unwrap()
            .iter()
            .any(|commit| commit["subject"] == "base work")
    );
}

#[test]
fn a_commit_without_work_is_unlinked() {
    let repo = base_repo();
    repo.git(&["checkout", "-q", "-b", "feature-unlinked"]);
    repo.write("src/plain.ts", "export const scanner = 1;\n");
    repo.commit("refactor scanner");
    repo.write_item("auth-0001  A new item");
    repo.commit("add an item\n\nWork: auth-0001");

    let doc = json_doc(&repo.tonka(&["review", "--json"]).stdout);
    let unlinked = doc["unlinked"].as_array().unwrap();
    assert_eq!(unlinked.len(), 1, "{}", doc["unlinked"]);
    assert_eq!(unlinked[0]["subject"], "refactor scanner");

    let hash = unlinked[0]["hash"].as_str().unwrap().to_owned();
    let raw = commit_with_subject(&doc, "refactor scanner");
    assert_eq!(raw["hash"].as_str(), Some(hash.as_str()));
    assert_eq!(raw["work"].as_array().unwrap().len(), 0);

    for item in doc["items"].as_array().unwrap() {
        assert!(
            !commit_hashes(item).contains(&hash),
            "unlinked commit listed under {}",
            item["id"]
        );
    }

    let text = repo.tonka(&["review"]).stdout;
    assert!(
        text.contains(&format!("unlinked commits\n  {hash} refactor scanner\n")),
        "{text}"
    );
    // Item blocks indent commit lines by four spaces, the unlinked list by two.
    assert!(
        !text.contains(&format!("    {hash} refactor scanner")),
        "{text}"
    );
}

#[test]
fn a_commit_with_two_work_lines_links_both_items() {
    let repo = mixed_repo();
    let doc = json_doc(&repo.tonka(&["review", "--json"]).stdout);

    let shared = commit_with_subject(&doc, "share flow");
    let work: Vec<&str> = shared["work"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert_eq!(work, ["auth-7f3k", "bill-2m9q"]);

    let hash = shared["hash"].as_str().unwrap();
    assert!(
        commit_hashes(item(&doc, "auth-7f3k"))
            .iter()
            .any(|h| h == hash)
    );
    assert!(
        commit_hashes(item(&doc, "bill-2m9q"))
            .iter()
            .any(|h| h == hash)
    );
    assert!(
        !commit_hashes(item(&doc, "auth-0001"))
            .iter()
            .any(|h| h == hash)
    );

    let text = repo.tonka(&["review"]).stdout;
    assert_eq!(
        text.matches(&format!("    {hash} share flow\n")).count(),
        2,
        "{text}"
    );
}

#[test]
fn a_reverted_closure_is_not_the_next_closure() {
    let repo = Repo::git_init();
    let id = "auth-7f3k";
    repo.write_items(&["auth-7f3k  Login"]);
    repo.write("login.rs", "fn login() {}\n");
    repo.commit("plan\n\nWork: auth-7f3k");
    repo.git(&["checkout", "-qb", "feature"]);
    assert_eq!(repo.tonka(&["done", id]).code, 0);
    repo.commit("first closure\n\nWork: auth-7f3k");
    repo.git(&["revert", "--no-edit", "HEAD"]);
    assert_eq!(repo.tonka(&["done", id]).code, 0);

    let query = |args: &[&str]| {
        let run = repo.tonka(args);
        assert_eq!(run.code, 0, "{args:?}: {}", run.stderr);
        json_doc(&run.stdout)
    };
    let check_status = |expected: &str| {
        let review = query(&["review", "--base", "main", "--json"]);
        let near = query(&["near", "login.rs", "--json"]);
        let show = query(&["show", id, "--json"]);
        assert_eq!(show["status"], expected);
        assert_eq!(item(&review, id)["status"], expected);
        assert_eq!(near["matches"][0]["id"], id);
        assert_eq!(near["matches"][0]["status"], expected);
    };
    check_status("pending");
    let pending = query(&["resume", id, "--json"]);
    assert_eq!(pending["title"], "Login");
    assert_eq!(pending["status"], "pending");
    assert!(pending["closed_by"].is_null());
    assert_eq!(
        query(&["why", "login.rs:1", "--json"])["items"][0]["status"],
        "pending"
    );
    assert!(
        query(&["ls", "--done", "--json"])["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(repo.tonka(&["show", id, "--trailers"]).code, 2);

    repo.commit("second closure\n\nWork: auth-7f3k");
    check_status("done");
    let hash = repo.git(&["rev-parse", "--short", "HEAD"]);
    let done = query(&["ls", "--done", "--json"]);
    assert_eq!(done["items"].as_array().unwrap().len(), 1);
    assert_eq!(item(&done, id)["commit"], hash.trim());
    assert_eq!(
        query(&["resume", id, "--json"])["closed_by"]["hash"],
        hash.trim()
    );
}

#[test]
fn pending_deletion_keeps_head_text_even_without_trailers() {
    let repo = Repo::git_init();
    repo.write_items(&["auth-7f3k  Login  @nil  | Keep this"]);
    repo.commit("plan");
    assert_eq!(repo.tonka(&["done", "auth-7f3k"]).code, 0);
    repo.git(&["add", "-u"]);
    let run = repo.tonka(&["show", "auth-7f3k", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["status"], "pending");
    assert_eq!(doc["title"], "Login");
    assert_eq!(doc["owners"][0], "nil");
    assert_eq!(doc["description"], "Keep this");
    assert_eq!(doc["commits"], serde_json::json!([]));
    repo.git(&[
        "restore",
        "--source=HEAD",
        "--staged",
        "--worktree",
        "TONKA",
    ]);
    assert!(
        repo.tonka(&["show", "auth-7f3k"])
            .stdout
            .starts_with("auth-7f3k open")
    );
}

#[test]
fn committed_review_uses_head_for_sources_items_and_ignore_rules() {
    let repo = base_repo();
    repo.git(&["checkout", "-qb", "feature"]);
    repo.write("src/.ignore", "skip.rs\n");
    repo.write("src/skip.rs", "// TODO(skip-1234): excluded\n");
    repo.write("src/login.rs", "// TODO(auth-7f3k): committed\n");
    let utf16: Vec<_> = "\u{feff}// TODO(auth-7f3k): wide\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    repo.write_bytes("src/wide.rs", &utf16);
    repo.write_item("auth-7f3k  Committed title");
    repo.remove_item("bill-2m9q");
    repo.commit("implement\n\nWork: auth-7f3k");
    let clean = repo.tonka(&["review", "--base", "main", "--json"]);
    assert_eq!(clean.code, 0, "{}", clean.stderr);
    assert_eq!(
        item(&json_doc(&clean.stdout), "auth-7f3k")["anchors"]["added"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    repo.write("src/.ignore", "login.rs\n");
    repo.write("src/wide.rs", "staged\n");
    repo.write_item("auth-7f3k  Staged title");
    repo.git(&["add", "-A"]);
    repo.remove_item("auth-7f3k");
    repo.write("src/login.rs", "// TODO(auth-7f3k): dirty\n");
    repo.write("new.rs", "// TODO(new-0000): untracked\n");
    // Local attributes can turn patches into binary summaries, even for
    // a diff between two commits.
    repo.write(".gitattributes", "TONKA/* -diff\n");
    let before = repo.git(&["status", "--porcelain"]);
    let run = repo.tonka(&["review", "--base", "main", "--committed", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, clean.stdout);
    assert_eq!(repo.git(&["status", "--porcelain"]), before);
    let local = repo.tonka(&["review", "--base", "main", "--json"]);
    assert!(local.stdout.contains("new-0000"));
    assert!(local.stdout.contains("skip-1234"));
    assert_eq!(
        item(&json_doc(&local.stdout), "auth-7f3k")["status"],
        "pending"
    );
}

#[test]
fn review_limits_each_list_after_counting() {
    let repo = mixed_repo();
    let run = |n: &str| {
        let run = repo.tonka(&["review", "--base", "main", "--limit", n, "--json"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        json_doc(&run.stdout)
    };
    let zero = run("0");
    let one = run("1");
    assert_eq!(zero["totals"], one["totals"]);
    assert_eq!(one["totals"]["commits"], 6);
    assert_eq!(one["totals"]["items"], 4);
    assert_eq!(one["totals"]["unlinked"], 1);
    assert_eq!(
        one["totals"]["anchors"],
        serde_json::json!({"added": 3, "removed": 2})
    );
    for key in ["items", "commits", "unlinked"] {
        assert_eq!(zero[key], serde_json::json!([]));
        assert_eq!(one[key].as_array().unwrap().len(), 1);
    }
    assert_eq!(one["items"][0]["id"], "auth-0001");
    assert_eq!(one["commits"][0]["subject"], "queue next steps");
    let text = repo.tonka(&["review", "--base", "main", "--limit", "0"]);
    assert_eq!(text.stdout.lines().count(), 2);
    assert!(text.stdout.contains("commits 6  items 4"));
}

#[test]
fn review_limits_each_items_anchors_and_commits_independently() {
    let repo = base_repo();
    repo.git(&["checkout", "-qb", "feature"]);
    repo.write(
        "src/auth.ts",
        "// TODO(auth-7f3k): first\n// TODO(auth-7f3k): second\n",
    );
    repo.commit("change anchors\n\nWork: auth-7f3k");
    repo.commit("finish\n\nWork: auth-7f3k");
    let run = repo.tonka(&["review", "--committed", "--limit", "1", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let doc = json_doc(&run.stdout);
    let auth = item(&doc, "auth-7f3k");
    assert_eq!(
        auth["totals"],
        serde_json::json!({"commits": 2, "anchors": {"added": 2, "removed": 3}})
    );
    for side in ["added", "removed"] {
        assert_eq!(auth["anchors"][side].as_array().unwrap().len(), 1);
        assert_eq!(auth["anchors"][side][0]["line"], 1);
    }
    assert_eq!(auth["commits"].as_array().unwrap().len(), 1);
    assert_eq!(auth["commits"][0]["subject"], "finish");
}

#[test]
fn open_and_done_items_keep_their_titles() {
    let repo = mixed_repo();

    let run = repo.tonka(&["review"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout.contains("\nauth-7f3k  open  Passkey sign-in\n"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("\nbill-2m9q  done  PDF invoices\n"),
        "{}",
        run.stdout
    );

    let doc = json_doc(&repo.tonka(&["review", "--json"]).stdout);
    let auth = item(&doc, "auth-7f3k");
    assert_eq!(auth["status"], "open");
    assert_eq!(auth["title"], "Passkey sign-in");
    let bill = item(&doc, "bill-2m9q");
    assert_eq!(bill["status"], "done");
    assert_eq!(bill["title"], "PDF invoices");
}

#[test]
fn added_anchors_use_current_lines_and_removed_ones_use_base_lines() {
    let repo = mixed_repo();
    let doc = json_doc(&repo.tonka(&["review", "--json"]).stdout);

    let auth = item(&doc, "auth-7f3k");
    assert_eq!(
        anchors(&auth["anchors"]["added"]),
        [
            (
                "src/auth.ts".to_owned(),
                2,
                4,
                "TODO".to_owned(),
                "validate challenge".to_owned()
            ),
            (
                "src/auth.ts".to_owned(),
                4,
                4,
                "TODO".to_owned(),
                "verify signature".to_owned()
            ),
        ]
    );
    assert_eq!(
        anchors(&auth["anchors"]["removed"]),
        [(
            "src/auth.ts".to_owned(),
            2,
            4,
            "TODO".to_owned(),
            "old challenge".to_owned()
        )]
    );

    let bill = item(&doc, "bill-2m9q");
    assert!(bill["anchors"]["added"].as_array().unwrap().is_empty());
    assert_eq!(
        anchors(&bill["anchors"]["removed"]),
        [(
            "src/bill/pdf.ts".to_owned(),
            1,
            4,
            "TODO".to_owned(),
            "render totals".to_owned()
        )]
    );

    let text = repo.tonka(&["review"]).stdout;
    assert!(
        text.contains("    + src/auth.ts:4  TODO verify signature\n"),
        "{text}"
    );
    assert!(
        text.contains("    - src/auth.ts:2  TODO old challenge\n"),
        "{text}"
    );
}

#[test]
fn item_files_report_added_edited_and_removed() {
    let repo = mixed_repo();
    let doc = json_doc(&repo.tonka(&["review", "--json"]).stdout);

    assert_eq!(item(&doc, "auth-0001")["change"], "added");
    assert_eq!(item(&doc, "auth-7f3k")["change"], "edited");
    assert_eq!(item(&doc, "bill-2m9q")["change"], "removed");
    assert!(item(&doc, "next-0000")["change"].is_null());

    let text = repo.tonka(&["review"]).stdout;
    assert_eq!(text.matches("  item added\n").count(), 1, "{text}");
    assert_eq!(text.matches("  item edited\n").count(), 1, "{text}");
    assert_eq!(text.matches("  item removed\n").count(), 1, "{text}");
}

#[test]
fn unknown_items_from_an_anchor_and_a_trailer_have_no_title() {
    let repo = base_repo();
    repo.git(&["checkout", "-q", "-b", "feature-unknown"]);
    repo.write("src/ghost.ts", "// TODO(ghost-0000): not filed\n");
    repo.commit("ghost anchor");
    repo.write("src/trailer.ts", "export const t = 1;\n");
    repo.commit("trailer only\n\nWork: queue-9z8y");

    let doc = json_doc(&repo.tonka(&["review", "--json"]).stdout);

    let ghost = item(&doc, "ghost-0000");
    assert_eq!(ghost["status"], "unknown");
    assert!(ghost["title"].is_null());
    assert!(ghost["change"].is_null());
    assert_eq!(
        anchors(&ghost["anchors"]["added"]),
        [(
            "src/ghost.ts".to_owned(),
            1,
            4,
            "TODO".to_owned(),
            "not filed".to_owned()
        )]
    );

    let queue = item(&doc, "queue-9z8y");
    assert_eq!(queue["status"], "unknown");
    assert!(queue["title"].is_null());
    assert_eq!(queue["commits"][0]["subject"], "trailer only");

    let text = repo.tonka(&["review"]).stdout;
    assert!(
        text.lines().any(|line| line == "ghost-0000  unknown"),
        "{text}"
    );
    assert!(
        text.lines().any(|line| line == "queue-9z8y  unknown"),
        "{text}"
    );
}

#[test]
fn review_errors() {
    let repo = mixed_repo();

    let run = repo.tonka(&["review", "--base", "nope"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, "tonka: unknown base \"nope\"\n");

    let run = repo.tonka(&["review", "--base", "nope", "--json"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stderr, "tonka: unknown base \"nope\"\n");
    assert_eq!(run.stdout.lines().count(), 1);
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["error"]["code"], "invalid_input");
    assert_eq!(doc["error"]["message"], "unknown base \"nope\"");

    let plain = Repo::plain();
    let run = plain.tonka(&["review"]);
    assert_eq!(run.code, 2);
    assert!(
        run.stderr.contains("needs a git repository"),
        "{}",
        run.stderr
    );
}

#[test]
fn ignored_example_anchors_do_not_appear() {
    let repo = base_repo();
    repo.write(".ignore", "/skills/\n");
    repo.commit("ignore generated docs");
    repo.git(&["checkout", "-q", "-b", "feature-skills"]);
    repo.write(
        "skills/example/SKILL.md",
        "Examples: TODO(auth-7f3k): example step and TODO(demo-0000): example.\n",
    );
    repo.write("src/control.ts", "// TODO(demo-0000): the real finding\n");
    repo.commit("add skill examples");

    let run = repo.tonka(&["review", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!run.stdout.contains("skills/"), "{}", run.stdout);
    assert!(!run.stdout.contains("auth-7f3k"), "{}", run.stdout);

    let doc = json_doc(&run.stdout);
    let items = doc["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", doc["items"]);
    assert_eq!(items[0]["id"], "demo-0000");
    assert_eq!(items[0]["status"], "unknown");
    assert_eq!(
        anchors(&items[0]["anchors"]["added"]),
        [(
            "src/control.ts".to_owned(),
            1,
            4,
            "TODO".to_owned(),
            "the real finding".to_owned()
        )]
    );

    let text = repo.tonka(&["review"]).stdout;
    assert!(!text.contains("skills/"), "{text}");
    assert!(!text.contains("auth-7f3k"), "{text}");
}

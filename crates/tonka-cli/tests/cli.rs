//! End-to-end tests of every command against a real git repo. Text and JSON
//! output are snapshots: they are a contract (ADR-0006), so any change has to
//! show up in a reviewed diff.

mod common;

use common::Repo;
use insta::assert_snapshot;

const ITEMS: &str = "# tonka 1
auth-7f3k  Passkey login  @nil  | Store WebAuthn credentials per user, fall back to password.
bill-2m9q  PDF invoices
";

/// The example feature from DESIGN.md, with two commits that carry trailers.
fn passkey_repo() -> Repo {
    let repo = Repo::git_init();
    repo.write("TONKA", ITEMS);
    repo.write(
        "src/auth/webauthn.ts",
        "export function save() {\n  // TODO(auth-7f3k): validate challenge before saving\n}\n",
    );
    repo.write(
        "src/auth/routes.ts",
        "// TODO(auth-7f3k): /passkeys/register endpoint\n",
    );
    repo.write(
        "src/db/schema.sql",
        "create table users (id int);\n-- TODO(auth-7f3k): credentials table\n",
    );
    repo.commit("add credentials model\n\nWork: auth-7f3k");
    repo.commit("bump dependencies");
    repo.commit("webauthn route skeleton\n\nWork: bill-2m9q\nWork: auth-7f3k");
    repo
}

fn is_id_in(area: &str, s: &str) -> bool {
    tonka_core::id::Id::parse(s).is_some_and(|id| id.area() == area)
}

#[test]
fn show_open_item() {
    let repo = passkey_repo();
    let run = repo.tonka(&["show", "auth-7f3k"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_snapshot!(run.stdout);
}

#[test]
fn show_open_item_json() {
    let repo = passkey_repo();
    let run = repo.tonka(&["show", "auth-7f3k", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!(run.stdout);
}

#[test]
fn show_from_a_subfolder() {
    let repo = passkey_repo();
    let from_root = repo.tonka(&["show", "auth-7f3k"]);
    let from_sub = repo.tonka_in("src/auth", &["show", "auth-7f3k"]);
    assert_eq!(from_sub.code, 0, "{}", from_sub.stderr);
    assert_eq!(from_sub.stdout, from_root.stdout);
}

#[test]
fn show_closed_item_from_history() {
    let repo = passkey_repo();
    repo.write("TONKA", &ITEMS.replace("bill-2m9q  PDF invoices\n", ""));
    repo.commit("pdf invoices\n\nWork: bill-2m9q");
    let run = repo.tonka(&["show", "bill-2m9q"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!(run.stdout);
}

#[test]
fn show_without_git() {
    let repo = Repo::plain();
    repo.write("TONKA", ITEMS);
    repo.write("a.ts", "// TODO(bill-2m9q)\n");
    let run = repo.tonka(&["show", "bill-2m9q"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!(run.stdout);
}

#[test]
fn show_errors() {
    let repo = passkey_repo();

    let run = repo.tonka(&["show", "zzz-0000"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, "tonka: no item zzz-0000\n");

    let run = repo.tonka(&["show", "not-an-id"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stderr, "tonka: invalid id \"not-an-id\"\n");

    let run = repo.tonka(&["show"]);
    assert_eq!(run.code, 2);
}

#[test]
fn new_creates_the_items_file() {
    let repo = Repo::git_init();
    let run = repo.tonka(&[
        "new",
        "Passkey   login",
        "--area",
        "auth",
        "--owner",
        "nil",
        "--desc",
        "Store credentials.",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let id = run.stdout.strip_suffix('\n').unwrap();
    assert!(is_id_in("auth", id), "{id}");
    assert_eq!(
        repo.read("TONKA"),
        format!("# tonka 1\n{id}  Passkey login  @nil  | Store credentials.\n")
    );
}

#[test]
fn new_keeps_items_sorted() {
    let repo = Repo::git_init();
    repo.write("TONKA", "# tonka 1\nmmm-0000  Middle\n");
    let first = repo.tonka(&["new", "Later", "--area", "zzz"]).stdout;
    let second = repo
        .tonka(&["new", "Earlier", "--area", "aaa", "--json"])
        .stdout;
    let second: serde_json::Value = serde_json::from_str(&second).unwrap();
    assert_eq!(second["schema"], 1);
    let first = first.trim_end();
    let second = second["id"].as_str().unwrap();
    assert_eq!(
        repo.read("TONKA"),
        format!("# tonka 1\n{second}  Earlier\nmmm-0000  Middle\n{first}  Later\n")
    );
}

#[test]
fn new_takes_the_area_from_the_folder() {
    let repo = Repo::git_init();
    repo.write("TONKA", "# tonka 1\n");
    let run = repo.tonka_in("packages/billing/src", &["new", "PDF invoices"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(is_id_in("billing", run.stdout.trim_end()), "{}", run.stdout);
}

#[test]
fn new_errors() {
    let repo = Repo::git_init();
    repo.write("TONKA", "# tonka 1\n");

    let run = repo.tonka(&["new", "No area here"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        "tonka: cannot tell the area from the current directory, pass --area\n"
    );

    let run = repo.tonka(&["new", "Title", "--area", "Bad-Area"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("invalid area"), "{}", run.stderr);

    let run = repo.tonka(&["new", "a | b", "--area", "auth"]);
    assert_eq!(run.code, 2);

    repo.write("TONKA", "# tonka 2\n");
    let run = repo.tonka(&["new", "Title", "--area", "auth"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("version 2"), "{}", run.stderr);
    assert_eq!(repo.read("TONKA"), "# tonka 2\n");
}

#[test]
fn new_ids_avoid_anchors() {
    let repo = Repo::git_init();
    repo.write("TONKA", "# tonka 1\n");
    for _ in 0..20 {
        let run = repo.tonka(&["new", "Item", "--area", "a"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
    }
    let items = tonka_core::items::ItemsFile::parse(&repo.read("TONKA"));
    let mut ids: Vec<_> = items.items().map(|(_, item)| item.id.clone()).collect();
    assert_eq!(ids.len(), 20);
    let sorted = ids.clone();
    ids.sort();
    ids.dedup();
    assert_eq!(ids, sorted, "ids must be unique and sorted");
}

#[test]
fn lint_clean_repo() {
    let repo = passkey_repo();
    let run = repo.tonka(&["lint"]);
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "", "")
    );

    let run = repo.tonka(&["lint", "--json"]);
    assert_eq!(run.code, 0);
    assert_eq!(run.stdout, "{\"schema\":1,\"problems\":[]}\n");
}

#[test]
fn lint_reports_problems() {
    let repo = Repo::git_init();
    repo.write(
        "TONKA",
        "# tonka 1\nbill-2m9q  PDF invoices\nauth-7f3k  Passkey login\nauth-7f3k  Again\nnot an item\n",
    );
    repo.write(
        "src/a.ts",
        "// TODO(gone-1234): closed long ago\n// FIXME(bill-2m9q): fine\n",
    );
    let run = repo.tonka(&["lint"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stderr, "tonka: 5 problems\n");
    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["lint", "--json"]);
    assert_eq!(run.code, 1);
    assert_snapshot!("lint_reports_problems_json", run.stdout);
}

#[test]
fn lint_without_items_file() {
    let repo = Repo::git_init();
    repo.write("a.ts", "// TODO(auth-7f3k)\n");
    let run = repo.tonka(&["lint"]);
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stdout,
        "a.ts:1:4: anchor auth-7f3k points to no open item in TONKA\n"
    );
    assert_eq!(run.stderr, "tonka: 1 problem\n");
}

#[test]
fn usage_errors_exit_with_2() {
    let repo = Repo::plain();
    assert_eq!(repo.tonka(&[]).code, 2);
    assert_eq!(repo.tonka(&["frobnicate"]).code, 2);
    assert_eq!(repo.tonka(&["--help"]).code, 0);
}

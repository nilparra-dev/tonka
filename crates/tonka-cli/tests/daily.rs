//! End-to-end tests of the daily-use commands: `ls`, `done`, trailers in
//! `lint`, `lint --changed`, `--format github` and `help agents`.

mod common;

use common::Repo;
use insta::assert_snapshot;

const ITEMS: &str = "# tonka 1
auth-7f3k  Passkey login  @nil  | Store WebAuthn credentials per user, fall back to password.
auth-zzzz  Session timeout
bill-2m9q  PDF invoices  @ana @nil
";

fn repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write(
        "src/auth/webauthn.ts",
        "// TODO(auth-7f3k): validate challenge\n// FIXME(auth-7f3k): store counter\n",
    );
    repo.write("src/bill/pdf.ts", "// TODO(bill-2m9q): render totals\n");
    repo.commit("start\n\nWork: auth-7f3k");
    repo
}

#[test]
fn ls_open_items() {
    let repo = repo();
    let run = repo.tonka(&["ls"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["ls", "--area", "bill"]);
    assert_eq!(run.stdout, "bill-2m9q  1  PDF invoices  @ana @nil\n");

    let run = repo.tonka(&["ls", "--json", "--area", "auth"]);
    assert_snapshot!("ls_open_items_json", run.stdout);
}

#[test]
fn ls_on_empty_repo_prints_nothing() {
    let repo = Repo::git_init();
    let run = repo.tonka(&["ls"]);
    assert_eq!((run.code, run.stdout.as_str()), (0, ""));
    let run = repo.tonka(&["ls", "--done"]);
    assert_eq!((run.code, run.stdout.as_str()), (0, ""));
}

#[test]
fn done_refuses_while_anchors_remain() {
    let repo = repo();
    let run = repo.tonka(&["done", "auth-7f3k"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_snapshot!(run.stderr);
    assert_eq!(repo.item_ids(), ["auth-7f3k", "auth-zzzz", "bill-2m9q"]);
}

#[test]
fn done_closes_and_ls_done_lists() {
    let repo = repo();
    let run = repo.tonka(&["done", "auth-zzzz"]);
    assert_eq!(
        (run.code, run.stdout.as_str()),
        (0, "auth-zzzz done\n"),
        "{}",
        run.stderr
    );
    assert!(!repo.has_item("auth-zzzz"));
    repo.commit("drop session timeout\n\nWork: auth-zzzz");

    repo.write("src/bill/pdf.ts", "// totals rendered\n");
    let run = repo.tonka(&["done", "bill-2m9q", "--json"]);
    assert_eq!(
        run.stdout,
        "{\"schema\":1,\"id\":\"bill-2m9q\",\"status\":\"done\"}\n"
    );
    repo.commit("render totals\n\nWork: bill-2m9q");

    let run = repo.tonka(&["ls", "--done"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["ls", "--done", "--area", "bill", "--json"]);
    assert_snapshot!("done_closes_and_ls_done_lists_json", run.stdout);

    let run = repo.tonka(&["ls"]);
    assert_eq!(run.stdout, "auth-7f3k  2  Passkey login  @nil\n");
}

#[test]
fn done_errors() {
    let repo = repo();
    let run = repo.tonka(&["done", "gone-1234"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stderr, "tonka: gone-1234 is not open in TONKA\n");

    let run = repo.tonka(&["done", "nope"]);
    assert_eq!(run.code, 2);
}

#[test]
fn lint_checks_trailers() {
    let repo = repo();
    repo.commit("typo in trailer\n\nWork: auth-7f3x");
    repo.commit("free text\n\nWork: see the ticket");
    let run = repo.tonka(&["lint"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stderr, "tonka: 2 problems\n");
    assert_snapshot!(run.stdout);
}

#[test]
fn lint_accepts_trailers_of_closed_items() {
    let repo = repo();
    repo.tonka(&["done", "auth-zzzz"]);
    repo.commit("close\n\nWork: auth-zzzz");
    repo.commit("follow-up\n\nWork: auth-zzzz");
    let run = repo.tonka(&["lint"]);
    assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{}", run.stderr);
}

/// main has an old dangling anchor and an old bad trailer. The branch adds a
/// new dangling anchor, an untracked file with one, and a bad trailer.
fn changed_repo() -> Repo {
    let repo = repo();
    repo.write("src/old.ts", "// TODO(old-1234): from before tonka\n");
    repo.commit("old work\n\nWork: old-1234");
    repo.git(&["checkout", "-q", "-b", "auth-7f3k-passkeys"]);
    repo.write(
        "src/old.ts",
        "// TODO(old-1234): from before tonka\n// TODO(new-1234): fresh mistake\n",
    );
    repo.commit("branch work\n\nWork: new-5678");
    repo.write("src/untracked.ts", "// HACK(new-9999)\n");
    repo
}

#[test]
fn lint_changed_only_reports_new_problems() {
    let repo = changed_repo();
    let all = repo.tonka(&["lint"]);
    assert_eq!(all.code, 1);
    assert_eq!(all.stderr, "tonka: 5 problems\n");

    let run = repo.tonka(&["lint", "--changed"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stderr, "tonka: 3 problems\n");
    assert_snapshot!(run.stdout);

    let explicit = repo.tonka(&["lint", "--changed", "--base", "main"]);
    assert_eq!(explicit.stdout, run.stdout);
}

#[test]
fn lint_changed_catches_anchors_orphaned_by_a_manual_close() {
    let repo = repo();
    repo.git(&["checkout", "-q", "-b", "auth-7f3k-passkeys"]);
    repo.remove_item("auth-7f3k");
    repo.commit("drop item by hand");
    let run = repo.tonka(&["lint", "--changed"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stdout
            .contains("anchor auth-7f3k points to no open item"),
        "{}",
        run.stdout
    );
    assert_eq!(run.stderr, "tonka: 2 problems\n");
}

#[cfg(unix)]
#[test]
fn done_refuses_when_the_scan_has_warnings() {
    use std::os::unix::fs::PermissionsExt;

    let repo = repo();
    let dir = repo.path().join("locked");
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("secret.ts");
    std::fs::write(&file, "// TODO(auth-zzzz)\n").unwrap();
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_mode(0o000);
    std::fs::set_permissions(&file, permissions).unwrap();

    let run = repo.tonka(&["done", "auth-zzzz"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains("could not read every file"),
        "{}",
        run.stderr
    );
    assert!(repo.has_item("auth-zzzz"));

    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_mode(0o644);
    std::fs::set_permissions(&file, permissions).unwrap();
}

#[test]
fn lint_changed_on_a_clean_branch() {
    let repo = repo();
    repo.git(&["checkout", "-q", "-b", "auth-7f3k-passkeys"]);
    repo.write(
        "src/auth/routes.ts",
        "// TODO(auth-7f3k): register endpoint\n",
    );
    repo.commit("routes\n\nWork: auth-7f3k");
    let run = repo.tonka(&["lint", "--changed"]);
    assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{}", run.stderr);
}

#[test]
fn lint_changed_errors() {
    let repo = repo();
    let run = repo.tonka(&["lint", "--changed", "--base", "nope"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stderr, "tonka: unknown base \"nope\"\n");

    repo.git(&["branch", "-m", "main", "trunk"]);
    let run = repo.tonka(&["lint", "--changed"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        "tonka: cannot find the default branch, pass --base <ref>\n"
    );

    let plain = Repo::plain();
    let run = plain.tonka(&["lint", "--changed"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        "tonka: comparing with a base needs a git repository\n"
    );

    let run = repo.tonka(&["lint", "--base", "main"]);
    assert_eq!(run.code, 2, "--base requires --changed");
}

#[test]
fn lint_format_github() {
    let repo = changed_repo();
    let run = repo.tonka(&["lint", "--changed", "--format", "github"]);
    assert_eq!(run.code, 1);
    assert_snapshot!(run.stdout);

    let run = repo.tonka(&["lint", "--changed", "--json"]);
    assert_snapshot!("lint_format_github_json", run.stdout);
}

#[test]
fn help_agents() {
    let repo = Repo::plain();
    let run = repo.tonka(&["help", "agents"]);
    assert_eq!(run.code, 0);
    assert_snapshot!(run.stdout);
}

#[test]
fn help_for_commands() {
    let repo = Repo::plain();
    let run = repo.tonka(&["help", "ls"]);
    assert_eq!(run.code, 0);
    assert!(run.stdout.contains("--done"), "{}", run.stdout);

    let run = repo.tonka(&["help"]);
    assert_eq!(run.code, 0);
    assert!(run.stdout.contains("help agents"), "{}", run.stdout);

    let run = repo.tonka(&["help", "bogus"]);
    assert_eq!(run.code, 2);
}

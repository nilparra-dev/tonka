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

/// The example feature from docs/design.md, with two commits that carry trailers.
fn passkey_repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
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
    repo.remove_item("bill-2m9q");
    repo.commit("pdf invoices\n\nWork: bill-2m9q");
    let run = repo.tonka(&["show", "bill-2m9q"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_snapshot!(run.stdout);
}

#[test]
fn show_without_git() {
    let repo = Repo::plain();
    repo.write_items_text(ITEMS);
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
fn new_creates_the_items_directory() {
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
        repo.read_item(id),
        format!("{id}  Passkey login  @nil  | Store credentials.\n")
    );
    assert_eq!(repo.read("TONKA/README"), tonka_core::items::README_CONTENT);
}

#[test]
fn new_writes_one_file_per_item() {
    let repo = Repo::git_init();
    repo.write_items_text("# tonka 1\nmmm-0000  Middle\n");
    let first = repo
        .tonka(&["new", "Later", "--area", "zzz"])
        .stdout
        .trim_end()
        .to_owned();
    let second = repo
        .tonka(&["new", "Earlier", "--area", "aaa", "--json"])
        .stdout;
    let second: serde_json::Value = serde_json::from_str(&second).unwrap();
    assert_eq!(second["schema"], 1);
    let second = second["id"].as_str().unwrap();

    let mut expected = vec![first.clone(), second.to_owned(), "mmm-0000".to_owned()];
    expected.sort();
    assert_eq!(repo.item_ids(), expected);
    assert_eq!(repo.read_item(second), format!("{second}  Earlier\n"));
    assert_eq!(repo.read_item(&first), format!("{first}  Later\n"));
    assert_eq!(repo.read_item("mmm-0000"), "mmm-0000  Middle\n");
}

#[test]
fn new_takes_the_area_from_the_folder() {
    let repo = Repo::git_init();
    let run = repo.tonka_in("packages/billing/src", &["new", "PDF invoices"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(is_id_in("billing", run.stdout.trim_end()), "{}", run.stdout);
}

#[test]
fn new_at_the_root_uses_the_repo_name() {
    let repo = Repo::git_init();
    let run = repo.tonka(&["new", "From the root"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(is_id_in("repo", run.stdout.trim_end()), "{}", run.stdout);
}

#[test]
fn stdout_failure_exits_with_an_environment_error() {
    let repo = Repo::plain();
    // Rust treats EBADF on Unix stdout as a missing descriptor and ignores
    // the write. An unconnected datagram socket gives a real write error.
    #[cfg(unix)]
    let sink = std::os::fd::OwnedFd::from(std::os::unix::net::UnixDatagram::unbound().unwrap());
    #[cfg(not(unix))]
    let sink = {
        repo.write("output", "");
        std::fs::File::open(repo.path().join("output")).unwrap()
    };
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_tonka"))
        .current_dir(repo.path())
        .args(["help", "agents"])
        .stdout(sink)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot write output"));
}

#[test]
fn new_errors() {
    let repo = Repo::git_init();

    let run = repo.tonka(&["new", "Title", "--area", "Bad-Area"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("invalid area"), "{}", run.stderr);

    let run = repo.tonka(&["new", "a | b", "--area", "auth"]);
    assert_eq!(run.code, 2);
    assert!(!repo.path().join("TONKA").exists());

    repo.write("TONKA/README", "# tonka 3\n");
    let run = repo.tonka(&["new", "Title", "--area", "auth"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("version 3"), "{}", run.stderr);
    assert_eq!(repo.read("TONKA/README"), "# tonka 3\n");
}

#[test]
fn new_rejects_a_leading_separator_before_writing() {
    let repo = Repo::git_init();
    let run = repo.tonka(&["new", "| test"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("title"), "{}", run.stderr);
    assert!(!repo.path().join("TONKA").exists());
}

#[test]
fn new_rejects_a_trailing_separator_before_an_owner() {
    let repo = Repo::git_init();
    let run = repo.tonka(&["new", "Fix |", "--owner", "nil"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("title"), "{}", run.stderr);
    assert!(!repo.path().join("TONKA").exists());
}

#[test]
fn writes_refuse_an_existing_readme_without_a_version() {
    let repo = Repo::git_init();
    repo.write("TONKA/README", "Keep this note.\n");
    repo.write("AGENTS.md", "Project rules\n");
    repo.write("lib.rs", "// TODO: check input\n");
    for args in [&["init"][..], &["new", "First"], &["adopt", "--write"]] {
        let run = repo.tonka(args);
        assert_eq!(run.code, 2, "{args:?}: {}", run.stdout);
        assert!(run.stderr.contains("TONKA/README"), "{}", run.stderr);
        assert!(run.stderr.contains("# tonka 2"), "{}", run.stderr);
        assert!(repo.item_ids().is_empty());
        assert_eq!(repo.read("TONKA/README"), "Keep this note.\n");
        assert_eq!(repo.read("AGENTS.md"), "Project rules\n");
        assert_eq!(repo.read("lib.rs"), "// TODO: check input\n");
    }
}

#[test]
fn new_initializes_an_empty_directory_without_a_readme() {
    let repo = Repo::git_init();
    std::fs::create_dir(repo.path().join("TONKA")).unwrap();
    assert_eq!(repo.tonka(&["new", "| test"]).code, 2);
    assert!(!repo.path().join("TONKA/README").exists());
    let run = repo.tonka(&["new", "First"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(repo.read("TONKA/README"), tonka_core::items::README_CONTENT);
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

#[test]
fn init_creates_items_and_agents() {
    let repo = Repo::git_init();
    let run = repo.tonka(&["init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "ready TONKA/\nupdated AGENTS.md\nnext: tonka new \"First task\"\n      tonka hook install\n"
    );
    assert_eq!(repo.read("TONKA/README"), tonka_core::items::README_CONTENT);
    let agents = repo.read("AGENTS.md");
    assert!(agents.starts_with("# Agent instructions\n\n## Work tracking\n"));
    assert!(agents.contains("This repository uses tonka."));
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

#[test]
fn init_keeps_existing_agents_and_is_idempotent() {
    let repo = Repo::git_init();
    repo.write("AGENTS.md", "# Existing\n\nKeep this.\n");
    let first = repo.tonka(&["init"]);
    assert_eq!(first.code, 0, "{}", first.stderr);
    let agents = repo.read("AGENTS.md");
    assert!(agents.starts_with("# Existing\n\nKeep this.\n"));
    assert_eq!(agents.matches("This repository uses tonka.").count(), 1);

    let second = repo.tonka(&["init"]);
    assert_eq!(second.code, 0, "{}", second.stderr);
    assert_eq!(
        second.stdout,
        "ready TONKA/\nkept AGENTS.md\nnext: tonka new \"First task\"\n      tonka hook install\n"
    );
    assert_eq!(repo.read("AGENTS.md"), agents);
}

#[test]
fn init_works_without_git_and_has_json() {
    let repo = Repo::plain();
    let run = repo.tonka(&["init", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "{\"schema\":1,\"items\":\"TONKA\",\"agents\":\"AGENTS.md\",\"agents_changed\":true}\n"
    );
    assert!(repo.path().join("TONKA/README").is_file());
    assert!(repo.path().join("AGENTS.md").is_file());
}

#[test]
fn init_refuses_a_legacy_items_file() {
    let repo = Repo::git_init();
    repo.write("TONKA", "# tonka 1\nauth-7f3k  Old format\n");
    let run = repo.tonka(&["init"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("one file per item"), "{}", run.stderr);
    assert!(!repo.path().join("AGENTS.md").exists());
}

#[test]
fn new_refuses_a_legacy_items_file() {
    let repo = Repo::git_init();
    repo.write("TONKA", "# tonka 1\nauth-7f3k  Old format\n");
    let run = repo.tonka(&["new", "Title", "--area", "auth"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("one file per item"), "{}", run.stderr);
    assert_eq!(repo.read("TONKA"), "# tonka 1\nauth-7f3k  Old format\n");
}

#[test]
fn new_ids_avoid_anchors() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    for _ in 0..20 {
        let run = repo.tonka(&["new", "Item", "--area", "a"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
    }
    let mut ids: Vec<_> = repo
        .item_ids()
        .into_iter()
        .map(|id| tonka_core::id::Id::parse(&id).unwrap())
        .collect();
    assert_eq!(ids.len(), 20);
    let sorted = ids.clone();
    ids.sort();
    ids.dedup();
    assert_eq!(ids, sorted, "ids must be unique and sorted");
}

#[cfg(unix)]
#[test]
fn new_item_files_are_readable() {
    use std::os::unix::fs::PermissionsExt;

    let repo = Repo::git_init();
    let run = repo.tonka(&["new", "A", "--area", "a"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let id = run.stdout.trim_end();
    let mode = std::fs::metadata(repo.path().join("TONKA").join(id))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o644);
    let mode = std::fs::metadata(repo.path().join("TONKA/README"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o644);
}

#[test]
fn concurrent_new_creates_two_items() {
    let repo = Repo::git_init();
    let mut first = repo.spawn_tonka(&["new", "One", "--area", "c"]);
    let mut second = repo.spawn_tonka(&["new", "Two", "--area", "c"]);
    assert!(first.wait().unwrap().success());
    assert!(second.wait().unwrap().success());
    assert_eq!(repo.item_ids().len(), 2);
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

#[test]
fn hidden_files_in_tonka_are_ignored() {
    let repo = Repo::git_init();
    repo.write_items(&["auth-7f3k  A"]);
    repo.write("TONKA/.tmp123", "garbage\n");
    let run = repo.tonka(&["lint"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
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
    repo.write_items(&["bill-2m9q  PDF invoices", "auth-7f3k  Passkey login"]);
    repo.write("TONKA/other", "auth-7f3k  Again\n");
    repo.write("TONKA/broken", "not an item\n");
    repo.write(
        "src/a.ts",
        "// TODO(gone-1234): closed long ago\n// FIXME(bill-2m9q): fine\n",
    );
    let run = repo.tonka(&["lint"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stderr, "tonka: 4 problems\n");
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
fn discovery_does_not_leave_the_repository() {
    let repo = Repo::git_init();
    let parent = repo.path().parent().unwrap().to_path_buf();
    std::fs::create_dir_all(parent.join("TONKA")).unwrap();
    std::fs::write(
        parent.join("TONKA/README"),
        tonka_core::items::README_CONTENT,
    )
    .unwrap();
    std::fs::write(
        parent.join("TONKA/parent-0000"),
        "parent-0000  From the parent\n",
    )
    .unwrap();

    let run = repo.tonka(&["ls"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "");

    let run = repo.tonka(&["new", "Inside", "--area", "repo"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let id = run.stdout.trim_end();
    assert!(repo.has_item(id), "{id}");
    assert!(!parent.join("TONKA").join(id).exists());
}

#[test]
fn usage_errors_exit_with_2() {
    let repo = Repo::plain();
    assert_eq!(repo.tonka(&[]).code, 2);
    assert_eq!(repo.tonka(&["frobnicate"]).code, 2);
    assert_eq!(repo.tonka(&["--help"]).code, 0);
}

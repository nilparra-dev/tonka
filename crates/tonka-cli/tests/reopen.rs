mod common;

use common::Repo;
use serde_json::{Value, json};

const ID: &str = "auth-7f3k";
const PATH: &str = "TONKA/auth-7f3k";

fn closed() -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&["auth-7f3k  Login"]);
    repo.commit("open");
    repo.remove_item(ID);
    repo.commit("close");
    repo
}

#[test]
fn reopen_restores_the_same_id_and_the_latest_committed_text() {
    let repo = closed();
    let run = repo.tonka(&["reopen", ID]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "auth-7f3k reopened\n");
    assert_eq!(repo.read_item(ID), "auth-7f3k  Login\n");

    let updated = "auth-7f3k  Passkeys  @nil @ana  | Store credentials";
    repo.write_item(updated);
    assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
    assert_eq!(repo.read_item(ID), format!("{updated}\n"));
    repo.commit("reopen and edit");
    repo.remove_item(ID);
    assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
    assert!(!repo.has_item(ID));
    repo.git(&["add", "-u"]);
    assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
    assert!(!repo.has_item(ID));
    repo.commit("close again");
    assert_eq!(repo.tonka(&["reopen", ID]).code, 0);
    assert_eq!(repo.read_item(ID), format!("{updated}\n"));
}

#[test]
fn json_uses_only_paired_squash_trailers() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.commit("squash\n\nWork: api-1234\nWork-Closed: auth-7f3k  Wrong");
    assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
    assert!(!repo.has_item(ID));
    repo.write("app", "login");
    repo.commit("squash\n\nWork: auth-7f3k\nWork-Closed: auth-7f3k  Login");
    let run = repo.tonka(&["reopen", ID, "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        serde_json::from_str::<Value>(&run.stdout).unwrap(),
        json!({"schema":1,"id":ID,"status":"open","title":"Login","owners":[],"description":null})
    );
    assert_eq!(repo.read_item(ID), "auth-7f3k  Login\n");
}

#[test]
fn missing_history_does_not_initialize_tonka() {
    for repo in [Repo::plain(), Repo::git_init()] {
        assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
        assert!(!repo.path().join("TONKA").exists());
    }
}

#[test]
fn refuses_invalid_files_and_unknown_formats() {
    let repo = closed();
    repo.write(PATH, "invalid");
    assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
    assert_eq!(repo.read_item(ID), "invalid");
    repo.remove_item(ID);
    repo.write("TONKA/README", "# tonka 99\n");
    assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
    assert!(!repo.has_item(ID));
}

#[cfg(unix)]
#[test]
fn preserves_a_dangling_symlink() {
    let repo = closed();
    let path = repo.path().join(PATH);
    std::os::unix::fs::symlink("missing", &path).unwrap();
    assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
    assert!(path.is_symlink());
    assert!(!path.exists());
}

#[test]
fn restores_the_last_valid_version_before_a_broken_edit() {
    let repo = Repo::git_init();
    repo.write_items(&["auth-7f3k  Login"]);
    repo.commit("open");
    repo.write_item("auth-7f3k  New title  @ana");
    repo.commit("edit");
    repo.write(PATH, "auth-7f3k  New title  @ana\nextra\n");
    repo.commit("broken edit");
    repo.remove_item(ID);
    repo.commit("close");
    let run = repo.tonka(&["reopen", ID]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(repo.read_item(ID), "auth-7f3k  New title  @ana\n");
}

#[test]
fn rejects_malformed_deletions_and_mismatched_ids() {
    for text in ["auth-7f3k  Login\nextra\n", "api-1234  Login\n"] {
        let repo = Repo::git_init();
        repo.write_items(&[]);
        repo.write(PATH, text);
        repo.commit("bad file");
        repo.remove_item(ID);
        repo.commit("remove");
        assert_eq!(repo.tonka(&["reopen", ID]).code, 2);
        assert!(!repo.has_item(ID));
    }
}

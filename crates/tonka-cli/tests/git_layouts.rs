mod common;

use common::Repo;
use serde_json::Value;

const CHILD: &str = "lib [東京]";
const ID: &str = "api-1234";

fn parent() -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.commit("base");
    repo.write_item("api-1234  Parent task");
    repo.commit("parent change\n\nWork: api-1234");
    repo
}

fn assert_isolated(repo: &Repo) {
    // Both roots have the same ID, so falling back to the parent would also succeed.
    let cwd = format!("{CHILD}/src [日本]");
    repo.git(&["-C", CHILD, "config", "core.quotePath", "false"]);
    repo.git(&["-C", CHILD, "config", "format.pretty", "oneline"]);
    let show = repo.tonka_in(&cwd, &["show", ID, "--json"]);
    assert_eq!(show.code, 0, "{}", show.stderr);
    let data: Value = serde_json::from_str(&show.stdout).unwrap();
    assert_eq!(data["title"], "Child task", "{data}");
    assert_eq!(data["commits"].as_array().unwrap().len(), 1);
    assert_eq!(data["commits"][0]["subject"], "child change");

    let done = repo.tonka_in(&cwd, &["done", ID]);
    assert_eq!(done.code, 0, "{}", done.stderr);
    assert!(!repo.path().join(CHILD).join("TONKA").join(ID).exists());
    assert_eq!(repo.read_item(ID), "api-1234  Parent task\n");
    assert!(
        repo.git(&["status", "--porcelain", "--", "TONKA"])
            .is_empty()
    );
}

#[test]
fn linked_worktree_uses_its_own_head_and_items() {
    let repo = parent();
    repo.git(&["worktree", "add", "--detach", CHILD, "HEAD^"]);
    repo.write(&format!("{CHILD}/TONKA/{ID}"), "api-1234  Child task\n");
    repo.git(&["-C", CHILD, "add", "TONKA"]);
    repo.git(&[
        "-C",
        CHILD,
        "commit",
        "-m",
        "child change\n\nWork: api-1234",
    ]);
    assert_isolated(&repo);
}

#[test]
fn submodule_uses_its_own_history_and_items() {
    let source = Repo::git_init();
    source.write_items(&["api-1234  Child task"]);
    source.commit("child change\n\nWork: api-1234");
    let repo = parent();
    repo.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--name",
        "child",
        &source.path().to_str().unwrap().replace('\\', "/"),
        CHILD,
    ]);
    assert_isolated(&repo);
}

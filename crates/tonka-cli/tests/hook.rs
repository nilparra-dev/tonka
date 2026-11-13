//! End-to-end tests of `tonka hook install` and the hook itself, with real
//! `git commit` runs.

mod common;

use common::Repo;

fn repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text("# tonka 1\nauth-7f3k  Passkey login");
    repo.commit("start");
    repo
}

fn last_message(repo: &Repo) -> String {
    repo.git(&["log", "-1", "--format=%B"])
        .trim_end()
        .to_owned()
}

#[test]
fn install_creates_then_updates() {
    let repo = repo();
    let run = repo.tonka(&["hook", "install"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "created .git/hooks/commit-msg\n");
    assert_eq!(repo.read(".git/hooks/commit-msg"), tonka_core::hook::SCRIPT);

    let run = repo.tonka(&["hook", "install", "--json"]);
    assert_eq!(
        run.stdout,
        "{\"schema\":1,\"action\":\"updated\",\"path\":\".git/hooks/commit-msg\"}\n"
    );
}

#[test]
fn install_keeps_foreign_hooks() {
    let repo = repo();
    repo.write(".git/hooks/commit-msg", "#!/bin/sh\nexit 0\n");
    let run = repo.tonka(&["hook", "install"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("--force"), "{}", run.stderr);
    assert_eq!(repo.read(".git/hooks/commit-msg"), "#!/bin/sh\nexit 0\n");

    let run = repo.tonka(&["hook", "install", "--force"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(repo.read(".git/hooks/commit-msg"), tonka_core::hook::SCRIPT);
}

#[test]
fn install_honours_hooks_path() {
    let repo = repo();
    repo.git(&["config", "core.hooksPath", "githooks"]);
    let run = repo.tonka(&["hook", "install"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "created githooks/commit-msg\n");
}

#[test]
fn install_needs_git() {
    let repo = Repo::plain();
    let run = repo.tonka(&["hook", "install"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stderr, "tonka: not a git repository\n");
}

#[test]
fn hook_adds_the_trailer_from_the_branch() {
    let repo = repo();
    repo.tonka(&["hook", "install"]);

    repo.git(&["checkout", "-q", "-b", "auth-7f3k-passkeys"]);
    repo.write("a.ts", "x\n");
    repo.commit("add model");
    assert_eq!(last_message(&repo), "add model\n\nWork: auth-7f3k");

    // A trailer that is already there is not added twice.
    repo.write("a.ts", "y\n");
    repo.commit("tweak\n\nWork: auth-7f3k");
    assert_eq!(last_message(&repo), "tweak\n\nWork: auth-7f3k");

    // Other trailers stay, in one block.
    repo.write("a.ts", "z\n");
    repo.commit("pair\n\nCo-authored-by: Ana <ana@example.com>");
    assert_eq!(
        last_message(&repo),
        "pair\n\nCo-authored-by: Ana <ana@example.com>\nWork: auth-7f3k"
    );
}

#[test]
fn hook_tags_the_commit_that_closes_the_item() {
    let repo = repo();
    repo.tonka(&["hook", "install"]);
    repo.git(&["checkout", "-q", "-b", "auth-7f3k"]);
    let run = repo.tonka(&["done", "auth-7f3k"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    repo.commit("passkeys done");
    assert_eq!(last_message(&repo), "passkeys done\n\nWork: auth-7f3k");
}

#[test]
fn hook_leaves_other_branches_alone() {
    let repo = repo();
    repo.tonka(&["hook", "install"]);

    repo.write("a.ts", "x\n");
    repo.commit("on main");
    assert_eq!(last_message(&repo), "on main");

    repo.git(&["checkout", "-q", "-b", "bill-2m9q-pdf"]);
    repo.write("a.ts", "y\n");
    repo.commit("unknown item");
    assert_eq!(last_message(&repo), "unknown item");
}

#[test]
fn hook_keeps_empty_messages_empty() {
    let repo = repo();
    repo.tonka(&["hook", "install"]);
    repo.git(&["checkout", "-q", "-b", "auth-7f3k"]);
    repo.write("a.ts", "x\n");
    repo.write("msg.txt", "# just a comment\n");
    repo.git(&["add", "a.ts"]);
    let output = repo.git_output(&["commit", "-q", "--cleanup=strip", "-F", "msg.txt"]);
    assert!(
        !output.status.success(),
        "an empty message must abort the commit"
    );
}

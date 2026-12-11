//! `lint --changed` must agree with a full scan: same ignores for explicit
//! paths, whole item files when they are touched, and no old problems.

mod common;

use common::Repo;

const ITEMS: &str = "auth-7f3k  Passkey login
bill-2m9q  PDF invoices
";

fn repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write("src/auth.ts", "// TODO(auth-7f3k): validate challenge\n");
    repo.commit("start\n\nWork: auth-7f3k");
    repo
}

fn branch(repo: &Repo, name: &str) {
    repo.git(&["checkout", "-q", "-b", name]);
}

#[test]
fn changed_files_use_the_same_ignores_as_a_full_scan() {
    let repo = repo();
    repo.write(".ignore", "/skills/\n");
    repo.write("skills/tonka/SKILL.md", "# Tonka\n");
    repo.write("generated/.ignore", "*.ts\n");
    repo.write("generated/old.ts", "// old code\n");
    repo.write("vendor/.gitignore", "*.md\n");
    repo.write("vendor/notes.md", "# notes\n");
    repo.write("sub/TONKA/notes.md", "# item directory\n");
    repo.commit("ignored examples");

    branch(&repo, "docs");
    repo.write(
        "skills/tonka/SKILL.md",
        "# Tonka\n// TODO(gone-1111): example only\n",
    );
    repo.write(
        "generated/old.ts",
        "// TODO(gone-2222): generated example\n",
    );
    repo.write("vendor/notes.md", "# TODO(gone-3333): vendored example\n");
    repo.write("sub/TONKA/notes.md", "# TODO(gone-4444): item directory\n");
    repo.commit("update ignored examples");

    let full = repo.tonka(&["lint"]);
    assert_eq!(
        (full.code, full.stdout.as_str()),
        (0, ""),
        "full lint: {}",
        full.stderr
    );
    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(
        (changed.code, changed.stdout.as_str()),
        (0, ""),
        "changed lint: {}",
        changed.stderr
    );
}

#[test]
fn nested_item_files_report_the_directory_that_is_not_an_item() {
    let repo = repo();
    repo.write("TONKA/archive/readme.txt", "misplaced file\n");
    let full = repo.tonka(&["lint"]);
    assert_eq!(full.code, 1);
    assert!(full.stdout.contains("TONKA/archive:1:1: cannot parse item"));
    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(changed.code, 1);
    assert_eq!(changed.stdout, full.stdout);
}

#[test]
fn a_broken_file_name_alone_does_not_validate_a_work_trailer() {
    let repo = repo();
    repo.write("TONKA/web-2345", "broken\n");
    repo.commit("broken item");
    repo.remove_item("web-2345");
    repo.commit("delete broken file\n\nWork: web-2345");
    let full = repo.tonka(&["lint"]);
    assert_eq!(full.code, 1);
    assert!(full.stdout.contains("web-2345, which was never an item"));
    let changed = repo.tonka(&["lint", "--changed", "--base", "HEAD^"]);
    assert_eq!(changed.code, 1);
    assert_eq!(changed.stdout, full.stdout);
}

#[test]
fn deleting_a_misnamed_item_orphans_its_actual_id() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("TONKA/wrong name", "auth-7f3k  Login\n");
    repo.write("login.ts", "// TODO(auth-7f3k): validate\n");
    repo.commit("misnamed task");
    repo.remove_item("wrong name");
    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(changed.code, 1, "{}", changed.stderr);
    assert!(changed.stdout.contains("login.ts:1:4: anchor auth-7f3k"));
}

#[test]
fn added_source_that_looks_like_a_diff_header_keeps_the_next_hunk() {
    let repo = repo();
    repo.write("notes.md", "old\nunchanged\nbefore\n");
    repo.commit("notes");
    repo.write("notes.md", "++ b/example\nunchanged\nTODO(gone-1111)\n");
    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(changed.code, 1, "{}", changed.stderr);
    assert!(changed.stdout.contains("notes.md:3:1: anchor gone-1111"));
}

#[test]
fn emptied_item_file_is_reported() {
    let repo = repo();
    branch(&repo, "empty-item");
    repo.write("TONKA/auth-7f3k", "");
    repo.commit("empty the item file");

    let full = repo.tonka(&["lint"]);
    assert_eq!(full.code, 1, "{}", full.stderr);
    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(changed.code, 1, "{}", changed.stderr);
    assert_eq!(changed.stdout, full.stdout);
    assert!(
        changed
            .stdout
            .contains("TONKA/auth-7f3k:1:1: cannot parse item: the item file is empty"),
        "{}",
        changed.stdout
    );
}

#[test]
fn extra_item_line_is_reported() {
    let repo = repo();
    branch(&repo, "extra-item-line");
    repo.write("TONKA/auth-7f3k", "auth-7f3k  Passkey login\nsecond line\n");
    repo.commit("add a second line to the item file");

    let full = repo.tonka(&["lint"]);
    assert_eq!(full.code, 1, "{}", full.stderr);
    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(changed.code, 1, "{}", changed.stderr);
    assert_eq!(changed.stdout, full.stdout);
    assert!(
        changed
            .stdout
            .contains("TONKA/auth-7f3k:1:1: cannot parse item: an item file must contain one line"),
        "{}",
        changed.stdout
    );
}

#[test]
fn an_item_invalidated_by_the_change_rechecks_its_anchors() {
    let repo = repo();
    branch(&repo, "break-item");
    repo.write("TONKA/auth-7f3k", "");
    repo.commit("break the open item");

    let full = repo.tonka(&["lint"]);
    assert_eq!(full.code, 1, "{}", full.stderr);
    assert!(
        full.stdout
            .contains("src/auth.ts:1:4: anchor auth-7f3k points to no open item"),
        "full lint: {}",
        full.stdout
    );

    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(changed.code, 1, "{}", changed.stderr);
    assert_eq!(changed.stdout, full.stdout);
}

#[test]
fn an_old_duplicate_in_a_touched_item_stays_hidden() {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write("TONKA/bill-2m9q", "auth-7f3k  Duplicate login\n");
    repo.commit("start with an old duplicate");

    branch(&repo, "edit-duplicate");
    repo.write("TONKA/auth-7f3k", "auth-7f3k  Passkey login, edited\n");
    repo.commit("edit the title");

    let full = repo.tonka(&["lint"]);
    assert_eq!(full.code, 1, "{}", full.stderr);
    assert!(
        full.stdout.contains("duplicate id auth-7f3k"),
        "full lint: {}",
        full.stdout
    );

    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(
        (changed.code, changed.stdout.as_str()),
        (0, ""),
        "changed lint: {}",
        changed.stderr
    );
}

#[test]
fn a_duplicate_on_the_unchanged_counterpart_is_reported() {
    let repo = repo();
    branch(&repo, "duplicate-id");
    repo.write("TONKA/auth-7f3k", "bill-2m9q  Duplicate PDF invoices\n");
    repo.commit("reuse an id");

    let full = repo.tonka(&["lint"]);
    assert_eq!(full.code, 1, "{}", full.stderr);
    assert!(
        full.stdout
            .contains("duplicate id bill-2m9q (also in TONKA/auth-7f3k)"),
        "full lint: {}",
        full.stdout
    );

    let changed = repo.tonka(&["lint", "--changed"]);
    assert_eq!(changed.code, 1, "{}", changed.stderr);
    assert_eq!(changed.stdout, full.stdout);
}

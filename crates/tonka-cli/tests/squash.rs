//! An item created and closed on a branch that is then squashed into one
//! commit leaves no item file in the tree and no path in the history. The
//! squashed commit can still record the closure in a `Work-Closed:` trailer
//! next to the `Work:` trailer that names the same item. These tests author
//! those messages by hand and check every read path.

mod common;

use common::Repo;
use tonka_core::git::{Git, ShellGit};

const ITEM: &str = "auth-7f3k  Passkey login  @nil  | Store credentials";

fn repo() -> (Repo, String) {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("src/app.ts", "export const version = 1;\n");
    repo.commit("base");
    let base = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
    (repo, base)
}

fn head(repo: &Repo) -> String {
    repo.git(&["rev-parse", "--short", "HEAD"])
        .trim()
        .to_owned()
}

fn squash_message(closed: &str) -> String {
    format!("squash passkey\n\nWork: auth-7f3k\nWork-Closed: {closed}")
}

#[test]
fn a_squashed_lifetime_reaches_ls_show_why_and_lint() {
    let (repo, base) = repo();
    repo.write("src/passkey.ts", "export const auth = true;\n");
    repo.commit(&squash_message(ITEM));
    let squash = head(&repo);
    assert!(!repo.has_item("auth-7f3k"));
    // The whole lifetime was squashed away: git has no path history for it.
    assert!(
        repo.git(&["log", "--format=%h", "HEAD", "--", "TONKA/auth-7f3k"])
            .trim()
            .is_empty()
    );

    let done = repo.tonka(&["ls", "--done"]);
    assert_eq!(done.code, 0, "{}", done.stderr);
    assert_eq!(
        done.stdout.trim_end(),
        format!("auth-7f3k  {squash}  Passkey login  @nil"),
        "{}",
        done.stdout
    );

    let show = repo.tonka(&["show", "auth-7f3k"]);
    assert_eq!(show.code, 0, "{}", show.stderr);
    let mut lines = show.stdout.lines();
    assert_eq!(lines.next(), Some("auth-7f3k done  Passkey login  @nil"));
    assert_eq!(lines.next(), Some("  Store credentials"));
    assert_eq!(lines.next(), Some("anchors 0"));
    assert_eq!(lines.next(), Some("commits 1"));
    assert!(lines.next().unwrap().contains("squash passkey"));

    let why = repo.tonka(&["why", "src/passkey.ts:1"]);
    assert_eq!(why.code, 0, "{}", why.stderr);
    assert_eq!(
        why.stdout.trim_end(),
        format!("auth-7f3k  Passkey login  (done)  {squash} squash passkey"),
        "{}",
        why.stdout
    );

    let full = repo.tonka(&["lint"]);
    assert_eq!(
        (full.code, full.stdout.as_str()),
        (0, ""),
        "{}",
        full.stderr
    );
    // The squash commit only has the trailer, so the Work: id is known only
    // if path_has_history consults the fallback.
    let changed = repo.tonka(&["lint", "--changed", "--base", &base]);
    assert_eq!(
        (changed.code, changed.stdout.as_str()),
        (0, ""),
        "{}",
        changed.stderr
    );
}

#[test]
fn trailer_spacing_does_not_change_single_item_lookup() {
    let (repo, base) = repo();
    repo.commit("squash\n\nWork: auth-7f3k\nwork-closed:   auth-7f3k  Login");
    assert!(repo.tonka(&["ls", "--done"]).stdout.contains("Login"));
    let run = repo.tonka(&["show", "auth-7f3k"]);
    assert!(
        run.stdout.starts_with("auth-7f3k done  Login"),
        "{}",
        run.stdout
    );
    assert_eq!(repo.tonka(&["lint", "--changed", "--base", &base]).code, 0);
}

#[test]
fn a_real_file_closure_beats_a_trailer_and_is_not_duplicated() {
    let (repo, _) = repo();
    repo.write_item(ITEM);
    repo.write("src/passkey.ts", "export const auth = true;\n");
    repo.commit("add passkey\n\nWork: auth-7f3k");
    repo.remove_item("auth-7f3k");
    repo.commit("close passkey\n\nWork: auth-7f3k\nWork-Closed: auth-7f3k  Trailer title");
    let close = head(&repo);
    repo.write("src/note.ts", "export const note = true;\n");
    repo.commit(
        "repeat the closure later\n\nWork: auth-7f3k\nWork-Closed: auth-7f3k  Newer trailer title",
    );
    let later = head(&repo);

    let done = repo.tonka(&["ls", "--done"]);
    assert_eq!(done.code, 0, "{}", done.stderr);
    let lines: Vec<&str> = done
        .stdout
        .lines()
        .filter(|line| line.contains("auth-7f3k"))
        .collect();
    assert_eq!(lines.len(), 1, "{}", done.stdout);
    assert_eq!(lines[0], format!("auth-7f3k  {close}  Passkey login  @nil"));
    assert!(!done.stdout.contains(&later), "{}", done.stdout);

    let show = repo.tonka(&["show", "auth-7f3k"]);
    assert_eq!(show.code, 0, "{}", show.stderr);
    assert!(show.stdout.contains("Passkey login"), "{}", show.stdout);
    assert!(!show.stdout.contains("Trailer title"), "{}", show.stdout);
}

#[test]
fn only_paired_valid_final_trailers_close_an_item() {
    let (repo, _) = repo();
    repo.write_item("auth-7f3k  Passkey login");
    repo.commit("add open item\n\nWork: auth-7f3k");

    // The closure names an item that no Work: trailer in the commit names.
    repo.write("src/unpaired.ts", "export const unpaired = true;\n");
    repo.commit("unpaired closure\n\nWork: auth-7f3k\nWork-Closed: bill-2m9q  PDF invoices");
    // A closure without a title is not a valid item line.
    repo.write("src/malformed.ts", "export const malformed = true;\n");
    repo.commit("malformed closure\n\nWork: auth-7f3k\nWork-Closed: bill-2m9q");
    // A mention in the body is not a final trailer.
    repo.write("src/prose.ts", "export const prose = true;\n");
    repo.commit(
        "prose mention\n\nWork-Closed: bill-2m9q  PDF invoices\n\nProse after the trailer.\n\nWork: auth-7f3k",
    );

    let done = repo.tonka(&["ls", "--done"]);
    assert_eq!(done.code, 0, "{}", done.stderr);
    assert!(!done.stdout.contains("bill-2m9q"), "{}", done.stdout);

    let show = repo.tonka(&["show", "bill-2m9q"]);
    assert_eq!(show.code, 2, "{}", show.stderr);
    assert!(show.stderr.contains("no item bill-2m9q"), "{}", show.stderr);

    let full = repo.tonka(&["lint"]);
    assert_eq!(
        (full.code, full.stdout.as_str()),
        (0, ""),
        "{}",
        full.stderr
    );
}

#[test]
fn an_open_item_beats_a_squash_closure() {
    let (repo, _) = repo();
    repo.write_item("auth-7f3k  Open title");
    repo.commit("open item\n\nWork: auth-7f3k");
    repo.write("src/old.ts", "export const old = true;\n");
    repo.commit("squash an older lifetime\n\nWork: auth-7f3k\nWork-Closed: auth-7f3k  Old title");

    let done = repo.tonka(&["ls", "--done"]);
    assert_eq!(done.code, 0, "{}", done.stderr);
    assert!(done.stdout.is_empty(), "{}", done.stdout);

    let open = repo.tonka(&["ls"]);
    assert_eq!(open.code, 0, "{}", open.stderr);
    assert!(open.stdout.contains("Open title"), "{}", open.stdout);

    let show = repo.tonka(&["show", "auth-7f3k"]);
    assert_eq!(show.code, 0, "{}", show.stderr);
    assert!(
        show.stdout.starts_with("auth-7f3k open  Open title\n"),
        "{}",
        show.stdout
    );
    assert!(!show.stdout.contains("Old title"), "{}", show.stdout);

    let full = repo.tonka(&["lint"]);
    assert_eq!(
        (full.code, full.stdout.as_str()),
        (0, ""),
        "{}",
        full.stderr
    );
}

#[test]
fn is_shallow_reports_a_shallow_clone() {
    let (repo, _) = repo();
    repo.write("src/second.ts", "export const second = true;\n");
    repo.commit("second");

    assert!(!ShellGit::new(repo.path()).is_shallow().unwrap());

    let clone = repo.shallow_clone(&[]);
    assert!(ShellGit::new(clone.path()).is_shallow().unwrap());
}

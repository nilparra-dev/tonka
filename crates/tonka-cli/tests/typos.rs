//! An anchor whose ID looks like an open item with one character outside the
//! ID alphabet: lint reports the likely typo, `--changed` catches new ones,
//! and `done` refuses to leave the code pointing at a near-miss.

mod common;

use common::Repo;

const ITEMS: &str = "# tonka 1
auth-7f3k  Passkey login  @nil
bill-2m9q  PDF invoices
";

fn repo(anchor: &str) -> Repo {
    let repo = Repo::git_init();
    repo.write_items_text(ITEMS);
    repo.write("src/auth.ts", anchor);
    repo.commit("start\n\nWork: auth-7f3k");
    repo
}

#[test]
fn lint_reports_a_one_character_typo_of_an_open_item() {
    let repo = repo("// TODO(auth-7f3i): validate challenge\n");
    let run = repo.tonka(&["lint"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stderr, "tonka: 1 problem\n");
    assert_eq!(
        run.stdout,
        "src/auth.ts:1:4: malformed anchor TODO(auth-7f3i); did you mean auth-7f3k? \
         write TODO(auth-7f3k)\n"
    );
    // Lint only reports: the source file is untouched.
    assert_eq!(
        repo.read("src/auth.ts"),
        "// TODO(auth-7f3i): validate challenge\n"
    );

    let run = repo.tonka(&["lint", "--json"]);
    assert_eq!(run.code, 1);
    assert!(
        run.stdout.contains("\"rule\":\"malformed-anchor\""),
        "{}",
        run.stdout
    );
}

#[test]
fn lint_changed_reports_a_new_typo() {
    let repo = repo("// TODO(bill-2m9q): render totals\n");
    repo.git(&["checkout", "-q", "-b", "auth-7f3k-passkeys"]);
    repo.write(
        "src/auth.ts",
        "// TODO(bill-2m9q): render totals\n// FIXME(auth-7f3i): validate challenge\n",
    );
    repo.commit("start the passkey work\n\nWork: auth-7f3k");

    let run = repo.tonka(&["lint", "--changed"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "src/auth.ts:2:4: malformed anchor FIXME(auth-7f3i); did you mean auth-7f3k? \
         write FIXME(auth-7f3k)\n"
    );
}

#[test]
fn lint_ignores_ambiguous_and_unrelated_near_misses() {
    let repo = Repo::git_init();
    repo.write_items_text(
        "# tonka 1
auth-7f3k  Passkey login
auth-7f3j  Adjacent id
bill-2m9q  PDF invoices
",
    );
    repo.write(
        "src/auth.ts",
        "// TODO(auth-7f3i): ambiguous, two open items are one character away\n\
         // TODO(bill-7f3i): unrelated area and too far from bill-2m9q\n\
         // TODO(label): a plain label\n\
         // TODO: no id at all\n\
         // TODO(auth-7f3k): a valid anchor\n",
    );
    repo.commit("start");

    let run = repo.tonka(&["lint"]);
    assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{}", run.stderr);
}

#[test]
fn done_refuses_to_close_the_item_a_typo_names() {
    let repo = repo("// TODO(auth-7f3i): validate challenge\n");

    let run = repo.tonka(&["done", "auth-7f3k"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert!(
        run.stderr.contains("cannot close auth-7f3k"),
        "{}",
        run.stderr
    );
    assert!(
        run.stderr.contains("src/auth.ts:1:4 has TODO(auth-7f3i)"),
        "{}",
        run.stderr
    );
    assert!(
        run.stderr.contains("write TODO(auth-7f3k) before closing"),
        "{}",
        run.stderr
    );
    assert!(repo.has_item("auth-7f3k"));

    // --discard gives up uncommitted item text, not a live near-miss anchor.
    let run = repo.tonka(&["done", "auth-7f3k", "--discard"]);
    assert_eq!(run.code, 2);
    assert!(
        run.stderr.contains("looks like a typo of auth-7f3k"),
        "{}",
        run.stderr
    );
    assert!(repo.has_item("auth-7f3k"));
}

#[test]
fn done_still_closes_an_unrelated_item() {
    let repo = repo("// TODO(auth-7f3i): validate challenge\n");
    let run = repo.tonka(&["done", "bill-2m9q"]);
    assert_eq!(
        (run.code, run.stdout.as_str()),
        (0, "bill-2m9q done\n"),
        "{}",
        run.stderr
    );
    assert!(!repo.has_item("bill-2m9q"));
}

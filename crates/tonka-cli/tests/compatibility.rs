mod common;

use common::Repo;
use serde_json::{Value, json};

const AUTH: &str = "auth-7f3k  Passkey login  @nil @ana  | Keep café accounts: A | B.";
const BILL: &str = "bill-2m9q    PDF invoices";

#[test]
fn single_file_requires_manual_migration_even_with_a_bad_header() {
    let repo = Repo::git_init();
    for header in ["# tonka 1", "# tonka 2", "Team notes"] {
        let text = format!("{header}\n{AUTH}\n");
        repo.write("TONKA", &text);
        repo.commit("save single file");
        for args in [
            &["ls"][..],
            &["show", "auth-7f3k"],
            &["lint"],
            &["init"],
            &["new", "Another"],
        ] {
            let run = repo.tonka(args);
            assert_eq!(run.code, 2, "{args:?}: {}", run.stderr);
            assert!(run.stderr.contains("one file per item"), "{}", run.stderr);
            assert_eq!(repo.read("TONKA"), text);
        }
        assert_eq!(repo.git(&["status", "--porcelain"]), "");
    }
}

#[test]
fn split_open_lines_and_recover_older_closures_from_git() {
    let repo = Repo::git_init();
    let legacy = format!("# tonka 1\n{AUTH}\n\n{BILL}\n");
    let original = format!("{legacy}perf-ny7x  Benchmark show and lint\n");
    repo.write("TONKA", &original);
    repo.write("src/login.rs", "// TODO(auth-7f3k): check challenge\n");
    repo.commit("start login\n\nWork: auth-7f3k");
    repo.write("TONKA", &legacy);
    repo.commit("finish benchmarks\n\nWork: perf-ny7x");

    let saved = repo.git(&["show", "HEAD:TONKA"]);
    repo.git(&["rm", "TONKA"]);
    repo.write("TONKA/README", "# tonka 2\n");
    let mut lines = saved.lines();
    assert_eq!(lines.next(), Some("# tonka 1"));
    for line in lines.filter(|line| !line.is_empty()) {
        let id = line.split_whitespace().next().unwrap();
        repo.write(&format!("TONKA/{id}"), &format!("{line}\n"));
    }
    let lint = repo.tonka(&["lint"]);
    assert_eq!(lint.code, 0, "{}{}", lint.stdout, lint.stderr);
    repo.commit("split open items");
    assert_eq!(repo.git(&["show", "HEAD^:TONKA"]), legacy);
    assert_eq!(
        repo.git(&["show", "HEAD:TONKA/auth-7f3k"]),
        format!("{AUTH}\n")
    );
    assert_eq!(
        repo.git(&["show", "HEAD:TONKA/bill-2m9q"]),
        format!("{BILL}\n")
    );
    let show = repo.tonka(&["show", "auth-7f3k", "--json"]);
    assert_eq!(show.code, 0, "{}", show.stderr);
    let item: Value = serde_json::from_str(&show.stdout).unwrap();
    assert_eq!(item["owners"], json!(["nil", "ana"]));
    assert_eq!(item["description"], "Keep café accounts: A | B.");
    assert_eq!(item["anchors"][0]["text"], "check challenge");
    assert_eq!(item["commits"][0]["subject"], "start login");

    assert_eq!(repo.tonka(&["done", "bill-2m9q"]).code, 0);
    repo.commit("finish invoices");
    let done = repo.tonka(&["ls", "--done"]);
    assert_eq!(done.code, 0, "{}", done.stderr);
    assert!(done.stdout.contains("PDF invoices"));
    assert!(!done.stdout.contains("perf-ny7x"));
    assert_eq!(repo.git(&["show", "HEAD~3:TONKA"]), original);
}

#[test]
fn first_v2_readme_still_works_and_invalid_headers_block_writes() {
    let repo = Repo::git_init();
    repo.write_items(&[AUTH, BILL]);
    repo.commit("original v2 layout");
    let list = repo.tonka(&["ls"]);
    assert_eq!(list.code, 0, "{}", list.stderr);
    assert!(list.stdout.contains("Passkey login"));
    assert!(list.stdout.contains("PDF invoices"));
    assert_eq!(repo.tonka(&["lint"]).code, 0);
    assert_eq!(repo.git(&["status", "--porcelain"]), "");

    for header in ["# tonka 1", "# tonka 99", "Team notes", ""] {
        let text = format!("{header}\nKeep this paragraph.\n");
        repo.write("TONKA/README", &text);
        repo.commit("change header");
        let lint = repo.tonka(&["lint"]);
        assert_eq!(lint.code, 1, "{}", lint.stderr);
        assert!(lint.stdout.contains("TONKA/README"), "{}", lint.stdout);
        for args in [&["init"][..], &["new", "Another"], &["done", "bill-2m9q"]] {
            let run = repo.tonka(args);
            assert_eq!(run.code, 2, "{args:?}: {}", run.stderr);
            assert!(run.stderr.contains("version"), "{}", run.stderr);
        }
        assert_eq!(repo.read("TONKA/README"), text);
        assert_eq!(repo.git(&["status", "--porcelain"]), "");
    }
}

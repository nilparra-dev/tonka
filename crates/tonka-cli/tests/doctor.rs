mod common;

use common::Repo;
use serde_json::{Value, json};
use std::path::Path;

fn report(repo: &Repo, code: i32) -> Value {
    let run = repo.tonka(&["doctor", "--json"]);
    assert_eq!(run.code, code, "{}{}", run.stdout, run.stderr);
    assert!(run.stderr.is_empty());
    serde_json::from_str(&run.stdout).unwrap()
}

#[test]
fn invalid_git_config_is_an_execution_error() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write(".git/config", "[broken\n");
    let run = repo.tonka(&["doctor"]);
    assert_eq!(run.code, 2, "{}{}", run.stdout, run.stderr);
    assert!(run.stderr.contains("config"));
}

#[cfg(unix)]
#[test]
fn non_executable_tonka_hook_is_disabled() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::git_init();
    repo.write_items(&[]);
    assert_eq!(repo.tonka(&["hook", "install"]).code, 0);
    let path = repo.path().join(".git/hooks/commit-msg");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let doc = report(&repo, 1);
    assert_eq!(doc["hook"]["status"], "disabled");
    assert!(doc["issues"].to_string().contains("tonka hook install"));
}

#[test]
fn outside_a_repo_reports_both_fixes_without_initializing() {
    let repo = Repo::plain();
    let doc = report(&repo, 1);
    assert_eq!(doc["git"]["repository"], false);
    assert!(doc["git"]["version"].is_string());
    assert_eq!(doc["shallow"], Value::Null);
    assert_eq!(doc["hook"], json!({"status":"unavailable","path":null}));
    assert_eq!(doc["format"], Value::Null);
    let text = repo.tonka(&["doctor"]);
    assert_eq!(text.code, 1);
    for fix in ["git init", "tonka init"] {
        assert!(doc["issues"].to_string().contains(fix));
        assert!(text.stdout.contains(fix));
    }
    assert_eq!(std::fs::read_dir(repo.path()).unwrap().count(), 0);
}

#[test]
fn missing_git_still_checks_the_format() {
    let repo = Repo::plain();
    repo.write_items(&[]);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_tonka"))
        .current_dir(repo.path())
        .env("PATH", repo.path())
        .args(["--json", "doctor"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["git"], json!({"version":null,"repository":false}));
    assert_eq!(doc["format"], "2");
    assert!(doc["issues"][0].as_str().unwrap().contains("PATH"));
}

#[test]
fn format_errors_are_diagnostics() {
    let repo = Repo::git_init();
    repo.write("TONKA", "# tonka 1\n");
    assert!(report(&repo, 1)["issues"].to_string().contains("Migrate"));
    std::fs::remove_file(repo.path().join("TONKA")).unwrap();
    repo.write("TONKA/README", "bad header");
    assert!(report(&repo, 1)["issues"].to_string().contains("# tonka 2"));
    repo.write("TONKA/README", "# tonka 99\n");
    assert_eq!(report(&repo, 1)["format"], "99");
    assert_eq!(repo.read("TONKA/README"), "# tonka 99\n");
    assert_eq!(repo.tonka(&["doctor", "--fix"]).code, 2);
}

#[test]
fn shallow_clone_names_the_recovery_command() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.commit("initial");
    repo.commit("next");
    let clone = repo.shallow_clone(&[]);
    let doc = report(&clone, 1);
    assert_eq!(doc["shallow"], true);
    assert!(doc["issues"].to_string().contains("git fetch --unshallow"));
}

#[test]
fn custom_hooks_are_optional_and_never_replaced() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.git(&["config", "core.hooksPath", "custom hooks"]);
    assert_eq!(repo.tonka(&["hook", "install"]).code, 0);
    let doc = report(&repo, 0);
    assert_eq!(doc["hook"]["status"], "tonka");
    assert_eq!(
        Path::new(doc["hook"]["path"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        repo.path()
            .join("custom hooks/commit-msg")
            .canonicalize()
            .unwrap()
    );
    repo.write("custom hooks/commit-msg", "#!/bin/sh\nexit 1\n");
    assert_eq!(report(&repo, 0)["hook"]["status"], "foreign");
    assert_eq!(repo.read("custom hooks/commit-msg"), "#!/bin/sh\nexit 1\n");
    repo.git(&["config", "core.hooksPath", "/dev/null"]);
    assert_eq!(report(&repo, 0)["hook"]["status"], "disabled");
}

#[test]
fn linked_worktree_uses_shared_hook_and_its_own_root() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.commit("initial");
    let linked = Repo::plain();
    repo.git(&[
        "worktree",
        "add",
        "--detach",
        linked.path().to_str().unwrap(),
        "HEAD",
    ]);
    assert_eq!(repo.tonka(&["hook", "install"]).code, 0);
    let doc = report(&linked, 0);
    assert_eq!(doc["hook"]["status"], "tonka");
    assert_eq!(
        Path::new(doc["root"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        linked.path().canonicalize().unwrap()
    );
    assert_eq!(
        Path::new(doc["hook"]["path"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        repo.path()
            .join(".git/hooks/commit-msg")
            .canonicalize()
            .unwrap()
    );
}

#[test]
fn healthy_without_an_optional_hook() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    let doc = report(&repo, 0);
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["version"], env!("CARGO_PKG_VERSION"));
    let short = format!("tonka {}", env!("CARGO_PKG_VERSION"));
    assert_eq!(repo.tonka(&["-V"]).stdout.trim(), short);
    let detailed = match doc.get("revision").unwrap() {
        Value::String(sha) => {
            assert!(matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit()));
            format!("{short} ({sha})")
        }
        Value::Null => short,
        other => panic!("unexpected revision: {other}"),
    };
    assert_eq!(repo.tonka(&["--version"]).stdout.trim(), detailed);
    assert_eq!(
        Path::new(doc["binary"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        Path::new(env!("CARGO_BIN_EXE_tonka"))
            .canonicalize()
            .unwrap()
    );
    assert_eq!(
        Path::new(doc["root"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        repo.path().canonicalize().unwrap()
    );
    assert_eq!(doc["git"]["repository"], true);
    assert_eq!(doc["git"]["version"], repo.git(&["--version"]).trim());
    assert_eq!(doc["shallow"], false);
    assert_eq!(doc["format"], "2");
    assert_eq!(doc["issues"], json!([]));
    assert_eq!(doc["hook"]["status"], "missing");
    let path = Path::new(doc["hook"]["path"].as_str().unwrap());
    assert_eq!(
        path,
        Path::new(doc["root"].as_str().unwrap()).join(".git/hooks/commit-msg")
    );
    assert!(!path.exists());
    let text = repo.tonka_in("TONKA", &["doctor"]);
    assert_eq!(text.code, 0);
    for key in ["binary", "root", "version"] {
        assert!(text.stdout.contains(doc[key].as_str().unwrap()));
    }
    assert!(text.stdout.contains("commit-msg: missing"));
}

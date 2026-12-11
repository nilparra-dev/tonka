mod common;

use common::Repo;
use serde_json::{Value, json};

fn repo() -> Repo {
    let repo = Repo::git_init();
    repo.write_items(&["api-0001  First", "web-0002  Second", "web-0003  Third"]);
    repo.write("b.ts", "// TODO(web-0002): later\n");
    repo.commit("initial\n\nWork: web-0002");
    repo.write("a.ts", "// TODO(web-0002): earlier\n");
    repo.commit("latest\n\nWork: web-0002");
    repo
}

fn data(repo: &Repo, args: &[&str]) -> Value {
    let run = repo.tonka(args);
    assert_eq!(run.code, 0, "{}", run.stderr);
    serde_json::from_str(&run.stdout).unwrap()
}

#[test]
fn show_limits_each_section_in_its_normal_order() {
    let repo = repo();
    let show = data(&repo, &["show", "web-0002", "--json", "--limit", "1"]);
    assert_eq!(show["totals"], json!({"anchors": 2, "commits": 2}));
    assert_eq!(show["anchors"].as_array().unwrap().len(), 1);
    assert_eq!(show["anchors"][0]["path"], "a.ts");
    assert_eq!(show["commits"].as_array().unwrap().len(), 1);
    assert_eq!(show["commits"][0]["subject"], "latest");

    let text = repo.tonka(&["show", "web-0002", "--limit", "1"]);
    assert!(text.stdout.contains("anchors 2\n  a.ts:1"));
    assert!(text.stdout.contains("commits 2\n"));
    assert_eq!(text.stdout.matches("... 1 more").count(), 2);
    assert!(!text.stdout.contains("initial"));
    assert!(!text.stdout.contains("b.ts"));
    let counts = data(&repo, &["show", "web-0002", "--json", "--limit", "0"]);
    assert_eq!(counts["totals"], show["totals"]);
    assert_eq!(counts["anchors"], json!([]));
    assert_eq!(counts["commits"], json!([]));
}

#[test]
fn list_filters_before_limiting_open_and_closed_items() {
    let repo = repo();
    let args = ["ls", "--area", "web", "--limit", "1", "--json"];
    let open = data(&repo, &args);
    assert_eq!(open["totals"]["items"], 2);
    assert_eq!(open["items"].as_array().unwrap().len(), 1);
    assert_eq!(open["items"][0]["id"], "web-0002");
    assert_eq!(open["items"][0]["anchors"], 2);
    for id in ["api-0001", "web-0002", "web-0003"] {
        repo.remove_item(id);
    }
    repo.commit("close");
    let mut args = args.to_vec();
    args.push("--done");
    let closed = data(&repo, &args);
    assert_eq!(closed["totals"], open["totals"]);
    assert_eq!(closed["items"].as_array().unwrap().len(), 1);
    assert_eq!(closed["items"][0]["id"], "web-0002");
    let text = repo.tonka(&["ls", "--done", "--limit", "0"]);
    assert_eq!(text.stdout, "  ... 3 more\n");
    assert_eq!(
        repo.tonka(&["show", "web-0002", "--trailers", "--limit", "1"])
            .code,
        2
    );
}

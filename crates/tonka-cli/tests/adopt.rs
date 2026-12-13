//! End-to-end tests of `tonka adopt`: the dry-run plan, `--write`, the area
//! rules, encodings and line endings, targets, warnings, JSON and errors.
//!
//! IDs are random on every run. Snapshots filter them to `<id>`; the tests
//! that need the real one read it from the output or from `--json`.

mod common;

use std::path::Path;

use common::Repo;
use insta::assert_snapshot;
use serde_json::Value;

/// The Crockford base32 alphabet used in an ID suffix.
const ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// The end of an ID that starts at `start`, or `None`. This is the
/// `[a-z][a-z0-9]*-[0-9a-hjkmnp-tv-z]{4}` shape, matched greedily.
fn id_at(bytes: &[u8], start: usize) -> Option<usize> {
    let mut index = start;
    if !bytes.get(index)?.is_ascii_lowercase() {
        return None;
    }
    index += 1;
    while bytes
        .get(index)
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        index += 1;
    }
    if bytes.get(index) != Some(&b'-') {
        return None;
    }
    index += 1;
    let suffix = index;
    while bytes.get(index).is_some_and(|byte| ALPHABET.contains(byte)) {
        index += 1;
    }
    (index - suffix == 4).then_some(index)
}

/// Replaces every generated ID with `<id>` so snapshots survive the random
/// suffix. Insta's `filters` feature is not enabled for this crate.
fn hide_ids(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        if let Some(end) = id_at(bytes, index) {
            out.push_str("<id>");
            index = end;
        } else {
            let ch = text[index..].chars().next().unwrap();
            out.push(ch);
            index += ch.len_utf8();
        }
    }
    out
}

/// `(id, path, line, title)` for every line of the item list.
fn item_lines(stdout: &str) -> Vec<(String, String, u64, String)> {
    stdout
        .lines()
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .map(|line| {
            let rest = line.strip_prefix("  ").unwrap();
            let (id, rest) = rest.split_once("  ").unwrap();
            let (location, title) = rest.split_once("  ").unwrap();
            let (path, line) = location.rsplit_once(':').unwrap();
            (
                id.to_owned(),
                path.to_owned(),
                line.parse().unwrap(),
                title.to_owned(),
            )
        })
        .collect()
}

fn json_doc(stdout: &str) -> Value {
    assert_eq!(
        stdout.lines().count(),
        1,
        "JSON must be one line:\n{stdout}"
    );
    serde_json::from_str(stdout).unwrap_or_else(|err| panic!("invalid JSON: {err}\n{stdout}"))
}

fn item_paths(doc: &Value) -> Vec<String> {
    doc["items"]
        .as_array()
        .unwrap_or_else(|| panic!("no items array in {doc}"))
        .iter()
        .map(|item| item["path"].as_str().unwrap().to_owned())
        .collect()
}

fn file_diff<'a>(doc: &'a Value, path: &str) -> &'a str {
    doc["files"]
        .as_array()
        .unwrap_or_else(|| panic!("no files array in {doc}"))
        .iter()
        .find(|file| file["path"] == path)
        .unwrap_or_else(|| panic!("no diff for {path} in {}", doc["files"]))
        .get("diff")
        .and_then(Value::as_str)
        .unwrap()
}

fn read_bytes(repo: &Repo, relative: &str) -> Vec<u8> {
    std::fs::read(repo.path().join(relative)).unwrap()
}

/// Writes raw bytes, for the encodings `Repo::write` cannot express.
fn write_bytes(repo: &Repo, relative: &str, bytes: &[u8]) {
    let path = repo.path().join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// UTF-16LE with a BOM, for the round-trip test.
fn utf16le(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xfe];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn decode_utf16le(bytes: &[u8]) -> String {
    assert_eq!(&bytes[..2], &[0xff, 0xfe], "the BOM must stay");
    assert_eq!(bytes.len() % 2, 0, "UTF-16 has two bytes per unit");
    let units: Vec<u16> = bytes[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16(&units).unwrap()
}

/// Every file under the repo, relative and sorted, ignoring `.git`.
fn files_under(repo: &Repo) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" {
                continue;
            }
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &relative, out);
            } else {
                out.push(relative);
            }
        }
    }
    let mut out = Vec::new();
    walk(&repo.path(), "", &mut out);
    out
}

#[test]
fn adopt_dry_run_plans_without_writing() {
    let repo = Repo::git_init();
    let source = "export function login() {\n  // TODO: validate challenge before saving\n  return true;\n}\n";
    repo.write("src/auth/login.ts", source);
    let before = read_bytes(&repo, "src/auth/login.ts");

    let run = repo.tonka(&["adopt", "src/auth/login.ts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");

    let items = item_lines(&run.stdout);
    assert_eq!(items.len(), 1, "{}", run.stdout);
    let (id, path, line, title) = &items[0];
    assert!(id.starts_with("auth-"), "{id}");
    assert_eq!(path, "src/auth/login.ts");
    assert_eq!(*line, 2);
    assert_eq!(title, "validate challenge before saving");
    assert_eq!(
        run.stdout.lines().next().unwrap(),
        "would adopt 1 item in 1 file"
    );
    assert!(
        run.stdout
            .contains("-  // TODO: validate challenge before saving\n"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains(&format!(
            "+  // TODO({id}): validate challenge before saving\n"
        )),
        "{}",
        run.stdout
    );

    // A dry run touches nothing at all.
    assert_eq!(read_bytes(&repo, "src/auth/login.ts"), before.as_slice());
    assert!(repo.item_ids().is_empty());
    assert!(!repo.path().join("TONKA").exists());

    assert_snapshot!(hide_ids(&run.stdout));
}

#[test]
fn adopt_write_creates_items_and_anchors() {
    let repo = Repo::git_init();
    repo.write(
        "src/bill/invoice.ts",
        "// TODO: render totals\n// TODO: remove the old flag\n",
    );

    let run = repo.tonka(&["adopt", "--write"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");

    let items = item_lines(&run.stdout);
    assert_eq!(items.len(), 2, "{}", run.stdout);
    assert_eq!(
        run.stdout.lines().next().unwrap(),
        "adopted 2 items in 1 file"
    );
    // Write mode prints the summary and the item lines, never a diff.
    assert!(!run.stdout.contains("--- a/"), "{}", run.stdout);
    assert!(!run.stdout.contains("@@"), "{}", run.stdout);
    for (id, path, _, title) in &items {
        assert!(id.starts_with("bill-"), "{id}");
        assert_eq!(path, "src/bill/invoice.ts");
        assert_eq!(repo.read_item(id), format!("{id}  {title}\n"));
    }
    assert_eq!(
        items
            .iter()
            .map(|(_, _, line, title)| (*line, title.as_str()))
            .collect::<Vec<_>>(),
        [(1, "render totals"), (2, "remove the old flag")]
    );

    let id0 = &items[0].0;
    let id1 = &items[1].0;
    assert_eq!(
        repo.read("src/bill/invoice.ts"),
        format!("// TODO({id0}): render totals\n// TODO({id1}): remove the old flag\n")
    );
    assert!(repo.read("TONKA/README").starts_with("# tonka 2\n"));
    assert_eq!(repo.item_ids().len(), 2);

    let lint = repo.tonka(&["lint"]);
    assert_eq!(lint.code, 0, "{}", lint.stderr);
    assert_eq!(lint.stdout, "");
    assert_eq!(lint.stderr, "");

    assert_snapshot!(hide_ids(&run.stdout));
}

#[test]
fn adopt_a_second_write_finds_nothing() {
    let repo = Repo::git_init();
    repo.write(
        "src/tasks/a.ts",
        "// TODO: first task\n// TODO: second task\n",
    );

    let first = repo.tonka(&["adopt", "--write"]);
    assert_eq!(first.code, 0, "{}", first.stderr);
    let items = item_lines(&first.stdout);
    assert_eq!(items.len(), 2, "{}", first.stdout);
    let source = read_bytes(&repo, "src/tasks/a.ts");
    let ids = repo.item_ids();
    assert_eq!(ids.len(), 2);
    let files = files_under(&repo);

    let second = repo.tonka(&["adopt", "--write"]);
    assert_eq!(second.code, 0, "{}", second.stderr);
    assert_eq!(second.stderr, "");
    assert_eq!(second.stdout, "no plain TODOs found\n");

    // The same bytes, the same item files, no new file anywhere.
    assert_eq!(read_bytes(&repo, "src/tasks/a.ts"), source);
    assert_eq!(repo.item_ids(), ids);
    assert_eq!(files_under(&repo), files);
    // The anchors in the source still name the IDs from the first run.
    let text = String::from_utf8(source).unwrap();
    for (id, _, _, _) in &items {
        assert!(text.contains(&format!("TODO({id})")), "{text}");
    }
}

#[test]
fn adopt_uses_one_area_or_derives_it_per_path() {
    let repo = Repo::git_init();
    repo.write("packages/auth/src/login.ts", "// TODO: challenge\n");
    repo.write("packages/billing/src/invoice.ts", "// TODO: totals\n");
    repo.write("README.md", "<!-- TODO: root note -->\n");
    let fallback = repo
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    let doc = json_doc(&repo.tonka(&["adopt", "--json"]).stdout);
    let rows: Vec<(&str, &str)> = doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            assert_eq!(item.as_object().unwrap().len(), 5, "{item}");
            (
                item["path"].as_str().unwrap(),
                item["area"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("README.md", fallback.as_str()),
            ("packages/auth/src/login.ts", "auth"),
            ("packages/billing/src/invoice.ts", "billing"),
        ]
    );
    for item in doc["items"].as_array().unwrap() {
        let area = item["area"].as_str().unwrap();
        let id = item["id"].as_str().unwrap();
        assert!(id.starts_with(&format!("{area}-")), "{id} in {area}");
    }

    let doc = json_doc(
        &repo
            .tonka(&["adopt", "--area", "platform", "--json"])
            .stdout,
    );
    let items = doc["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    for item in items {
        assert_eq!(item["area"], "platform", "{item}");
        assert!(
            item["id"].as_str().unwrap().starts_with("platform-"),
            "{item}"
        );
    }
}

#[test]
fn adopt_round_trips_crlf_and_boms() {
    let repo = Repo::git_init();
    let crlf = "// TODO: fix the flag\r\n// context\r\n";
    let bom_text = "// TODO: write the bom test\n";
    let mut bom = vec![0xef, 0xbb, 0xbf];
    bom.extend_from_slice(bom_text.as_bytes());
    let utf16 = "// TODO: keep the flag\r\n// context 😀\r\n";
    write_bytes(&repo, "src/crlf.ts", crlf.as_bytes());
    write_bytes(&repo, "src/bom.ts", &bom);
    write_bytes(&repo, "src/utf16.ts", &utf16le(utf16));

    let run = repo.tonka(&["adopt", "--write", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let doc = json_doc(&run.stdout);
    let items = doc["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{doc}");
    let id_for = |path: &str| {
        items
            .iter()
            .find(|item| item["path"] == path)
            .unwrap_or_else(|| panic!("no item for {path} in {}", doc["items"]))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    // CRLF: the anchor is inserted, every line ending stays `\r\n` and the
    // diff never shows the `\r`.
    let crlf_id = id_for("src/crlf.ts");
    let bytes = read_bytes(&repo, "src/crlf.ts");
    assert_eq!(bytes.iter().filter(|byte| **byte == b'\n').count(), 2);
    assert_eq!(
        bytes.windows(2).filter(|pair| *pair == b"\r\n").count(),
        2,
        "every newline must keep its carriage return"
    );
    let text = String::from_utf8(bytes).unwrap();
    assert_eq!(
        text,
        format!("// TODO({crlf_id}): fix the flag\r\n// context\r\n")
    );
    let diff = file_diff(&doc, "src/crlf.ts");
    assert!(!diff.contains('\r'), "{diff:?}");
    assert!(diff.contains("-// TODO: fix the flag\n"), "{diff}");
    assert!(
        diff.contains(&format!("+// TODO({crlf_id}): fix the flag\n")),
        "{diff}"
    );

    // UTF-8 BOM: exactly one BOM, and it stays at the front.
    let bom_id = id_for("src/bom.ts");
    let bytes = read_bytes(&repo, "src/bom.ts");
    assert_eq!(&bytes[..3], &[0xef, 0xbb, 0xbf]);
    let text = std::str::from_utf8(&bytes[3..]).unwrap();
    assert_eq!(text, format!("// TODO({bom_id}): write the bom test\n"));
    assert!(!text.starts_with('\u{feff}'));

    // UTF-16LE: the BOM, the encoding, the surrogate pair and `\r\n` all
    // survive, and reencoding the decoded text gives the same bytes.
    let utf16_id = id_for("src/utf16.ts");
    let bytes = read_bytes(&repo, "src/utf16.ts");
    let text = decode_utf16le(&bytes);
    assert_eq!(
        text,
        format!("// TODO({utf16_id}): keep the flag\r\n// context 😀\r\n")
    );
    assert_eq!(text.matches("\r\n").count(), 2);
    assert_eq!(utf16le(&text), bytes);
    assert!(!file_diff(&doc, "src/utf16.ts").contains('\r'));
}

#[test]
fn adopt_keeps_a_last_line_without_a_newline() {
    let repo = Repo::git_init();
    repo.write("src/end.ts", "const a = 1;\n// TODO: keep the last line");
    let before = read_bytes(&repo, "src/end.ts");

    let dry = repo.tonka(&["adopt", "src/end.ts"]);
    assert_eq!(dry.code, 0, "{}", dry.stderr);
    assert_eq!(read_bytes(&repo, "src/end.ts"), before.as_slice());

    let run = repo.tonka(&["adopt", "src/end.ts", "--write"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let items = item_lines(&run.stdout);
    assert_eq!(items.len(), 1, "{}", run.stdout);
    let id = &items[0].0;
    // No newline is added at the end.
    assert_eq!(
        repo.read("src/end.ts"),
        format!("const a = 1;\n// TODO({id}): keep the last line")
    );
}

/// Replacing through a temporary must keep the mode of a script.
#[cfg(unix)]
#[test]
fn adopt_write_keeps_the_file_mode() {
    use std::os::unix::fs::PermissionsExt;

    let repo = Repo::git_init();
    repo.write("scripts/build.sh", "#!/bin/sh\n# TODO: fail on error\n");
    let path = repo.path().join("scripts/build.sh");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o750)).unwrap();

    let run = repo.tonka(&["adopt", "scripts/build.sh", "--write"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o750, "the script must stay executable");
}

#[test]
fn adopt_leaves_existing_and_malformed_anchors_alone() {
    let repo = Repo::git_init();
    let source = "// TODO(auth-7f3k): anchored\n\
                  // TODO(auth-7f3i): malformed\n\
                  // TODO(note): parenthesized note\n\
                  // FIXME: not adopted\n\
                  // HACK: not adopted\n\
                  // todo: lowercase\n";
    repo.write("src/mixed.ts", source);
    let before = read_bytes(&repo, "src/mixed.ts");

    let dry = repo.tonka(&["adopt"]);
    assert_eq!(dry.code, 0, "{}", dry.stderr);
    assert_eq!(dry.stderr, "");
    assert_eq!(dry.stdout, "no plain TODOs found\n");

    let run = repo.tonka(&["adopt", "--write"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(run.stdout, "no plain TODOs found\n");
    assert_eq!(read_bytes(&repo, "src/mixed.ts"), before.as_slice());
    assert!(repo.item_ids().is_empty());
    // Nothing to adopt means no items directory is created either.
    assert!(!repo.path().join("TONKA").exists());
}

#[test]
fn adopt_targets_a_file_a_directory_and_a_path_with_spaces() {
    let repo = Repo::git_init();
    repo.write("src/a.ts", "// TODO: alpha\n");
    repo.write("src/b.ts", "// TODO: beta\n");
    repo.write("docs/my plan.md", "<!-- TODO: plan the work -->\n");

    let file = json_doc(&repo.tonka(&["adopt", "docs/my plan.md", "--json"]).stdout);
    assert_eq!(item_paths(&file), ["docs/my plan.md"]);
    assert_eq!(file["items"][0]["line"], 1);
    assert_eq!(file["items"][0]["title"], "plan the work");

    let directory = json_doc(&repo.tonka(&["adopt", "src", "--json"]).stdout);
    assert_eq!(item_paths(&directory), ["src/a.ts", "src/b.ts"]);

    // An absolute path inside the repo means the same target.
    let absolute = repo.path().join("src");
    let absolute = absolute.to_str().unwrap();
    let from_absolute = json_doc(&repo.tonka(&["adopt", absolute, "--json"]).stdout);
    assert_eq!(item_paths(&from_absolute), ["src/a.ts", "src/b.ts"]);

    // The default is the whole repository, spaces and all.
    let whole = json_doc(&repo.tonka(&["adopt", "--json"]).stdout);
    assert_eq!(
        item_paths(&whole),
        ["docs/my plan.md", "src/a.ts", "src/b.ts"]
    );
}

#[test]
fn adopt_skips_ignored_files() {
    let repo = Repo::git_init();
    repo.write(".ignore", "ignored/\n");
    repo.write("ignored/hidden.ts", "// TODO: hidden task\n");
    repo.write("src/visible.ts", "// TODO: visible task\n");

    let run = repo.tonka(&["adopt", "--write", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let doc = json_doc(&run.stdout);
    assert_eq!(item_paths(&doc), ["src/visible.ts"]);
    // The ignored file keeps its plain TODO and is never rewritten.
    assert_eq!(repo.read("ignored/hidden.ts"), "// TODO: hidden task\n");
    let visible = repo.read("src/visible.ts");
    assert!(visible.contains("TODO("), "{visible}");
    assert!(!visible.contains("// TODO: visible task"), "{visible}");
}

#[test]
fn adopt_a_read_only_source_rolls_everything_back() {
    let repo = Repo::git_init();
    let first = "// TODO: first task\n";
    let second = "// TODO: second task\n";
    repo.write("src/a.ts", first);
    repo.write("src/z.ts", second);

    // `src/a.ts` sorts first and is written before `src/z.ts` fails.
    let blocked = repo.path().join("src/z.ts");
    let original_permissions = std::fs::metadata(&blocked).unwrap().permissions();
    let mut read_only = original_permissions.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&blocked, read_only).unwrap();

    let run = repo.tonka(&["adopt", "--write"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("z.ts"), "{}", run.stderr);
    assert!(repo.item_ids().is_empty(), "{:?}", repo.item_ids());
    assert_eq!(repo.read("src/a.ts"), first);
    assert_eq!(repo.read("src/z.ts"), second);

    std::fs::set_permissions(&blocked, original_permissions).unwrap();
}

#[test]
#[cfg(windows)]
fn adopt_refuses_to_write_when_a_source_cannot_be_read() {
    use std::os::windows::fs::OpenOptionsExt;

    let repo = Repo::git_init();
    repo.write("app.rs", "// TODO: adopt me\n");
    repo.write("locked.rs", "// TODO: hidden\n");
    write_bytes(&repo, "font.woff", b"\0font");
    let _locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(repo.path().join("locked.rs"))
        .unwrap();

    let preview = repo.tonka(&["adopt"]);
    assert_eq!(preview.code, 0, "{}", preview.stderr);
    assert!(preview.stderr.contains("locked.rs"));
    assert!(preview.stderr.contains("skipped 1 binary file"));
    let write = repo.tonka(&["adopt", "--write"]);
    assert_eq!(write.code, 2, "{}", write.stderr);
    assert!(write.stderr.contains("locked.rs"));
    assert!(repo.item_ids().is_empty());
    assert_eq!(repo.read("app.rs"), "// TODO: adopt me\n");
}

#[test]
fn concurrent_new_and_adopt_keep_both_items_and_the_correct_anchor() {
    let repo = Repo::git_init();
    repo.write_items(&[]);
    repo.write("src/app.rs", "// TODO: check input\n");
    repo.commit("base");
    let mut new = repo.spawn_tonka(&["new", "Update notes", "--area", "docs"]);
    let mut adopt = repo.spawn_tonka(&["adopt", "src", "--area", "app", "--write"]);
    let created = new.wait().unwrap();
    let adopted = adopt.wait().unwrap();
    assert!(created.success() && adopted.success());
    let ids = repo.item_ids();
    assert_eq!(ids.len(), 2);
    assert!(repo.read_item(&ids[0]).contains("check input"));
    assert!(repo.read_item(&ids[1]).contains("Update notes"));
    assert_eq!(
        repo.read("src/app.rs"),
        format!("// TODO({}): check input\n", ids[0])
    );
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

#[test]
fn adopt_summarizes_binary_skips_separately_from_warnings() {
    let repo = Repo::git_init();
    repo.write("src/app.ts", "// TODO: adopt me\n");
    let binary = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x01];
    write_bytes(&repo, "assets/logo.png", &binary);
    write_bytes(&repo, "assets/font.woff", b"\0font");
    write_bytes(&repo, "bad.rs", &[0x80]);

    let dry = repo.tonka(&["adopt"]);
    assert_eq!(dry.code, 0, "{}", dry.stderr);
    assert_eq!(
        dry.stdout.lines().next().unwrap(),
        "would adopt 1 item in 1 file"
    );
    assert!(
        dry.stderr.contains("skipped 2 binary files"),
        "{}",
        dry.stderr
    );
    assert!(!dry.stderr.contains("assets/"));
    assert!(dry.stderr.contains("warning: bad.rs: not valid UTF-8"));
    assert!(repo.item_ids().is_empty());
    assert_eq!(repo.read("src/app.ts"), "// TODO: adopt me\n");

    // A binary file is a skip, not a scan failure: `--write` still applies
    // the readable file.
    let run = repo.tonka(&["adopt", "--write", "--verbose"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stderr.contains("assets/logo.png"));
    assert!(run.stderr.contains("assets/font.woff"));
    assert_eq!(
        run.stdout.lines().next().unwrap(),
        "adopted 1 item in 1 file"
    );
    let items = item_lines(&run.stdout);
    assert_eq!(items.len(), 1, "{}", run.stdout);
    assert_eq!(
        repo.read("src/app.ts"),
        format!("// TODO({}): adopt me\n", items[0].0)
    );
    assert!(repo.has_item(&items[0].0));
    assert_eq!(read_bytes(&repo, "assets/logo.png"), binary);
    let again = repo.tonka(&["adopt", "--write", "--json"]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    let doc: Value = serde_json::from_str(&again.stdout).unwrap();
    assert_eq!(doc["items"], serde_json::json!([]));
    assert_eq!(repo.item_ids(), [items[0].0.clone()]);
}

#[test]
fn adopt_json_has_the_documented_shape() {
    let repo = Repo::git_init();
    repo.write(
        "core/main.ts",
        "line one\n// TODO: first task\nline three\n",
    );

    let run = repo.tonka(&["adopt", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let doc = json_doc(&run.stdout);
    assert_eq!(doc.as_object().unwrap().len(), 4, "{doc}");
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["write"], false);

    let items = doc["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{doc}");
    let item = &items[0];
    assert_eq!(item.as_object().unwrap().len(), 5, "{item}");
    let id = item["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("core-"), "{id}");
    assert_eq!(item["area"], "core");
    assert_eq!(item["title"], "first task");
    assert_eq!(item["path"], "core/main.ts");
    assert_eq!(item["line"], 2);

    let files = doc["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{doc}");
    assert_eq!(files[0].as_object().unwrap().len(), 2, "{}", files[0]);
    assert_eq!(files[0]["path"], "core/main.ts");
    let expected_diff = format!(
        "--- a/core/main.ts\n\
         +++ b/core/main.ts\n\
         @@ -1,3 +1,3 @@\n\
         \x20line one\n\
         -// TODO: first task\n\
         +// TODO({id}): first task\n\
         \x20line three\n"
    );
    assert_eq!(files[0]["diff"], expected_diff, "{}", files[0]);
    assert_snapshot!("adopt_json_shape_dry", hide_ids(&run.stdout));

    // A second run generates new IDs, but the shape is the same. Write mode
    // keeps the diff in the report; only the text output omits it.
    let run = repo.tonka(&["adopt", "--json", "--write"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let doc = json_doc(&run.stdout);
    assert_eq!(doc["write"], true);
    let write_id = doc["items"][0]["id"].as_str().unwrap().to_owned();
    assert!(write_id.starts_with("core-"), "{write_id}");
    assert_eq!(doc["items"][0]["line"], 2);
    assert_eq!(
        doc["files"][0]["diff"],
        format!(
            "--- a/core/main.ts\n\
             +++ b/core/main.ts\n\
             @@ -1,3 +1,3 @@\n\
             \x20line one\n\
             -// TODO: first task\n\
             +// TODO({write_id}): first task\n\
             \x20line three\n"
        )
    );
    assert_eq!(
        repo.read("core/main.ts"),
        format!("line one\n// TODO({write_id}): first task\nline three\n")
    );
    assert_eq!(
        repo.read_item(&write_id),
        format!("{write_id}  first task\n")
    );

    // Nothing left: empty arrays in both fields, and the same in text.
    let run = repo.tonka(&["adopt", "--json", "--write"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "{\"schema\":1,\"write\":true,\"items\":[],\"files\":[]}\n"
    );
    assert_eq!(repo.tonka(&["adopt"]).stdout, "no plain TODOs found\n");
}

#[test]
fn adopt_rejects_bad_areas_paths_and_outside_targets() {
    let repo = Repo::git_init();
    let source = "// TODO: valid task\n";
    repo.write("src/a.ts", source);
    let outside = repo.path().parent().unwrap().join("outside.ts");
    std::fs::write(&outside, "// TODO: outside\n").unwrap();
    let outside = outside.to_str().unwrap().to_owned();

    let cases: [(&[&str], &str); 4] = [
        (
            &["adopt", "--area", "Bad", "--write"],
            "invalid area \"Bad\": use lowercase letters and digits, starting with a letter",
        ),
        (
            &["adopt", "missing.ts"],
            "path \"missing.ts\" does not exist",
        ),
        (
            &["adopt", "../outside.ts"],
            "path is outside the repository",
        ),
        (
            &["adopt", outside.as_str()],
            "path is outside the repository",
        ),
    ];

    for (args, message) in cases {
        let run = repo.tonka(args);
        assert_eq!(run.code, 2, "{args:?}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, format!("tonka: {message}\n"), "{args:?}");

        let mut json_args = args.to_vec();
        json_args.push("--json");
        let run = repo.tonka(&json_args);
        assert_eq!(run.code, 2, "{json_args:?}: {}", run.stderr);
        assert_eq!(run.stderr, format!("tonka: {message}\n"), "{json_args:?}");
        let doc = json_doc(&run.stdout);
        assert_eq!(doc.as_object().unwrap().len(), 2, "{json_args:?}");
        assert_eq!(doc["schema"], 1, "{json_args:?}");
        assert_eq!(doc["error"]["code"], "invalid_input", "{json_args:?}");
        assert_eq!(doc["error"]["message"], message, "{json_args:?}");
    }

    // A failed `--write` leaves the item files and every source untouched.
    assert_eq!(repo.read("src/a.ts"), source);
    assert!(repo.item_ids().is_empty());
    assert!(!repo.path().join("TONKA").exists());
}

#[test]
fn adopt_several_todos_in_one_file_and_on_one_line() {
    let repo = Repo::git_init();
    repo.write(
        "src/many.ts",
        "start\n\
         // TODO: first\n\
         // TODO: second TODO: third\n\
         // TODO: fourth\n\
         end\n",
    );

    let run = repo.tonka(&["adopt", "src/many.ts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let items = item_lines(&run.stdout);
    assert_eq!(items.len(), 4, "{}", run.stdout);
    assert_eq!(
        items
            .iter()
            .map(|(_, path, line, title)| (path.as_str(), *line, title.as_str()))
            .collect::<Vec<_>>(),
        [
            ("src/many.ts", 2, "first"),
            ("src/many.ts", 3, "second"),
            ("src/many.ts", 3, "third"),
            ("src/many.ts", 4, "fourth"),
        ]
    );
    let ids: Vec<&str> = items.iter().map(|(id, _, _, _)| id.as_str()).collect();
    assert_eq!(ids.len(), 4);
    assert_eq!(
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        4,
        "each plain TODO gets its own id: {ids:?}"
    );
    // Both anchors go on the shared line, in column order.
    assert!(
        run.stdout.contains(&format!(
            "+// TODO({}): second TODO({}): third\n",
            ids[1], ids[2]
        )),
        "{}",
        run.stdout
    );
    assert_snapshot!(hide_ids(&run.stdout));

    let run = repo.tonka(&["adopt", "src/many.ts", "--write"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    // A new run may pick different suffixes; the source must use this run's.
    let written = item_lines(&run.stdout);
    assert_eq!(written.len(), 4, "{}", run.stdout);
    let written_ids: Vec<&str> = written.iter().map(|(id, _, _, _)| id.as_str()).collect();
    assert_eq!(
        repo.read("src/many.ts"),
        format!(
            "start\n\
             // TODO({}): first\n\
             // TODO({}): second TODO({}): third\n\
             // TODO({}): fourth\n\
             end\n",
            written_ids[0], written_ids[1], written_ids[2], written_ids[3]
        )
    );
    for id in &written_ids {
        assert!(repo.has_item(id), "{id} has no item file");
    }
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

/// `.` is the folder the command runs in, not the whole repository. A run
/// from `web/` must not read or rewrite `api/`.
#[test]
fn adopt_dot_in_a_subfolder_leaves_the_other_folder_alone() {
    let repo = Repo::git_init();
    let api = "// TODO: rewrite the api\n";
    let web = "// TODO: rewrite the landing\n";
    repo.write("api/code.rs", api);
    repo.write("web/code.rs", web);
    let api_before = read_bytes(&repo, "api/code.rs");

    let dry = repo.tonka_in("web", &["adopt", "."]);
    assert_eq!(dry.code, 0, "{}", dry.stderr);
    assert_eq!(dry.stderr, "");
    let items = item_lines(&dry.stdout);
    assert_eq!(items.len(), 1, "{}", dry.stdout);
    let (id, path, line, title) = &items[0];
    assert!(id.starts_with("web-"), "{id}");
    assert_eq!(path, "web/code.rs");
    assert_eq!(*line, 1);
    assert_eq!(title, "rewrite the landing");
    // The dry run leaves both folders and the items directory untouched.
    assert_eq!(read_bytes(&repo, "web/code.rs"), web.as_bytes());
    assert_eq!(read_bytes(&repo, "api/code.rs"), api_before.as_slice());
    assert!(!repo.path().join("TONKA").exists());

    let write = repo.tonka_in("web", &["adopt", ".", "--write"]);
    assert_eq!(write.code, 0, "{}", write.stderr);
    assert_eq!(write.stderr, "");
    let written = item_lines(&write.stdout);
    assert_eq!(written.len(), 1, "{}", write.stdout);
    let id = &written[0].0;
    assert_eq!(
        repo.read("web/code.rs"),
        format!("// TODO({id}): rewrite the landing\n")
    );

    // Exactly one item, in the repository's items directory, and the other
    // folder keeps its bytes and its plain TODO.
    assert_eq!(repo.item_ids(), [id.as_str()]);
    assert_eq!(repo.read_item(id), format!("{id}  rewrite the landing\n"));
    assert_eq!(read_bytes(&repo, "api/code.rs"), api_before.as_slice());
    assert_eq!(repo.read("api/code.rs"), api);
    assert_eq!(repo.tonka(&["lint"]).code, 0);
}

/// Targets resolve from the folder the command runs in; the default stays the
/// repository root.
#[test]
fn adopt_resolves_targets_from_the_current_directory() {
    let repo = Repo::git_init();
    repo.write("api/code.rs", "// TODO: api\n");
    repo.write("docs/my plan.md", "<!-- TODO: plan -->\n");
    repo.write("web/code.rs", "// TODO: web\n");
    repo.write("web/src/app.ts", "// TODO: app\n");

    let adopt_from = |subdir: &str, args: &[&str]| -> Vec<String> {
        let run = repo.tonka_in(subdir, args);
        assert_eq!(run.code, 0, "{args:?}: {}", run.stderr);
        assert_eq!(run.stderr, "", "{args:?}");
        item_paths(&json_doc(&run.stdout))
    };
    let all = [
        "api/code.rs",
        "docs/my plan.md",
        "web/code.rs",
        "web/src/app.ts",
    ];

    // No target: the whole repository, wherever the command runs.
    assert_eq!(adopt_from("", &["adopt", "--json"]), all);
    assert_eq!(adopt_from("", &["adopt", ".", "--json"]), all);
    assert_eq!(adopt_from("web", &["adopt", "--json"]), all);

    // `.` and `./` are the current folder, at any depth.
    assert_eq!(
        adopt_from("web", &["adopt", ".", "--json"]),
        ["web/code.rs", "web/src/app.ts"]
    );
    assert_eq!(
        adopt_from("web", &["adopt", "./", "--json"]),
        ["web/code.rs", "web/src/app.ts"]
    );
    assert_eq!(
        adopt_from("web/src", &["adopt", ".", "--json"]),
        ["web/src/app.ts"]
    );

    // A relative path is relative to the current folder, spaces included.
    assert_eq!(
        adopt_from("web", &["adopt", "src", "--json"]),
        ["web/src/app.ts"]
    );
    assert_eq!(
        adopt_from("web", &["adopt", "../docs/my plan.md", "--json"]),
        ["docs/my plan.md"]
    );

    // An absolute path still works from a subfolder.
    let absolute = repo.path().join("api");
    let absolute = absolute.to_str().unwrap();
    assert_eq!(
        adopt_from("web", &["adopt", absolute, "--json"]),
        ["api/code.rs"]
    );

    // A missing target names the path relative to the root, and a target that
    // escapes the repository is refused.
    let missing = repo.tonka_in("web", &["adopt", "nope"]);
    assert_eq!(missing.code, 2, "{}", missing.stderr);
    assert_eq!(missing.stderr, "tonka: path \"web/nope\" does not exist\n");
    let escape = repo.tonka_in("web", &["adopt", "../../..", "--json"]);
    assert_eq!(escape.code, 2, "{}", escape.stderr);
    let doc = json_doc(&escape.stdout);
    assert_eq!(doc["error"]["code"], "invalid_input", "{doc}");
    assert_eq!(
        doc["error"]["message"], "path is outside the repository",
        "{doc}"
    );

    // Nothing was written by any of the above.
    assert!(repo.item_ids().is_empty());
    assert!(!repo.path().join("TONKA").exists());
}

/// The plan's case: an identifier called `TODO` is not a marker, and only the
/// comment line changes.
#[test]
fn adopt_only_touches_a_comment_and_leaves_code_alone() {
    let repo = Repo::git_init();
    let source = "const TODO = 1;\n// TODO: update auth\nconsole.log(TODO);\n";
    repo.write("src/auth.ts", source);
    let before = read_bytes(&repo, "src/auth.ts");

    let dry = repo.tonka(&["adopt", "src/auth.ts"]);
    assert_eq!(dry.code, 0, "{}", dry.stderr);
    assert_eq!(dry.stderr, "");
    let items = item_lines(&dry.stdout);
    assert_eq!(items.len(), 1, "{}", dry.stdout);
    let (_, path, line, title) = &items[0];
    assert_eq!(path, "src/auth.ts");
    assert_eq!(*line, 2);
    assert_eq!(title, "update auth");
    assert!(dry.stdout.contains("@@ -1,3 +1,3 @@"), "{}", dry.stdout);
    assert_eq!(read_bytes(&repo, "src/auth.ts"), before.as_slice());

    let write = repo.tonka(&["adopt", "src/auth.ts", "--write"]);
    assert_eq!(write.code, 0, "{}", write.stderr);
    let written = item_lines(&write.stdout);
    assert_eq!(written.len(), 1, "{}", write.stdout);
    let id = &written[0].0;
    assert_eq!(
        repo.read("src/auth.ts"),
        format!("const TODO = 1;\n// TODO({id}): update auth\nconsole.log(TODO);\n")
    );
}

/// Strings, templates and regexes are code; block comments and comments after
/// code are not.
#[test]
fn adopt_skips_strings_templates_and_regexes() {
    let repo = Repo::git_init();
    let source = "\
const a = \"TODO: inside a string\";
const b = `TODO: inside a template`;
const re = /TODO: inside a regex/ flags;
const div = a / b / c;
/* TODO: inside a block comment */
const c = 1; // TODO: inline first TODO: inline second
";
    repo.write("src/mixed.ts", source);
    let before = read_bytes(&repo, "src/mixed.ts");

    let run = repo.tonka(&["adopt", "src/mixed.ts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let rows: Vec<(u64, String)> = item_lines(&run.stdout)
        .into_iter()
        .map(|(_, _, line, title)| (line, title))
        .collect();
    assert_eq!(
        rows,
        [
            (5, "inside a block comment".to_owned()),
            (6, "inline first".to_owned()),
            (6, "inline second".to_owned()),
        ],
        "{}",
        run.stdout
    );

    // A dry run changes nothing, and the strings keep their text.
    assert_eq!(read_bytes(&repo, "src/mixed.ts"), before.as_slice());

    let write = repo.tonka(&["adopt", "src/mixed.ts", "--write"]);
    assert_eq!(write.code, 0, "{}", write.stderr);
    let ids: Vec<String> = item_lines(&write.stdout)
        .into_iter()
        .map(|row| row.0)
        .collect();
    assert_eq!(ids.len(), 3, "{}", write.stdout);
    assert_eq!(
        repo.read("src/mixed.ts"),
        format!(
            "const a = \"TODO: inside a string\";\n\
             const b = `TODO: inside a template`;\n\
             const re = /TODO: inside a regex/ flags;\n\
             const div = a / b / c;\n\
             /* TODO({}): inside a block comment */\n\
             const c = 1; // TODO({}): inline first TODO({}): inline second\n",
            ids[0], ids[1], ids[2]
        )
    );
}

/// Documentation is prose, not a work marker: Rust doc comments and Markdown
/// text stay as they are, while a real comment is adopted.
#[test]
fn adopt_leaves_documentation_alone() {
    let repo = Repo::git_init();
    repo.write(
        "src/lib.rs",
        "/// TODO: document the parser\n//! TODO: explain the module\n// TODO: real work\n",
    );
    repo.write(
        "NOTES.md",
        "TODO: buy milk\n\n```ts\n// TODO: example\n```\n\n<!-- TODO: html note -->\n",
    );

    let doc = json_doc(&repo.tonka(&["adopt", "--json"]).stdout);
    let rows: Vec<(&str, &str)> = doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["path"].as_str().unwrap(),
                item["title"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [("NOTES.md", "html note"), ("src/lib.rs", "real work")],
        "{doc}"
    );
}

/// A format `adopt` cannot read is skipped with one warning that names it, and
/// `--text` scans it anyway.
#[test]
fn adopt_skips_a_format_it_cannot_read() {
    let repo = Repo::git_init();
    repo.write("notes.txt", "TODO: rotate the keys\n");
    repo.write("src/app.ts", "// TODO: real work\n");

    let run = repo.tonka(&["adopt"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let items = item_lines(&run.stdout);
    assert_eq!(items.len(), 1, "{}", run.stdout);
    assert_eq!(items[0].3, "real work");
    assert_eq!(
        run.stderr,
        "tonka: warning: 1 file with plain TODOs in a format adopt does not read \
         was skipped: notes.txt; pass --text to scan them as text\n"
    );

    // JSON keeps one document on stdout; the warning stays on stderr.
    let json = repo.tonka(&["adopt", "--json"]);
    assert_eq!(json.code, 0, "{}", json.stderr);
    assert_eq!(json.stderr, run.stderr);
    assert_eq!(item_paths(&json_doc(&json.stdout)), ["src/app.ts"]);

    // `--text` reads the whole file as text and has nothing to warn about.
    let text = repo.tonka(&["adopt", "--text", "--json"]);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert_eq!(text.stderr, "");
    assert_eq!(
        item_paths(&json_doc(&text.stdout)),
        ["notes.txt", "src/app.ts"]
    );
}

/// `--text` keeps the broad search for the cases the comment rules skip.
#[test]
fn adopt_text_mode_matches_strings_and_documentation() {
    let repo = Repo::git_init();
    repo.write(
        "src/a.ts",
        "const a = \"TODO: in a string\";\n// TODO: in a comment\n",
    );
    repo.write("notes.md", "TODO: in prose\n");

    let doc = json_doc(&repo.tonka(&["adopt", "--text", "--json"]).stdout);
    let rows: Vec<(&str, &str)> = doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["path"].as_str().unwrap(),
                item["title"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("notes.md", "in prose"),
            ("src/a.ts", "in a string\";"),
            ("src/a.ts", "in a comment"),
        ],
        "{doc}"
    );
}

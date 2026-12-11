//! Scanner tests over a real file tree: line endings, encodings, ignore files,
//! binary files and things that look like anchors but aren't.

use std::fs;
use std::path::Path;

use tonka_core::scan::{scan, scan_paths};

fn write(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn found(root: &Path) -> Vec<String> {
    let result = scan(root);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    result
        .anchors
        .iter()
        .map(|a| {
            format!(
                "{}:{}:{} {} {} {}",
                a.path, a.line, a.column, a.kind, a.id, a.text
            )
        })
        .collect()
}

fn malformed(root: &Path) -> Vec<String> {
    let result = scan(root);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    result
        .malformed
        .iter()
        .map(|a| {
            format!(
                "{}:{}:{} {} {} {}",
                a.path, a.line, a.column, a.kind, a.id, a.text
            )
        })
        .collect()
}

#[test]
fn finds_anchors_in_any_text_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "src/a.ts",
        b"let x = 1;\n// TODO(auth-7f3k): validate challenge\n",
    );
    write(
        root,
        "src/b.py",
        b"x = 1\r\n# FIXME(auth-2m9q): crlf line\r\n",
    );
    write(
        root,
        "docs/plan.md",
        b"- HACK(docs-0000) first TODO(docs-1111): second\n",
    );
    write(root, "latin1.txt", b"caf\xe9 TODO(misc-abcd): accent\n");
    write(
        root,
        "utf8.ts",
        "café // TODO(auth-7777): accent\n".as_bytes(),
    );
    write(
        root,
        "sql/s.sql",
        b"/* TODO(db-zzzz): credentials table */\n",
    );
    write(root, "page.html", b"<!-- TODO(web-1234) -->\n");
    write(root, ".github/ci.yml", b"# TODO(ci-1234): cache\n");

    assert_eq!(
        found(root),
        [
            ".github/ci.yml:1:3 TODO ci-1234 cache",
            "docs/plan.md:1:3 HACK docs-0000 first",
            "docs/plan.md:1:25 TODO docs-1111 second",
            "latin1.txt:1:6 TODO misc-abcd accent",
            "page.html:1:6 TODO web-1234 ",
            "sql/s.sql:1:4 TODO db-zzzz credentials table",
            "src/a.ts:2:4 TODO auth-7f3k validate challenge",
            "src/b.py:2:3 FIXME auth-2m9q crlf line",
            "utf8.ts:1:9 TODO auth-7777 accent",
        ]
    );
}

#[test]
fn reads_utf16_files_with_a_bom() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = vec![0xff, 0xfe];
    for unit in "// TODO(win-1234): utf16\n".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    write(dir.path(), "a.cs", &bytes);
    assert_eq!(found(dir.path()), ["a.cs:1:4 TODO win-1234 utf16"]);
}

#[test]
fn skips_ignored_binary_and_items_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, ".gitignore", b"ignored/\n");
    write(root, ".ignore", b"fixtures/\n");
    write(root, "ignored/a.ts", b"// TODO(auth-0000)\n");
    write(root, "fixtures/b.ts", b"// TODO(auth-1111)\n");
    write(root, "binary.dat", b"TODO(bin-1234)\n\0\0\0");
    write(
        root,
        "TONKA/README",
        b"# tonka 2\n# TODO(auth-2222) in the README must be skipped\n",
    );
    write(
        root,
        "sub/TONKA/README",
        b"# tonka 2\n# TODO(auth-3333) in a nested README must be skipped\n",
    );
    write(
        root,
        "TONKA/auth-4444",
        b"auth-4444  mentions TODO(auth-4444)\n",
    );
    write(root, ".git/notes", b"TODO(git-1234)\n");
    assert_eq!(found(root), Vec::<String>::new());
}

#[test]
fn targeted_scan_reads_only_requested_files_and_respects_parent_ignores() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/.ignore", b"generated/\n");
    write(root, "src/generated/a.rs", b"// TODO(gen-0000)\n");
    write(root, "src/a.rs", b"// TODO(src-1111)\n");
    write(root, "src/b.rs", b"// TODO(src-2222)\n");
    write(root, "other/c.rs", b"// TODO(src-3333)\n");
    let result = scan_paths(root, &["src/a.rs".into(), "src/generated/a.rs".into()]);
    assert!(result.warnings.is_empty());
    assert_eq!(result.anchors.len(), 1);
    assert_eq!(result.anchors[0].path, "src/a.rs");
}

#[test]
fn separates_anchor_shaped_ids_with_one_bad_suffix_character() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "src/a.ts",
        b"// TODO(auth-7f3i): typo\n\
          // FIXME(auth-7f3l) strict\n\
          // HACK(auth-7f3U): uppercase\n\
          // TODO(auth-7f3k): valid\n",
    );
    assert_eq!(found(root), ["src/a.ts:4:4 TODO auth-7f3k valid"]);
    assert_eq!(
        malformed(root),
        [
            "src/a.ts:1:4 TODO auth-7f3i typo",
            "src/a.ts:2:4 FIXME auth-7f3l strict",
            "src/a.ts:3:4 HACK auth-7f3U uppercase",
        ]
    );
}

#[test]
fn malformed_anchor_scan_ignores_ambiguous_shapes() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "a.txt",
        b"TODO(auth-7f3ii) TODO(auth-7f3i_) TODO(auth-7f3i5) TODO(Auth-7f3i) \
          TODO(auth_7f3i) TODO (auth-7f3i) xTODO(auth-7f3i) todo(auth-7f3i) \
          TODO(auth-12345) TODO(auth-123) TODO(label)\n",
    );
    assert_eq!(found(dir.path()), Vec::<String>::new());
    assert_eq!(malformed(dir.path()), Vec::<String>::new());
}

#[test]
fn ignores_lookalikes() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "a.txt",
        b"TODO(Auth-1234) TODO(auth-123i) TODO(auth-12345) xTODO(auth-1234) \
          TODO (auth-1234) todo(auth-1234) TODO(auth-123) NOTE(auth-1234) TODO(1a-1234)\n",
    );
    assert_eq!(found(dir.path()), Vec::<String>::new());
}

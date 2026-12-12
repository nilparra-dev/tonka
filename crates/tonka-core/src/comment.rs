//! Which bytes of a source file are comments, literals or documentation.
//!
//! `adopt` rewrites a source file, so it only touches a `TODO` that sits in a
//! real comment. A `TODO` in a string, a regex or an identifier is code and is
//! left alone, and so is prose in a documentation comment or in Markdown.
//!
//! The rules are per language and deliberately conservative. A file in a
//! language this module does not know is skipped, and the caller reports how
//! many were skipped; `tonka adopt --text` keeps the older textual search.

use std::ops::Range;

/// What a span of bytes is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `//`, `#`, `/* */` or `<!-- -->`. Work markers are adopted here.
    Comment,
    /// A documentation comment: prose about the code, not a work marker.
    Doc,
    /// A string, template or regex literal.
    Literal,
}

/// A range of bytes with one kind.
#[derive(Clone, Debug)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: Kind,
}

impl Span {
    fn new(start: usize, end: usize, kind: Kind) -> Span {
        Span {
            range: start..end,
            kind,
        }
    }
}

/// The kind of span that covers `offset`, if any.
pub fn kind_at(spans: &[Span], offset: usize) -> Option<Kind> {
    let index = spans.partition_point(|span| span.range.start <= offset);
    let span = spans.get(index.checked_sub(1)?)?;
    (span.range.end > offset).then_some(span.kind)
}

/// A string, template or raw literal.
#[derive(Clone, Copy)]
struct Quote {
    open: &'static str,
    close: &'static str,
    /// A backslash escapes the next character.
    escapes: bool,
    /// The literal may contain a line break.
    multiline: bool,
}

/// How one language marks comments and literals.
pub struct Syntax {
    /// Line comment prefixes.
    line: &'static [&'static str],
    /// Block comment pairs.
    block: &'static [(&'static str, &'static str)],
    /// Line documentation prefixes: prose, never a work marker.
    doc_line: &'static [&'static str],
    /// Block documentation pairs.
    doc_block: &'static [(&'static str, &'static str)],
    /// Literal delimiters.
    strings: &'static [Quote],
    /// Rust raw strings, `r"..."` and `r#"..."#`.
    raw: bool,
    /// Regex literals after an operator, as in JavaScript.
    regex: bool,
    /// Block comments nest, as in Rust.
    nested: bool,
}

const DOUBLE: Quote = Quote {
    open: "\"",
    close: "\"",
    escapes: true,
    multiline: false,
};

const SINGLE: Quote = Quote {
    open: "'",
    close: "'",
    escapes: true,
    multiline: false,
};

const BACKTICK: Quote = Quote {
    open: "`",
    close: "`",
    escapes: true,
    multiline: true,
};

const TRIPLE_DOUBLE: Quote = Quote {
    open: "\"\"\"",
    close: "\"\"\"",
    escapes: true,
    multiline: true,
};

const TRIPLE_SINGLE: Quote = Quote {
    open: "'''",
    close: "'''",
    escapes: true,
    multiline: true,
};

const RUST: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/")],
    doc_line: &["///", "//!"],
    doc_block: &[("/**", "*/"), ("/*!", "*/")],
    strings: &[Quote {
        open: "\"",
        close: "\"",
        escapes: true,
        multiline: true,
    }],
    raw: true,
    regex: false,
    nested: true,
};

const C: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/")],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE],
    raw: false,
    regex: false,
    nested: false,
};

const GO: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/")],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE, BACKTICK],
    raw: false,
    regex: false,
    nested: false,
};

const JAVA: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/")],
    doc_line: &[],
    doc_block: &[("/**", "*/")],
    strings: &[DOUBLE, TRIPLE_DOUBLE],
    raw: false,
    regex: false,
    nested: false,
};

const JS: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/")],
    doc_line: &[],
    doc_block: &[("/**", "*/")],
    strings: &[DOUBLE, SINGLE, BACKTICK],
    raw: false,
    regex: true,
    nested: false,
};

const PHP: Syntax = Syntax {
    line: &["//", "#"],
    block: &[("/*", "*/")],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const PYTHON: Syntax = Syntax {
    line: &["#"],
    block: &[],
    doc_line: &[],
    doc_block: &[],
    strings: &[TRIPLE_DOUBLE, TRIPLE_SINGLE, DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const RUBY: Syntax = Syntax {
    line: &["#"],
    block: &[],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const SHELL: Syntax = Syntax {
    line: &["#"],
    block: &[],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const HASH: Syntax = Syntax {
    line: &["#"],
    block: &[],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const TOML: Syntax = Syntax {
    line: &["#"],
    block: &[],
    doc_line: &[],
    doc_block: &[],
    strings: &[TRIPLE_DOUBLE, TRIPLE_SINGLE, DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const SQL: Syntax = Syntax {
    line: &["--"],
    block: &[("/*", "*/")],
    doc_line: &[],
    doc_block: &[],
    strings: &[SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const LUA: Syntax = Syntax {
    line: &["--"],
    block: &[("--[[", "]]")],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const CSS: Syntax = Syntax {
    line: &[],
    block: &[("/*", "*/")],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const HTML: Syntax = Syntax {
    line: &[],
    block: &[("<!--", "-->")],
    doc_line: &[],
    doc_block: &[],
    strings: &[],
    raw: false,
    regex: false,
    nested: false,
};

const POWERSHELL: Syntax = Syntax {
    line: &["#"],
    block: &[("<#", "#>")],
    doc_line: &[],
    doc_block: &[],
    strings: &[DOUBLE, SINGLE],
    raw: false,
    regex: false,
    nested: false,
};

const MAKE: Syntax = Syntax {
    line: &["#"],
    block: &[],
    doc_line: &[],
    doc_block: &[],
    strings: &[],
    raw: false,
    regex: false,
    nested: false,
};

/// The language of a file path, by extension or by well-known name. `None`
/// means `adopt` does not know how to read its comments.
pub fn syntax_for(path: &str) -> Option<&'static Syntax> {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name {
        "Makefile" | "makefile" | "GNUmakefile" => return Some(&MAKE),
        "Dockerfile" | "Containerfile" => return Some(&HASH),
        _ => {}
    }
    let (stem, extension) = name.rsplit_once('.')?;
    if stem.is_empty() {
        // `.gitignore`, `.ignore` and friends have no extension.
        return matches!(
            extension,
            "gitignore" | "ignore" | "gitattributes" | "dockerignore" | "editorconfig"
        )
        .then_some(&HASH);
    }
    Some(match extension.to_ascii_lowercase().as_str() {
        "rs" => &RUST,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hxx" | "hpp" | "hh" | "m" | "mm" | "cs" | "kt"
        | "kts" | "scala" | "groovy" | "dart" | "swift" | "zig" | "tf" | "hcl" => &C,
        "go" => &GO,
        "java" => &JAVA,
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => &JS,
        "php" => &PHP,
        "py" | "pyi" => &PYTHON,
        "rb" | "rake" | "gemspec" | "ru" => &RUBY,
        "sh" | "bash" | "zsh" | "ksh" | "fish" => &SHELL,
        "yml" | "yaml" | "cfg" | "conf" | "ini" | "properties" | "env" => &HASH,
        "toml" => &TOML,
        "sql" => &SQL,
        "lua" => &LUA,
        "css" | "scss" | "less" => &CSS,
        "html" | "htm" | "xml" | "svg" | "vue" | "svelte" | "md" | "markdown" | "mdx" => &HTML,
        "ps1" | "psm1" => &POWERSHELL,
        "mk" => &MAKE,
        "ex" | "exs" => &HASH,
        _ => return None,
    })
}

/// Every comment, documentation comment and literal in `text`, in order.
pub fn spans(text: &str, syntax: &Syntax) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut index = 0;
    while index < text.len() {
        if let Some(end) = block_at(text, index, syntax.doc_block, syntax) {
            spans.push(Span::new(index, end, Kind::Doc));
            index = end;
            continue;
        }
        if let Some(end) = block_at(text, index, syntax.block, syntax) {
            spans.push(Span::new(index, end, Kind::Comment));
            index = end;
            continue;
        }
        if longest(syntax.doc_line, text, index).is_some() {
            let end = line_end(text, index);
            spans.push(Span::new(index, end, Kind::Doc));
            index = end;
            continue;
        }
        if longest(syntax.line, text, index).is_some() {
            let end = line_end(text, index);
            spans.push(Span::new(index, end, Kind::Comment));
            index = end;
            continue;
        }
        if syntax.raw
            && let Some(end) = raw_string_end(text, index)
        {
            spans.push(Span::new(index, end, Kind::Literal));
            index = end;
            continue;
        }
        if let Some(end) = string_end(text, index, syntax.strings) {
            spans.push(Span::new(index, end, Kind::Literal));
            index = end;
            continue;
        }
        if syntax.regex
            && let Some(end) = regex_end(text, index)
        {
            spans.push(Span::new(index, end, Kind::Literal));
            index = end;
            continue;
        }
        index += char_len(text, index);
    }
    spans
}

fn starts_at(text: &str, at: usize, prefix: &str) -> bool {
    at <= text.len() && text.as_bytes()[at..].starts_with(prefix.as_bytes())
}

/// The longest matching prefix, so `///` wins over `//`.
fn longest<'a>(candidates: &[&'a str], text: &str, at: usize) -> Option<&'a str> {
    candidates
        .iter()
        .copied()
        .filter(|prefix| starts_at(text, at, prefix))
        .max_by_key(|prefix| prefix.len())
}

fn char_len(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(1, char::len_utf8)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len(), |offset| at + offset)
}

/// The end of a block comment that opens at `at`, or `None` when no opener
/// matches. An unterminated block runs to the end of the file.
fn block_at(
    text: &str,
    at: usize,
    blocks: &[(&'static str, &'static str)],
    syntax: &Syntax,
) -> Option<usize> {
    let (open, close) = blocks
        .iter()
        .copied()
        .filter(|(open, _)| starts_at(text, at, open))
        .max_by_key(|(open, _)| open.len())?;
    // `/**/` is an empty block comment, not the start of a doc comment.
    if open == "/**" && starts_at(text, at, "/**/") {
        return block_at(text, at, syntax.block, syntax);
    }
    let mut depth = 1usize;
    let mut index = at + open.len();
    while index < text.len() {
        if syntax.nested && starts_at(text, index, open) {
            depth += 1;
            index += open.len();
            continue;
        }
        if starts_at(text, index, close) {
            depth -= 1;
            index += close.len();
            if depth == 0 {
                return Some(index);
            }
            continue;
        }
        index += char_len(text, index);
    }
    Some(text.len())
}

/// The end of the string that opens at `at`, or `None` when no quote matches
/// or the literal never closes before the end of the line.
fn string_end(text: &str, at: usize, strings: &[Quote]) -> Option<usize> {
    let quote = strings
        .iter()
        .filter(|quote| starts_at(text, at, quote.open))
        .max_by_key(|quote| quote.open.len())?;
    let mut index = at + quote.open.len();
    while index < text.len() {
        if starts_at(text, index, quote.close) {
            return Some(index + quote.close.len());
        }
        let ch = text[index..].chars().next()?;
        if ch == '\n' && !quote.multiline {
            return None;
        }
        index += ch.len_utf8();
        if quote.escapes && ch == '\\' {
            index += char_len(text, index);
        }
    }
    None
}

/// The end of a Rust raw string at `at`: `r"..."`, `br#"..."#` and friends.
fn raw_string_end(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if at > 0 && is_word_byte(bytes[at - 1]) {
        return None;
    }
    let mut index = at;
    if bytes.get(index) == Some(&b'b') {
        index += 1;
    }
    if bytes.get(index) != Some(&b'r') {
        return None;
    }
    index += 1;
    let mut hashes = 0;
    while bytes.get(index) == Some(&b'#') {
        hashes += 1;
        index += 1;
    }
    if bytes.get(index) != Some(&b'"') {
        return None;
    }
    index += 1;
    while let Some(offset) = text.get(index..)?.find('"') {
        let close = index + offset + 1 + hashes;
        if text
            .get(index + offset + 1..close)
            .is_some_and(|tail| tail.bytes().all(|byte| byte == b'#'))
        {
            return Some(close);
        }
        index += offset + 1;
    }
    None
}

/// The end of a JavaScript regex literal at `at`, or `None` when the slash is
/// a division or the literal never closes. Regex literals are guessed from the
/// token before them, which is what every other highlighter does.
fn regex_end(text: &str, at: usize) -> Option<usize> {
    if !starts_at(text, at, "/") || starts_at(text, at, "//") || starts_at(text, at, "/*") {
        return None;
    }
    if !regex_may_start(&text[..at]) {
        return None;
    }
    let mut index = at + 1;
    let mut in_class = false;
    while index < text.len() {
        let ch = text[index..].chars().next()?;
        match ch {
            '\\' => {
                index += 1;
                index += char_len(text, index);
                continue;
            }
            '\n' => return None,
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            '/' if !in_class => {
                index += 1;
                while index < text.len()
                    && text[index..]
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.is_alphanumeric())
                {
                    index += char_len(text, index);
                }
                return Some(index);
            }
            _ => {}
        }
        index += ch.len_utf8();
    }
    None
}

/// Whether the code before `at` allows a regex literal instead of a division.
fn regex_may_start(before: &str) -> bool {
    let trimmed = before.trim_end();
    let Some(last) = trimmed.chars().next_back() else {
        return true;
    };
    if is_word_char(last) {
        let word: String = trimmed
            .chars()
            .rev()
            .take_while(|ch| is_word_char(*ch))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return matches!(
            word.as_str(),
            "return"
                | "typeof"
                | "case"
                | "delete"
                | "void"
                | "instanceof"
                | "in"
                | "of"
                | "new"
                | "do"
                | "else"
                | "yield"
                | "await"
                | "throw"
        );
    }
    matches!(
        last,
        '(' | ','
            | '='
            | ':'
            | ';'
            | '['
            | '!'
            | '&'
            | '|'
            | '?'
            | '{'
            | '}'
            | '+'
            | '-'
            | '*'
            | '%'
            | '<'
            | '>'
            | '~'
            | '^'
    )
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adopted(text: &str, syntax: &Syntax, needle: &str) -> bool {
        let spans = spans(text, syntax);
        text.match_indices(needle)
            .all(|(offset, _)| kind_at(&spans, offset) == Some(Kind::Comment))
    }

    #[test]
    fn a_rust_literal_and_a_doc_comment_are_not_comments() {
        let text = "let a = \"TODO: in a string\";\n/// TODO: in a doc comment\n// TODO: real\n";
        let spans = spans(text, &RUST);
        let string = text.find("TODO").unwrap();
        let doc = text.find("///").unwrap() + 3;
        let real = text.find("TODO: real").unwrap();
        assert_eq!(kind_at(&spans, string), Some(Kind::Literal));
        assert_eq!(kind_at(&spans, doc), Some(Kind::Doc));
        assert_eq!(kind_at(&spans, real), Some(Kind::Comment));
    }

    #[test]
    fn a_rust_raw_string_holds_a_regex_pattern() {
        let text = "const P: &str = r\"\\b(TODO|FIXME)\";\n// TODO: adopt me\n";
        assert!(adopted(text, &RUST, "TODO: adopt me"));
        let pattern = text.find("TODO|FIXME").unwrap();
        assert_eq!(kind_at(&spans(text, &RUST), pattern), Some(Kind::Literal));
        let hashes = "let s = r#\"a \"quoted\" TODO: no\"#;\n";
        let inner = hashes.find("TODO").unwrap();
        assert_eq!(kind_at(&spans(hashes, &RUST), inner), Some(Kind::Literal));
    }

    #[test]
    fn rust_block_comments_nest_and_lifetimes_stay_code() {
        let text = "/* outer /* inner TODO: hidden */ still outer TODO: hidden */\n\
                    fn f<'a>(x: &'a str) {}\n// TODO: visible\n";
        let spans = spans(text, &RUST);
        assert_eq!(
            kind_at(&spans, text.find("TODO: hidden").unwrap()),
            Some(Kind::Comment)
        );
        assert_eq!(
            kind_at(&spans, text.find("TODO: visible").unwrap()),
            Some(Kind::Comment)
        );
        // A lifetime is not a character literal.
        let lifetime = text.find("'a").unwrap();
        assert_eq!(kind_at(&spans, lifetime), None);
    }

    #[test]
    fn javascript_skips_strings_templates_and_regexes() {
        let text = "const TODO = 1;\n\
                    const a = \"TODO: string\";\n\
                    const b = `TODO: ${TODO}`;\n\
                    const re = /TODO: regex/;\n\
                    const div = a / b / c;\n\
                    // TODO: real\n";
        let js = spans(text, &JS);
        for needle in ["TODO: string", "TODO: ${", "TODO: regex"] {
            assert_eq!(
                kind_at(&js, text.find(needle).unwrap()),
                Some(Kind::Literal),
                "{needle}"
            );
        }
        assert_eq!(
            kind_at(&js, text.find("TODO: real").unwrap()),
            Some(Kind::Comment)
        );
        // The identifier and the division are code, not comments.
        assert_eq!(kind_at(&js, text.find("const TODO").unwrap() + 6), None);
        assert_eq!(kind_at(&js, text.find("a / b").unwrap() + 4), None);
        // A regex may follow `return`, and may contain a slash and a class.
        let more = "return /a\\/b[/]TODO/;\n";
        assert_eq!(
            kind_at(&spans(more, &JS), more.find("TODO").unwrap()),
            Some(Kind::Literal)
        );
    }

    #[test]
    fn hash_languages_keep_shell_and_python_literals_apart() {
        let shell = "echo \"TODO: no\"\necho 'TODO: no'\n# TODO: yes\n";
        let shell_spans = spans(shell, &SHELL);
        assert_eq!(
            kind_at(&shell_spans, shell.find("TODO").unwrap()),
            Some(Kind::Literal)
        );
        assert_eq!(
            kind_at(&shell_spans, shell.rfind("TODO").unwrap()),
            Some(Kind::Comment)
        );

        let python = "x = '''\nTODO: docstring\n'''\n# TODO: yes\n";
        let python_spans = spans(python, &PYTHON);
        assert_eq!(
            kind_at(&python_spans, python.find("TODO").unwrap()),
            Some(Kind::Literal)
        );
        assert_eq!(
            kind_at(&python_spans, python.rfind("TODO").unwrap()),
            Some(Kind::Comment)
        );
    }

    #[test]
    fn markdown_prose_is_text_and_only_html_comments_count() {
        let text = "TODO: prose\n\n```ts\n// TODO: example\n```\n\n<!-- TODO: real -->\n";
        assert!(adopted(text, &HTML, "TODO: real"));
        assert!(!adopted(text, &HTML, "TODO: prose"));
        assert!(!adopted(text, &HTML, "TODO: example"));
    }

    #[test]
    fn an_unterminated_literal_does_not_swallow_the_next_line() {
        let text = "let a = \"never closed\n// TODO: still a comment\n";
        assert!(adopted(text, &C, "TODO: still a comment"));
    }

    #[test]
    fn a_block_comment_ends_and_leaves_the_rest_as_code() {
        let text = "/* TODO: adopt */ let x = 1; // TODO: adopt too\n";
        assert!(adopted(text, &C, "TODO: adopt"));
        assert!(adopted(text, &C, "TODO: adopt too"));
        let empty = "x = 1; /**/\n// TODO: after an empty block\n";
        assert!(adopted(empty, &JAVA, "TODO: after an empty block"));
    }

    #[test]
    fn unknown_files_have_no_syntax() {
        assert!(syntax_for("src/main.rs").is_some());
        assert!(syntax_for("docs/notes.md").is_some());
        assert!(syntax_for("Makefile").is_some());
        assert!(syntax_for(".gitignore").is_some());
        assert!(syntax_for("data/rows.csv").is_none());
        assert!(syntax_for("notes.txt").is_none());
        assert!(syntax_for("LICENSE").is_none());
    }

    #[test]
    fn spans_stay_inside_the_text_for_crlf_and_unicode() {
        let text = "// TODO: café 😀\r\nlet x = \"é\";\r\n";
        let spans = spans(text, &RUST);
        for span in &spans {
            assert!(span.range.end <= text.len());
            assert!(text.is_char_boundary(span.range.start));
            assert!(text.is_char_boundary(span.range.end));
        }
        assert!(adopted(text, &RUST, "TODO: café"));
    }
}

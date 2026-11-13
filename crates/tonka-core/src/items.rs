//! The items file, `TONKA`, at the repo root. See ADR-0004.
//!
//! ```text
//! # tonka 1
//! auth-7f3k  Passkey login  @nil  | Store WebAuthn credentials per user.
//! bill-2m9q  PDF invoices
//! ```
//!
//! One line per open item, sorted by ID. Lines that are not touched are kept
//! byte for byte, including their line endings, so parsing and printing gives
//! back the same text and edits produce minimal diffs.

use std::fmt;

use crate::id::Id;
use crate::{Error, Result};

pub const FILE_NAME: &str = "TONKA";
pub const VERSION: u32 = 1;
pub const HEADER: &str = "# tonka 1";

const HEADER_PREFIX: &str = "# tonka ";
const DESCRIPTION_SEPARATOR: &str = " | ";
const BOM: char = '\u{feff}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: Id,
    pub title: String,
    /// Owner names without the leading `@`.
    pub owners: Vec<String>,
    pub description: Option<String>,
}

impl Item {
    /// Builds an item from user input. Whitespace runs in the title and
    /// description collapse to one space so the line parses back the same way.
    pub fn new(id: Id, title: &str, owners: &[String], description: Option<&str>) -> Result<Item> {
        let title = collapse_whitespace(title);
        if title.is_empty() {
            return Err(Error::invalid("the title is empty"));
        }
        if title.contains(DESCRIPTION_SEPARATOR) {
            return Err(Error::invalid(format!(
                "the title can't contain {DESCRIPTION_SEPARATOR:?}, it separates the description"
            )));
        }
        let owners = owners
            .iter()
            .map(|owner| {
                let name = owner.strip_prefix('@').unwrap_or(owner);
                if is_owner(name) {
                    Ok(name.to_owned())
                } else {
                    Err(Error::invalid(format!(
                        "invalid owner {owner:?}: use letters, digits, '_', '.' or '-'"
                    )))
                }
            })
            .collect::<Result<Vec<_>>>()?;
        let description = description
            .map(collapse_whitespace)
            .filter(|d| !d.is_empty());
        Ok(Item {
            id,
            title,
            owners,
            description,
        })
    }

    /// The item as one line of the items file, without a line ending.
    pub fn to_line(&self) -> String {
        let mut line = format!("{}  {}", self.id, self.title);
        if !self.owners.is_empty() {
            line.push_str("  ");
            line.push_str(&self.owners_display());
        }
        if let Some(description) = &self.description {
            line.push(' ');
            line.push_str(DESCRIPTION_SEPARATOR);
            line.push_str(description);
        }
        line
    }

    /// Owners as written in the file: `@nil @ana`.
    pub fn owners_display(&self) -> String {
        self.owners
            .iter()
            .map(|o| format!("@{o}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Parses one item line, without its line ending.
pub fn parse_item_line(text: &str) -> std::result::Result<Item, String> {
    if text.starts_with(char::is_whitespace) {
        return Err("the line starts with whitespace".into());
    }
    if text.starts_with('#') {
        return Err("comments are not allowed".into());
    }
    let (left, description) = match text.split_once(DESCRIPTION_SEPARATOR) {
        Some((left, description)) => {
            let description = description.trim();
            (
                left.trim_end(),
                (!description.is_empty()).then(|| description.to_owned()),
            )
        }
        None => (text.trim_end(), None),
    };

    let id_end = left.find(char::is_whitespace).unwrap_or(left.len());
    let id_text = &left[..id_end];
    let id = Id::parse(id_text).ok_or_else(|| format!("invalid id {id_text:?}"))?;

    let rest = &left[id_end..];
    let title_and_owners = rest.trim_start();
    if title_and_owners.is_empty() {
        return Err(format!("{id} has no title"));
    }
    if rest.len() - title_and_owners.len() < 2 {
        return Err(format!("expected two spaces between {id} and the title"));
    }

    let (title, owners) = split_owners(title_and_owners);
    Ok(Item {
        id,
        title: title.to_owned(),
        owners,
        description,
    })
}

/// Splits `Passkey login  @nil @ana` into the title and owners. Owners are the
/// last segment after two or more spaces, and only if every token in it starts
/// with `@`. That keeps titles like `Email @mentions` intact.
fn split_owners(text: &str) -> (&str, Vec<String>) {
    let bytes = text.as_bytes();
    let is_blank = |b: u8| b == b' ' || b == b'\t';
    let mut last_gap = None;
    let mut i = 0;
    while i < bytes.len() {
        if is_blank(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_blank(bytes[i]) {
                i += 1;
            }
            if i - start >= 2 {
                last_gap = Some((start, i));
            }
        } else {
            i += 1;
        }
    }
    if let Some((start, end)) = last_gap {
        let tokens: Vec<&str> = text[end..].split_whitespace().collect();
        let all_owners = !tokens.is_empty()
            && tokens
                .iter()
                .all(|t| t.strip_prefix('@').is_some_and(is_owner));
        if all_owners {
            let owners = tokens.iter().map(|t| t[1..].to_owned()).collect();
            return (text[..start].trim_end(), owners);
        }
    }
    (text, Vec::new())
}

fn is_owner(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Header {
    /// `# tonka 1`
    Current,
    /// The first line is not a version header.
    Missing,
    /// A version header with a version this build doesn't read.
    Unsupported(String),
}

#[derive(Clone, Debug)]
enum Kind {
    Header,
    Item(Item),
    Blank,
    Invalid(String),
}

#[derive(Clone, Debug)]
struct Line {
    text: String,
    eol: &'static str,
    kind: Kind,
}

/// A parsed items file that remembers its exact text.
#[derive(Clone, Debug)]
pub struct ItemsFile {
    header: Header,
    bom: bool,
    lines: Vec<Line>,
}

impl ItemsFile {
    /// A new file with only the version header.
    pub fn empty() -> ItemsFile {
        ItemsFile {
            header: Header::Current,
            bom: false,
            lines: vec![Line {
                text: HEADER.to_owned(),
                eol: "\n",
                kind: Kind::Header,
            }],
        }
    }

    /// Parses the file. Never fails: lines that don't parse are kept and
    /// reported by `invalid_lines`, a bad header by `header`.
    pub fn parse(content: &str) -> ItemsFile {
        let (bom, content) = match content.strip_prefix(BOM) {
            Some(rest) => (true, rest),
            None => (false, content),
        };
        let mut header = Header::Missing;
        let mut lines = Vec::new();
        for (index, (text, eol)) in split_lines(content).into_iter().enumerate() {
            let kind = match text.trim_end().strip_prefix(HEADER_PREFIX) {
                Some(version) if index == 0 => {
                    let version = version.trim();
                    header = if version == VERSION.to_string() {
                        Header::Current
                    } else {
                        Header::Unsupported(version.to_owned())
                    };
                    Kind::Header
                }
                _ if text.trim().is_empty() => Kind::Blank,
                _ => match parse_item_line(text) {
                    Ok(item) => Kind::Item(item),
                    Err(reason) => Kind::Invalid(reason),
                },
            };
            lines.push(Line {
                text: text.to_owned(),
                eol,
                kind,
            });
        }
        ItemsFile { header, bom, lines }
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Items with their 1-based line numbers, in file order.
    pub fn items(&self) -> impl Iterator<Item = (usize, &Item)> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| match &line.kind {
                Kind::Item(item) => Some((i + 1, item)),
                _ => None,
            })
    }

    /// Lines that don't parse, with 1-based line numbers and the reason.
    pub fn invalid_lines(&self) -> impl Iterator<Item = (usize, &str)> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| match &line.kind {
                Kind::Invalid(reason) => Some((i + 1, reason.as_str())),
                _ => None,
            })
    }

    /// The first item with this ID.
    pub fn get(&self, id: &Id) -> Option<&Item> {
        self.items()
            .map(|(_, item)| item)
            .find(|item| &item.id == id)
    }

    /// Inserts an item before the first item with a greater ID, so a sorted
    /// file stays sorted. Other lines are not touched.
    pub fn insert(&mut self, item: Item) {
        let eol = self
            .lines
            .iter()
            .map(|l| l.eol)
            .find(|eol| !eol.is_empty())
            .unwrap_or("\n");
        let position = self
            .lines
            .iter()
            .position(|l| matches!(&l.kind, Kind::Item(other) if other.id > item.id))
            .unwrap_or_else(|| {
                self.lines
                    .iter()
                    .rposition(|l| !matches!(l.kind, Kind::Blank))
                    .map_or(0, |i| i + 1)
            });
        if let Some(previous) = position.checked_sub(1).map(|i| &mut self.lines[i])
            && previous.eol.is_empty()
        {
            previous.eol = eol;
        }
        self.lines.insert(
            position,
            Line {
                text: item.to_line(),
                eol,
                kind: Kind::Item(item),
            },
        );
    }

    /// Removes every line with this ID and returns the first removed item.
    pub fn remove(&mut self, id: &Id) -> Option<Item> {
        let mut removed = None;
        self.lines.retain(|line| match &line.kind {
            Kind::Item(item) if &item.id == id => {
                removed.get_or_insert_with(|| item.clone());
                false
            }
            _ => true,
        });
        removed
    }
}

impl fmt::Display for ItemsFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.bom {
            write!(f, "{BOM}")?;
        }
        for line in &self.lines {
            f.write_str(&line.text)?;
            f.write_str(line.eol)?;
        }
        Ok(())
    }
}

/// Splits text into lines and their endings (`"\n"`, `"\r\n"` or `""` for a
/// last line without one).
fn split_lines(content: &str) -> Vec<(&str, &'static str)> {
    let mut lines = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        match rest.find('\n') {
            Some(i) => {
                let (text, eol) = match rest[..i].strip_suffix('\r') {
                    Some(text) => (text, "\r\n"),
                    None => (&rest[..i], "\n"),
                };
                lines.push((text, eol));
                rest = &rest[i + 1..];
            }
            None => {
                lines.push((rest, ""));
                rest = "";
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Id {
        Id::parse(s).unwrap()
    }

    #[test]
    fn parses_full_line() {
        let item =
            parse_item_line("auth-7f3k  Passkey login  @nil @ana  | Store credentials | per user.")
                .unwrap();
        assert_eq!(item.id, id("auth-7f3k"));
        assert_eq!(item.title, "Passkey login");
        assert_eq!(item.owners, ["nil", "ana"]);
        assert_eq!(
            item.description.as_deref(),
            Some("Store credentials | per user.")
        );
    }

    #[test]
    fn parses_minimal_line() {
        let item = parse_item_line("bill-2m9q  PDF invoices").unwrap();
        assert_eq!(item.title, "PDF invoices");
        assert!(item.owners.is_empty());
        assert_eq!(item.description, None);
    }

    #[test]
    fn owner_needs_two_spaces() {
        let item = parse_item_line("mail-0000  Email @mentions").unwrap();
        assert_eq!(item.title, "Email @mentions");
        assert!(item.owners.is_empty());

        let item = parse_item_line("mail-0000  Email  @mentions").unwrap();
        assert_eq!(item.title, "Email");
        assert_eq!(item.owners, ["mentions"]);
    }

    #[test]
    fn rejects_bad_lines() {
        for (line, reason) in [
            ("auth-7f3k Passkey", "expected two spaces"),
            ("auth-7f3k", "has no title"),
            ("auth-7f3k   ", "has no title"),
            ("AUTH-7f3k  Passkey", "invalid id"),
            ("  auth-7f3k  Passkey", "starts with whitespace"),
            ("# note", "comments"),
        ] {
            let err = parse_item_line(line).unwrap_err();
            assert!(err.contains(reason), "{line:?}: {err}");
        }
    }

    #[test]
    fn item_line_round_trips() {
        let item = Item::new(
            id("auth-7f3k"),
            "  Passkey \t login ",
            &["@nil".into(), "ana".into()],
            Some("Store  credentials."),
        )
        .unwrap();
        let line = item.to_line();
        assert_eq!(
            line,
            "auth-7f3k  Passkey login  @nil @ana  | Store credentials."
        );
        assert_eq!(parse_item_line(&line).unwrap(), item);
    }

    #[test]
    fn item_new_validates() {
        assert!(Item::new(id("auth-7f3k"), "  ", &[], None).is_err());
        assert!(Item::new(id("auth-7f3k"), "a | b", &[], None).is_err());
        assert!(Item::new(id("auth-7f3k"), "a|b", &[], None).is_ok());
        assert!(Item::new(id("auth-7f3k"), "t", &["bad name".into()], None).is_err());
        let item = Item::new(id("auth-7f3k"), "t", &[], Some("  ")).unwrap();
        assert_eq!(item.description, None);
    }

    #[test]
    fn round_trips_any_text() {
        for text in [
            "",
            "# tonka 1\n",
            "# tonka 1\nauth-7f3k  Passkey login  @nil  | Desc.\nbill-2m9q  PDF invoices\n",
            "\u{feff}# tonka 1\r\nauth-7f3k  Passkey\r\n\r\nnot an item\r\nbill-2m9q  PDF",
            "auth-7f3k   three spaces  kept\n\n\n",
        ] {
            assert_eq!(ItemsFile::parse(text).to_string(), text);
        }
    }

    #[test]
    fn reads_header() {
        assert_eq!(ItemsFile::parse("# tonka 1\n").header(), &Header::Current);
        assert_eq!(
            ItemsFile::parse("# tonka 2\n").header(),
            &Header::Unsupported("2".into())
        );
        assert_eq!(ItemsFile::parse("").header(), &Header::Missing);
        let file = ItemsFile::parse("auth-7f3k  Passkey\n");
        assert_eq!(file.header(), &Header::Missing);
        assert_eq!(file.items().count(), 1);
    }

    #[test]
    fn reports_invalid_lines() {
        let file = ItemsFile::parse("# tonka 1\nauth-7f3k  ok\nbroken\n\n");
        let invalid: Vec<_> = file.invalid_lines().collect();
        assert_eq!(invalid, [(3, "invalid id \"broken\"")]);
        assert_eq!(file.items().map(|(n, _)| n).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn insert_keeps_order_and_other_lines() {
        let mut file = ItemsFile::parse("# tonka 1\nauth-7f3k  A   odd spacing\nbill-2m9q  B\n");
        file.insert(Item::new(id("auth-zzzz"), "C", &[], None).unwrap());
        file.insert(Item::new(id("api-0000"), "D", &[], None).unwrap());
        file.insert(Item::new(id("web-0000"), "E", &[], None).unwrap());
        assert_eq!(
            file.to_string(),
            "# tonka 1\napi-0000  D\nauth-7f3k  A   odd spacing\nauth-zzzz  C\nbill-2m9q  B\nweb-0000  E\n"
        );
    }

    #[test]
    fn insert_matches_line_endings() {
        let mut file = ItemsFile::parse("# tonka 1\r\nauth-7f3k  A");
        file.insert(Item::new(id("bill-0000"), "B", &[], None).unwrap());
        assert_eq!(
            file.to_string(),
            "# tonka 1\r\nauth-7f3k  A\r\nbill-0000  B\r\n"
        );
    }

    #[test]
    fn insert_before_trailing_blank_lines() {
        let mut file = ItemsFile::empty();
        file.insert(Item::new(id("auth-0000"), "A", &[], None).unwrap());
        assert_eq!(file.to_string(), "# tonka 1\nauth-0000  A\n");

        let mut file = ItemsFile::parse("# tonka 1\n\n");
        file.insert(Item::new(id("auth-0000"), "A", &[], None).unwrap());
        assert_eq!(file.to_string(), "# tonka 1\nauth-0000  A\n\n");
    }

    #[test]
    fn remove_deletes_the_line() {
        let mut file = ItemsFile::parse("# tonka 1\nauth-7f3k  A\nbill-2m9q  B\n");
        let removed = file.remove(&id("auth-7f3k")).unwrap();
        assert_eq!(removed.title, "A");
        assert_eq!(file.to_string(), "# tonka 1\nbill-2m9q  B\n");
        assert!(file.remove(&id("auth-7f3k")).is_none());
    }
}

//! The items directory, `TONKA/`, at the repo root. See ADR-0007.
//!
//! ```text
//! TONKA/
//!   README              # tonka 2
//!   auth-7f3k           Passkey login  @nil  | Store WebAuthn credentials per user.
//!   bill-2m9q           PDF invoices
//! ```
//!
//! One file per open item. The file name is the item ID. Deleting the file
//! closes the item; git keeps the history. Different items are different
//! paths, so two branches that add or close different items merge cleanly.

use std::collections::BTreeMap;
use std::fmt;

use crate::id::Id;
use crate::{Error, Result};

pub const FILE_NAME: &str = "TONKA";
pub const README_NAME: &str = "README";
pub const VERSION: u32 = 2;
pub const HEADER: &str = "# tonka 2";
pub const README_CONTENT: &str = "\
# tonka 2

One file per open item, named by its ID. Commit the item before closing it.
Remove its anchors, run `tonka done <id>`, then commit the deletion.
";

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
        // The spaces around the title can also turn a pipe into a separator.
        if title.split(' ').any(|word| word == "|") {
            return Err(Error::invalid(
                "the title can't contain a standalone '|', it separates the description",
            ));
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

    /// The item as one line, the content of its file, without a line ending.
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

    /// The exact bytes of the item's file: the line and one `\n`.
    pub fn file_bytes(&self) -> Vec<u8> {
        let mut bytes = self.to_line().into_bytes();
        bytes.push(b'\n');
        bytes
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

/// The ID named by a top-level `TONKA/<id>` path.
pub(crate) fn item_id_from_path(path: &str) -> Option<Id> {
    let (dir, file) = path.split_once('/')?;
    (dir == FILE_NAME).then(|| Id::parse(file)).flatten()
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

/// Parses the content of one item file. The file must contain exactly one
/// non-empty line; blank lines are tolerated for editors that add a trailing
/// newline, but two item lines are not.
pub fn parse_item_file(content: &str) -> std::result::Result<Item, String> {
    let content = content.strip_prefix(BOM).unwrap_or(content);
    let mut lines = content.lines().filter(|line| !line.trim().is_empty());
    let first = lines.next().ok_or("the item file is empty")?;
    if lines.next().is_some() {
        return Err("an item file must contain one line".into());
    }
    parse_item_line(first)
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
    /// `# tonka 2`
    Current,
    /// The first line is not a version header.
    Missing,
    /// A version header with a version this build doesn't read.
    Unsupported(String),
}

/// Reads the version from the first line of `TONKA/README`.
pub fn parse_header(content: &str) -> Header {
    let content = content.strip_prefix(BOM).unwrap_or(content);
    let first = content.lines().next().unwrap_or("");
    match first.trim_end().strip_prefix(HEADER_PREFIX) {
        Some(version) if version.trim() == VERSION.to_string() => Header::Current,
        Some(version) => Header::Unsupported(version.trim().to_owned()),
        None => Header::Missing,
    }
}

/// One item and the file it was read from. The file name is normally the ID;
/// lint reports the cases where it is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredItem {
    pub file: String,
    pub item: Item,
}

/// A file in `TONKA/` that could not be parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidFile {
    pub file: String,
    pub reason: String,
}

/// The items directory as loaded from disk. Kept in memory for one command.
#[derive(Clone, Debug)]
pub struct Items {
    header: Header,
    items: Vec<StoredItem>,
    invalid: Vec<InvalidFile>,
    /// HEAD text for locally deleted files. Never counted as open items.
    pub(crate) pending: BTreeMap<Id, Item>,
}

impl Items {
    /// An empty collection with the current header.
    pub fn empty() -> Items {
        Items {
            header: Header::Current,
            items: Vec::new(),
            invalid: Vec::new(),
            pending: BTreeMap::new(),
        }
    }

    /// Builds a collection from already parsed parts. Used by the workspace
    /// and by tests.
    pub fn from_parts(
        header: Header,
        mut items: Vec<StoredItem>,
        invalid: Vec<InvalidFile>,
    ) -> Items {
        items.sort_by(|a, b| a.item.id.cmp(&b.item.id));
        Items {
            header,
            items,
            invalid,
            pending: BTreeMap::new(),
        }
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Items with their file names, sorted by ID.
    pub fn items(&self) -> impl Iterator<Item = (&str, &Item)> {
        self.items
            .iter()
            .map(|stored| (stored.file.as_str(), &stored.item))
    }

    pub fn stored(&self) -> impl Iterator<Item = &StoredItem> {
        self.items.iter()
    }

    /// Files that don't parse, with their names and reasons.
    pub fn invalid_files(&self) -> impl Iterator<Item = (&str, &str)> {
        self.invalid
            .iter()
            .map(|invalid| (invalid.file.as_str(), invalid.reason.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.invalid.is_empty()
    }

    /// The first item with this ID.
    pub fn get(&self, id: &Id) -> Option<&Item> {
        self.get_stored(id).map(|stored| &stored.item)
    }

    pub fn get_stored(&self, id: &Id) -> Option<&StoredItem> {
        // Keep the first match even when lint will report a duplicate ID.
        let index = self.items.partition_point(|stored| &stored.item.id < id);
        self.items.get(index).filter(|stored| &stored.item.id == id)
    }

    pub fn contains(&self, id: &Id) -> bool {
        self.get(id).is_some()
    }

    /// Inserts an item, replacing one with the same ID. Used by tests and by
    /// callers that keep an in-memory snapshot.
    pub fn insert(&mut self, item: Item) {
        let stored = StoredItem {
            file: item.id.to_string(),
            item,
        };
        match self
            .items
            .binary_search_by(|other| other.item.id.cmp(&stored.item.id))
        {
            Ok(index) => self.items[index] = stored,
            Err(index) => self.items.insert(index, stored),
        }
    }

    /// Removes the item with this ID and returns it.
    pub fn remove(&mut self, id: &Id) -> Option<Item> {
        let index = self.items.iter().position(|stored| &stored.item.id == id)?;
        Some(self.items.remove(index).item)
    }
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_line())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Id {
        Id::parse(s).unwrap()
    }

    fn item(s: &str) -> Item {
        parse_item_line(s).unwrap()
    }

    #[test]
    fn generated_items_round_trip_through_editor_and_canonical_formats() {
        for key in ["auth-7f3k", "bill-2m9q"] {
            for gap in [" ", "\t  ", "\n", "\u{2003}"] {
                let title = format!("  café|茶{gap}@mention ");
                for owners in [vec![], vec!["@a.b".into(), "李_2-x".into()]] {
                    for (description, expected) in [
                        (None, None),
                        (Some("  "), None),
                        (Some("a\t |  b @user"), Some("a | b @user")),
                    ] {
                        let item = Item::new(id(key), &title, &owners, description).unwrap();
                        assert_eq!(item.title, "café|茶 @mention");
                        assert_eq!(item.owners.len(), owners.len());
                        if !owners.is_empty() {
                            assert_eq!(item.owners, ["a.b", "李_2-x"]);
                        }
                        assert_eq!(item.description.as_deref(), expected);
                        let line = item.to_line();
                        assert_eq!(parse_item_line(&line).unwrap(), item);
                        assert_eq!(item.file_bytes(), format!("{line}\n").as_bytes());
                        for file in [
                            line.clone(),
                            format!("{line}\n"),
                            format!("\u{feff}\r\n{line}\r\n\r\n"),
                        ] {
                            let parsed = parse_item_file(&file).unwrap();
                            assert_eq!(parsed, item);
                            assert_eq!(parsed.file_bytes(), item.file_bytes());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn generated_invalid_creations_leave_the_workspace_intact() {
        use crate::{fake::FakeGit, workspace::Workspace};
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::new(dir.path());
        let git = FakeGit::default();
        for initialized in [false, true] {
            if initialized {
                ws.init().unwrap();
                fs::write(ws.item_path(&id("auth-7f3k")), "auth-7f3k  Keep\r\n").unwrap();
            }
            let snapshot = || {
                if !ws.items_path().try_exists().unwrap() {
                    return None;
                }
                Some(
                    fs::read_dir(ws.items_path())
                        .unwrap()
                        .map(|entry| {
                            let path = entry.unwrap().path();
                            let bytes = fs::read(&path).unwrap();
                            (path, bytes)
                        })
                        .collect::<std::collections::BTreeMap<_, _>>(),
                )
            };
            let before = snapshot();
            for description in [None, Some("text | @name")] {
                for (area, title, owner) in [
                    ("bad area", "valid", "ana"),
                    ("auth", "\t\u{2003}", "ana"),
                    ("auth", "a\t|\nb", "ana"),
                    ("auth", "| start", "ana"),
                    ("auth", "end |", "ana"),
                    ("auth", "valid", "@"),
                    ("auth", "valid", "bad name"),
                    ("auth", "valid", "@@name"),
                ] {
                    let result = ws.create_item(
                        &git,
                        area,
                        title,
                        &["first".into(), owner.into()],
                        description,
                    );
                    assert!(
                        matches!(result, Err(Error::Invalid(_))),
                        "{area} {title:?} {owner}: {result:?}"
                    );
                    assert_eq!(snapshot(), before);
                }
            }
        }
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
    fn pipes_inside_words_preserve_all_item_fields() {
        for title in ["|test", "Fix|", "a|b", "a || b", "use @nil |flag"] {
            for owners in [vec![], vec!["nil".into(), "ana".into()]] {
                for description in [None, Some("before | after")] {
                    let item = Item::new(id("auth-7f3k"), title, &owners, description).unwrap();
                    assert_eq!(parse_item_line(&item.to_line()).unwrap(), item);
                }
            }
        }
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
    fn parses_item_files() {
        assert_eq!(
            parse_item_file("# not a header").unwrap_err(),
            "comments are not allowed"
        );
        assert_eq!(
            parse_item_file("auth-7f3k  Passkey\n").unwrap().title,
            "Passkey"
        );
        assert_eq!(
            parse_item_file("\u{feff}auth-7f3k  Passkey\r\n")
                .unwrap()
                .id,
            id("auth-7f3k")
        );
        assert_eq!(
            parse_item_file("\n\n").unwrap_err(),
            "the item file is empty"
        );
        assert_eq!(
            parse_item_file("auth-7f3k  One\nbill-2m9q  Two\n").unwrap_err(),
            "an item file must contain one line"
        );
    }

    #[test]
    fn reads_header() {
        assert_eq!(parse_header("# tonka 2\n"), Header::Current);
        assert_eq!(parse_header("# tonka 3\n"), Header::Unsupported("3".into()));
        assert_eq!(parse_header(""), Header::Missing);
        assert_eq!(parse_header("auth-7f3k  Passkey\n"), Header::Missing);
    }

    #[test]
    fn items_are_sorted_and_removable() {
        let mut items = Items::empty();
        items.insert(item("bill-2m9q  B"));
        items.insert(item("auth-7f3k  A"));
        items.insert(item("auth-zzzz  C"));
        let ids: Vec<_> = items.items().map(|(_, item)| item.id.to_string()).collect();
        assert_eq!(ids, ["auth-7f3k", "auth-zzzz", "bill-2m9q"]);
        assert_eq!(items.get(&id("auth-zzzz")).unwrap().title, "C");
        assert_eq!(items.remove(&id("auth-7f3k")).unwrap().title, "A");
        assert!(items.get(&id("auth-7f3k")).is_none());
        assert!(!items.is_empty());
    }

    #[test]
    fn keeps_invalid_files() {
        let items = Items::from_parts(
            Header::Missing,
            vec![StoredItem {
                file: "auth-7f3k".into(),
                item: item("auth-7f3k  A"),
            }],
            vec![InvalidFile {
                file: "broken".into(),
                reason: "invalid id".into(),
            }],
        );
        assert_eq!(items.header(), &Header::Missing);
        assert_eq!(items.items().count(), 1);
        assert_eq!(
            items.invalid_files().collect::<Vec<_>>(),
            [("broken", "invalid id")]
        );
    }
}

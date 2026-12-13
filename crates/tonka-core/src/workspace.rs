//! The repo `tonka` works on: where its root is, and how to read and change
//! the items directory there.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::git::{Git, ShellGit};
use crate::history::ItemsHistory;
use crate::id::{self, Id};
use crate::items::{
    FILE_NAME, Header, InvalidFile, Item, Items, README_CONTENT, README_NAME, StoredItem,
    item_id_from_path, parse_header, parse_item_file,
};
use crate::lint;
use crate::scan::{self, Anchor, Scan};
use crate::{Error, Result, atomic};

/// How many IDs to try when a concurrent writer creates the same item file.
const MAX_ATTEMPTS: usize = 100;

/// The line `tonka init` adds to `AGENTS.md`. It is also the marker that makes
/// the command idempotent.
const AGENTS_FILE: &str = "AGENTS.md";
const AGENTS_MARKER: &str = "This repository uses tonka.";
const AGENTS_SECTION: &str = "\
## Work tracking

This repository uses tonka. Load the `tonka` skill or run `tonka help agents` \
before creating, closing, or linking tracked work.
";

/// The result of `Workspace::init`.
#[derive(Clone, Debug)]
pub struct Init {
    pub items_path: PathBuf,
    pub agents_path: PathBuf,
    pub agents_changed: bool,
}

/// The result of `Workspace::close_item` and `Workspace::discard_item`.
#[derive(Clone, Debug)]
pub enum Closed {
    /// The item's file was deleted.
    Closed(Item),
    /// Nothing changed because these anchors still point to the item.
    AnchorsLeft(Vec<Anchor>),
    /// Nothing changed because the scan could not read some files. Closing
    /// without seeing every anchor could lose work.
    Warnings(Vec<String>),
    /// Nothing changed because HEAD does not record the item's current text.
    /// `modified` is true when HEAD has a different copy of the file.
    Uncommitted { modified: bool },
}

#[derive(Clone, Debug)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    pub fn new(root: impl Into<PathBuf>) -> Workspace {
        Workspace { root: root.into() }
    }

    /// The root is the top of the git working tree, otherwise the closest
    /// folder at or above `cwd` with an items directory, otherwise `cwd`.
    /// Inside a repo, `tonka` never looks above the repo root: a `TONKA/` in
    /// a parent folder belongs to another project.
    pub fn discover(cwd: &Path, git: &dyn Git) -> Result<Workspace> {
        if let Some(root) = git.toplevel()? {
            return Ok(Workspace::new(root));
        }
        if let Some(dir) = cwd.ancestors().find(|dir| dir.join(FILE_NAME).is_dir()) {
            return Ok(Workspace::new(dir));
        }
        Ok(Workspace::new(cwd))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn items_path(&self) -> PathBuf {
        self.root.join(FILE_NAME)
    }

    pub fn readme_path(&self) -> PathBuf {
        self.items_path().join(README_NAME)
    }

    pub fn item_path(&self, id: &Id) -> PathBuf {
        self.items_path().join(id.as_str())
    }

    /// Reads the items directory, or `None` if there isn't one. A missing
    /// `README` is reported as a missing header, not as a missing directory,
    /// so `lint` can point at the file that needs fixing.
    pub fn load_items(&self) -> Result<Option<Items>> {
        let dir = self.items_path();
        match fs::metadata(&dir) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                return Err(Error::invalid(format!(
                    "{FILE_NAME} is a file, but this version expects a {FILE_NAME}/ directory \
                     with one file per item. Migrate the items to {FILE_NAME}/<id> files first"
                )));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(Error::io(&dir, err)),
        }

        let mut entries = fs::read_dir(&dir)
            .map_err(|err| Error::io(&dir, err))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|err| Error::io(&dir, err))?;
        entries.sort_by_key(|entry| entry.file_name());

        let mut items = Vec::new();
        let mut invalid = Vec::new();
        for entry in entries {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.starts_with('.') || file.eq_ignore_ascii_case(README_NAME) {
                continue;
            }
            let file_type = entry
                .file_type()
                .map_err(|err| Error::io(entry.path(), err))?;
            if !file_type.is_file() {
                invalid.push(InvalidFile {
                    file,
                    reason: "not a regular file".into(),
                });
                continue;
            }
            let bytes = match fs::read(entry.path()) {
                Ok(bytes) => bytes,
                Err(err) => {
                    invalid.push(InvalidFile {
                        file,
                        reason: format!("cannot read the file: {err}"),
                    });
                    continue;
                }
            };
            let content = match String::from_utf8(bytes) {
                Ok(content) => content,
                Err(_) => {
                    invalid.push(InvalidFile {
                        file,
                        reason: "the file is not valid UTF-8".into(),
                    });
                    continue;
                }
            };
            match parse_item_file(&content) {
                Ok(item) => items.push(StoredItem { file, item }),
                Err(reason) => invalid.push(InvalidFile { file, reason }),
            }
        }

        let header = self.read_header()?.unwrap_or(Header::Missing);
        Ok(Some(Items::from_parts(header, items, invalid)))
    }

    pub(crate) fn read_header(&self) -> Result<Option<Header>> {
        let path = self.readme_path();
        match fs::read_to_string(&path) {
            Ok(content) => Ok(Some(parse_header(&content))),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(Error::io(path, err)),
        }
    }

    pub fn scan(&self) -> Scan {
        scan::scan(&self.root)
    }

    /// Scans only the given paths, relative to the root.
    pub fn scan_paths(&self, paths: &[String]) -> Scan {
        scan::scan_paths(&self.root, paths)
    }

    /// Creates `TONKA/` and adds the work-tracking section to `AGENTS.md`.
    /// Running it twice does not duplicate the section.
    pub fn init(&self) -> Result<Init> {
        self.ensure_items_dir()?;

        let agents_path = self.root.join(AGENTS_FILE);
        let (existing, exists) = match fs::read_to_string(&agents_path) {
            Ok(content) => (content, true),
            Err(err) if err.kind() == io::ErrorKind::NotFound => (String::new(), false),
            Err(err) => return Err(Error::io(&agents_path, err)),
        };
        let items_path = self.items_path();
        let changed = !existing.contains(AGENTS_MARKER);
        if changed {
            let mut content = existing.clone();
            if content.is_empty() {
                content.push_str("# Agent instructions\n\n");
            } else {
                if !content.ends_with('\n') {
                    content.push('\n');
                }
                content.push('\n');
            }
            content.push_str(AGENTS_SECTION);
            // Another tool may append to AGENTS.md at any time. Replace it only
            // while it still holds what was read, and never leave it half
            // written.
            let expected = exists.then_some(existing.as_bytes());
            match atomic::replace_if_unchanged(&agents_path, expected, content.as_bytes()) {
                Ok(()) => {}
                Err(atomic::ReplaceError::Changed) => {
                    return Err(Error::invalid(
                        "AGENTS.md changed while init was running, review it and retry",
                    ));
                }
                Err(atomic::ReplaceError::Io(err)) => {
                    return Err(Error::io(&agents_path, err));
                }
            }
        }
        Ok(Init {
            items_path,
            agents_path,
            agents_changed: changed,
        })
    }

    /// The area for an item created from `cwd`, derived from its path under
    /// the root. `None` at the root itself.
    pub fn area_for(&self, cwd: &Path) -> Option<String> {
        // Canonical paths on both sides, so short and long Windows names or
        // different drive letter casing still compare equal.
        let cwd = fs::canonicalize(cwd).ok()?;
        let root = fs::canonicalize(&self.root).ok()?;
        id::derive_area(cwd.strip_prefix(root).ok()?)
    }

    /// Creates an item with a fresh ID, writes it to `TONKA/<id>` (creating
    /// the directory and its README if needed) and returns it. The ID avoids
    /// every ID in the items directory, in anchors and in the history of the
    /// directory, so a closed item's ID is never reused.
    pub fn create_item(
        &self,
        git: &dyn Git,
        area: &str,
        title: &str,
        owners: &[String],
        description: Option<&str>,
    ) -> Result<Item> {
        if !id::is_area(area) {
            return Err(id::invalid_area(area));
        }
        let items = self.writable_items()?.unwrap_or_else(Items::empty);
        let mut taken: HashSet<String> = items
            .stored()
            .map(|stored| stored.item.id.to_string())
            .collect();
        taken.extend(self.scan().anchors.into_iter().map(|a| a.id.to_string()));
        taken.extend(
            ItemsHistory::read(git, None)?
                .ever_added()
                .into_iter()
                .map(|id| id.to_string()),
        );

        for _ in 0..MAX_ATTEMPTS {
            let id = Id::generate(area, |candidate| taken.contains(candidate))?;
            let item = Item::new(id, title, owners, description)?;
            self.ensure_items_dir()?;
            match self.write_new_item(&item) {
                Ok(()) => return Ok(item),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    // Another process created this file between the check and
                    // the write. Pick another ID and try again.
                    taken.insert(item.id.to_string());
                }
                Err(err) => return Err(Error::io(self.item_path(&item.id), err)),
            }
        }
        Err(Error::invalid(format!(
            "could not create a free item file after {MAX_ATTEMPTS} attempts"
        )))
    }

    /// Writes several new items in one call, creating `TONKA/` and its README
    /// if needed. The header is checked before the first write. If a write
    /// fails, the item files created by this call are removed and the error is
    /// returned.
    pub fn write_items(&self, items: &[Item]) -> Result<()> {
        // Load and validate the header before touching the directory.
        self.writable_items()?;
        self.ensure_items_dir()?;

        let mut created: Vec<(&Item, Vec<u8>)> = Vec::new();
        for item in items {
            let bytes = item.file_bytes();
            match self.write_new_item(item) {
                Ok(()) => created.push((item, bytes)),
                Err(err) => {
                    let mut problems = Vec::new();
                    for (item, bytes) in created {
                        let path = self.item_path(&item.id);
                        // Remove only a file that still holds this run's line.
                        match fs::read(&path) {
                            Ok(current) if current == bytes => {
                                if let Err(err) = fs::remove_file(&path) {
                                    problems.push(format!("{}: {err}", path.display()));
                                }
                            }
                            Ok(_) => problems.push(format!(
                                "kept {}: it changed after tonka wrote it",
                                path.display()
                            )),
                            Err(err) => problems.push(format!("{}: {err}", path.display())),
                        }
                    }
                    if problems.is_empty() {
                        return Err(Error::io(self.item_path(&item.id), err));
                    }
                    return Err(Error::invalid(format!(
                        "could not write {}: {err}; could not remove the items created in \
                         this call: {}",
                        self.item_path(&item.id).display(),
                        problems.join(", ")
                    )));
                }
            }
        }
        Ok(())
    }

    /// Restores a committed closure without replacing a local file.
    pub fn reopen_item(&self, git: &dyn Git, id: &Id) -> Result<Item> {
        if git.toplevel()?.is_none() {
            return Err(Error::invalid("reopen requires a Git repository"));
        }
        if self
            .writable_items()?
            .is_some_and(|items| items.contains(id))
        {
            return Err(Error::invalid(format!("{id} is already open")));
        }
        let path = self.item_path(id);
        match fs::symlink_metadata(&path) {
            Ok(_) => return Err(Error::invalid(format!("{FILE_NAME}/{id} already exists"))),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(Error::io(&path, err)),
        }
        let file = format!("{FILE_NAME}/{id}");
        if git.show_file_bytes("HEAD", &file)?.is_some() {
            return Err(Error::invalid(format!(
                "{id} has a pending deletion, restore {file} with git"
            )));
        }
        let item = ItemsHistory::read_item(git, id)?
            .reopen_candidate(git, id)?
            .ok_or_else(|| Error::invalid(format!("no recorded closure for {id}")))?;
        self.ensure_items_dir()?;
        self.write_new_item(&item)
            .map_err(|err| Error::io(&path, err))?;
        Ok(item)
    }

    /// Omitted fields keep their parsed values. Empty owners or description
    /// clear the corresponding field.
    pub fn edit_item(
        &self,
        id: &Id,
        title: Option<&str>,
        owners: Option<&[String]>,
        description: Option<&str>,
    ) -> Result<Item> {
        if title.is_none() && owners.is_none() && description.is_none() {
            return Err(Error::invalid(
                "specify a title, owners or description to edit",
            ));
        }
        let (_, original) = self.open_item(id, "editing")?;
        let mut edited = Item::new(
            id.clone(),
            title.unwrap_or(&original.title),
            owners.unwrap_or(&original.owners),
            description,
        )?;
        // Item::new normalizes user input, including repeated spaces.
        if title.is_none() {
            edited.title.clone_from(&original.title);
        }
        if description.is_none() {
            edited.description.clone_from(&original.description);
        }
        if parse_item_file(&edited.to_line()).as_ref() != Ok(&edited) {
            return Err(Error::invalid(
                "the edited title is ambiguous, specify a new title",
            ));
        }

        let _guard = self.lock_item(id)?;
        let path = self.item_path(id);
        let changed = || {
            Error::invalid(format!(
                "{FILE_NAME}/{id} changed during editing, review the file and retry"
            ))
        };
        let current = fs::read_to_string(&path).map_err(|err| Error::io(&path, err))?;
        if parse_item_file(&current).as_ref() != Ok(&original) {
            return Err(changed());
        }
        atomic::replace_if_unchanged(&path, Some(current.as_bytes()), &edited.file_bytes())
            .map_err(|err| match err {
                atomic::ReplaceError::Changed => changed(),
                atomic::ReplaceError::Io(err) => Error::io(&path, err),
            })?;
        Ok(edited)
    }

    // Both edit and done check the item again under this lock. Otherwise one
    // process could delete the file while the other was replacing it.
    fn lock_item(&self, id: &Id) -> Result<tempfile::NamedTempFile> {
        let dir = self.items_path();
        if !fs::symlink_metadata(&dir)
            .map_err(|err| Error::io(&dir, err))?
            .is_dir()
        {
            return Err(Error::invalid(format!(
                "{FILE_NAME} must be a regular directory"
            )));
        }
        let lock = format!(".{id}.edit.lock");
        tempfile::Builder::new()
            .prefix(&lock)
            .rand_bytes(0)
            .tempfile_in(&dir)
            .map_err(|err| match err.kind() {
                io::ErrorKind::AlreadyExists => Error::invalid(format!(
                    "{id} is locked, remove {FILE_NAME}/{lock} only if no edit or done is running"
                )),
                _ => Error::io(dir.join(&lock), err),
            })
    }

    /// Deletes an open item's file. Refuses while anchors still point to it,
    /// when the scan could not read every file, and when HEAD does not record
    /// the item's current text. The last guard keeps a title or description
    /// that was never committed from disappearing with the file.
    pub fn close_item(&self, id: &Id) -> Result<Closed> {
        self.close_item_with(&ShellGit::new(self.root()), id, false)
    }

    /// Closes an item even when HEAD does not record its current title or
    /// description. Live anchors, a file whose name disagrees with its ID,
    /// duplicate files and scan warnings still refuse: this only gives up
    /// item text that git cannot restore.
    pub fn discard_item(&self, id: &Id) -> Result<Closed> {
        self.close_item_with(&ShellGit::new(self.root()), id, true)
    }

    fn open_item(&self, id: &Id, action: &str) -> Result<(Items, Item)> {
        let items = self
            .writable_items()?
            .ok_or_else(|| Error::invalid(format!("{id} is not open in {FILE_NAME}")))?;
        let Some(stored) = items.get_stored(id) else {
            return Err(missing_item(&items, id, action));
        };
        let duplicates = items
            .stored()
            .filter(|stored| &stored.item.id == id)
            .count();
        if duplicates > 1 {
            return Err(Error::invalid(format!(
                "{id} appears in more than one file, run tonka lint and remove the duplicates"
            )));
        }
        let file = &stored.file;
        let item = stored.item.clone();
        if file != id.as_str() {
            return Err(Error::invalid(format!(
                "{id} is stored in {FILE_NAME}/{file}, but an item's file name must be its ID; \
                 rename it before {action}"
            )));
        }

        Ok((items, item))
    }

    fn close_item_with(&self, git: &dyn Git, id: &Id, discard: bool) -> Result<Closed> {
        let (items, item) = self.open_item(id, "closing")?;
        // Anchors and scan warnings come first: they explain what still ties
        // the item to the code, even when its file also has unsaved text.
        let scan = self.scan();
        if !scan.warnings.is_empty() {
            return Ok(Closed::Warnings(scan.warnings));
        }
        let anchors: Vec<Anchor> = scan
            .anchors
            .into_iter()
            .filter(|anchor| &anchor.id == id)
            .collect();
        if !anchors.is_empty() {
            return Ok(Closed::AnchorsLeft(anchors));
        }

        // A malformed anchor whose only plausible open item is this one is
        // almost certainly meant for it. Closing would leave the code
        // pointing nowhere, so even `--discard` cannot bypass this.
        if let Some(typo) = scan
            .malformed
            .iter()
            .find(|anchor| lint::suspected_typo(anchor, &items) == Some(id))
        {
            return Err(Error::invalid(format!(
                "cannot close {id}: {}:{}:{} has {}({}), which looks like a typo of {id}; \
                 write {}({id}) before closing",
                typo.path, typo.line, typo.column, typo.kind, typo.id, typo.kind
            )));
        }

        if !discard {
            match git.show_file("HEAD", &format!("{FILE_NAME}/{id}"))? {
                None => return Ok(Closed::Uncommitted { modified: false }),
                Some(committed) if parse_item_file(&committed).as_ref() != Ok(&item) => {
                    return Ok(Closed::Uncommitted { modified: true });
                }
                Some(_) => {}
            }
        }

        // A scan can take seconds. Don't discard an edit made during the scan,
        // even if the caller agreed to discard the original text.
        let _guard = self.lock_item(id)?;
        let path = self.item_path(id);
        let current = fs::read_to_string(&path).map_err(|err| Error::io(&path, err))?;
        if parse_item_file(&current).as_ref() != Ok(&item) {
            return Err(Error::invalid(format!(
                "{FILE_NAME}/{id} changed during the scan, review the file and retry"
            )));
        }
        fs::remove_file(&path).map_err(|err| Error::io(&path, err))?;
        Ok(Closed::Closed(item))
    }

    /// Creates `TONKA/` and its README when they don't exist. Refuses to turn
    /// a legacy `TONKA` file into a directory by accident.
    fn ensure_items_dir(&self) -> Result<()> {
        let dir = self.items_path();
        match fs::symlink_metadata(&dir) {
            Ok(metadata) if !metadata.is_dir() => {
                return Err(Error::invalid(format!(
                    "{FILE_NAME} is a file, but this version expects a {FILE_NAME}/ directory \
                     with one file per item. Migrate the items to {FILE_NAME}/<id> files first"
                )));
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(&dir).map_err(|err| Error::io(&dir, err))?;
            }
            Err(err) => return Err(Error::io(&dir, err)),
        }

        if let Some(header) = self.read_header()? {
            return check_writable_header(&header);
        }
        let readme = self.readme_path();
        match atomic::create_new(&readme, README_CONTENT.as_bytes()) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                // Another writer created the README first.
                check_writable_header(&self.read_header()?.unwrap_or(Header::Missing))
            }
            Err(err) => Err(Error::io(&readme, err)),
        }
    }

    /// Loads the items and checks that the header is one this build can
    /// change. A missing or unknown version is refused before any write.
    fn writable_items(&self) -> Result<Option<Items>> {
        let Some(items) = self.load_items()? else {
            return Ok(None);
        };
        if items.is_empty() && items.header() == &Header::Missing {
            // Only a missing file can be initialized. Defer creation until
            // the new item has passed validation.
            if let Some(header) = self.read_header()? {
                check_writable_header(&header)?;
            }
        } else {
            check_writable_header(items.header())?;
        }
        Ok(Some(items))
    }

    /// Include the committed text of pending deletions for read-only queries.
    /// One path-limited diff covers both the index and the working tree.
    pub fn query_items(&self, git: &dyn Git) -> Result<Option<Items>> {
        let mut items = self.load_items()?;
        let diff = git.deleted_diff(FILE_NAME)?;
        let mut deleted = BTreeMap::<Id, String>::new();
        for line in crate::changes::removed_lines(&diff) {
            if let Some(id) = item_id_from_path(&line.path) {
                let text = deleted.entry(id).or_default();
                text.push_str(&line.text);
                text.push('\n');
            }
        }
        for (id, text) in deleted {
            // A staged deletion may have an untracked replacement.
            if !self.item_path(&id).exists()
                && let Ok(item) = parse_item_file(&text)
                && item.id == id
            {
                items
                    .get_or_insert_with(Items::empty)
                    .pending
                    .insert(id, item);
            }
        }
        Ok(items)
    }

    /// Writes a new item file, failing if the file already exists. The
    /// temporary file is unique, so two `tonka new` runs in one worktree
    /// don't write over each other.
    fn write_new_item(&self, item: &Item) -> io::Result<()> {
        atomic::create_new(&self.item_path(&item.id), &item.file_bytes())
    }
}

fn check_writable_header(header: &Header) -> Result<()> {
    match header {
        Header::Current => Ok(()),
        Header::Missing => Err(Error::invalid(format!(
            "{FILE_NAME}/{README_NAME} has no version header, add \"{}\" as its first line",
            crate::items::HEADER
        ))),
        Header::Unsupported(version) => Err(Error::invalid(format!(
            "{FILE_NAME} uses format version {version}, which this tonka can't write"
        ))),
    }
}

/// The error for an ID that is not in any stored item. When `TONKA/<id>` is a
/// real file, say whether it holds another ID or does not parse, so the fix is
/// obvious instead of "not open".
fn missing_item(items: &Items, id: &Id, action: &str) -> Error {
    if let Some(stored) = items.stored().find(|stored| stored.file == id.as_str()) {
        return Error::invalid(format!(
            "{FILE_NAME}/{} contains {}, not {id}; fix the item ID or rename the file before {action}",
            stored.file, stored.item.id
        ));
    }
    if let Some((_, reason)) = items.invalid_files().find(|(file, _)| *file == id.as_str()) {
        return Error::invalid(format!(
            "{FILE_NAME}/{id} is not a valid item file: {reason}. Run tonka lint and fix it first"
        ));
    }
    Error::invalid(format!("{id} is not open in {FILE_NAME}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::parse_item_line;

    fn item(line: &str) -> Item {
        parse_item_line(line).unwrap()
    }

    fn entries(workspace: &Workspace) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(workspace.items_path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn writes_items_and_the_readme() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Workspace::new(dir.path());
        let items = [
            item("auth-7f3k  Passkey login"),
            item("bill-2m9q  PDF invoices"),
        ];

        workspace.write_items(&items).unwrap();

        assert!(workspace.readme_path().is_file());
        assert_eq!(entries(&workspace), ["README", "auth-7f3k", "bill-2m9q"]);
        assert_eq!(
            fs::read_to_string(workspace.item_path(&items[0].id)).unwrap(),
            "auth-7f3k  Passkey login\n"
        );
        assert_eq!(
            fs::read_to_string(workspace.item_path(&items[1].id)).unwrap(),
            "bill-2m9q  PDF invoices\n"
        );
    }

    #[test]
    fn a_failed_write_removes_the_items_it_created() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Workspace::new(dir.path());
        let existing = item("bill-2m9q  PDF invoices");
        fs::create_dir_all(workspace.items_path()).unwrap();
        fs::write(workspace.readme_path(), "# tonka 2\n").unwrap();
        fs::write(workspace.item_path(&existing.id), format!("{existing}\n")).unwrap();

        let new = item("auth-7f3k  Passkey login");
        let err = workspace
            .write_items(&[new.clone(), existing.clone()])
            .unwrap_err();

        assert!(matches!(
            err,
            Error::Io {
                source: ref io_err,
                ..
            } if io_err.kind() == io::ErrorKind::AlreadyExists
        ));
        assert!(!workspace.item_path(&new.id).exists());
        assert_eq!(
            fs::read_to_string(workspace.item_path(&existing.id)).unwrap(),
            "bill-2m9q  PDF invoices\n"
        );
        assert_eq!(entries(&workspace), ["README", "bill-2m9q"]);
    }

    #[test]
    fn refuses_a_bad_header_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Workspace::new(dir.path());
        fs::create_dir_all(workspace.items_path()).unwrap();
        fs::write(workspace.readme_path(), "# tonka 99\n").unwrap();

        let item = item("auth-7f3k  Passkey login");
        let err = workspace
            .write_items(std::slice::from_ref(&item))
            .unwrap_err();

        assert!(err.to_string().contains("format version 99"), "{err}");
        assert!(!workspace.item_path(&item.id).exists());
    }
}

//! The repo `tonka` works on: where its root is and how to read and change
//! the items file there.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::git::Git;
use crate::history::ItemsHistory;
use crate::id::{self, Id};
use crate::items::{FILE_NAME, HEADER, Header, Item, ItemsFile};
use crate::scan::{self, Anchor, Scan};
use crate::{Error, Result};

/// The result of `Workspace::close_item`.
#[derive(Clone, Debug)]
pub enum Closed {
    /// The item's line was deleted.
    Closed(Item),
    /// Nothing changed because these anchors still point to the item.
    AnchorsLeft(Vec<Anchor>),
}

#[derive(Clone, Debug)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    pub fn new(root: impl Into<PathBuf>) -> Workspace {
        Workspace { root: root.into() }
    }

    /// The root is the closest folder at or above `cwd` with an items file,
    /// otherwise the top of the git working tree, otherwise `cwd`.
    pub fn discover(cwd: &Path, git: &dyn Git) -> Result<Workspace> {
        if let Some(dir) = cwd.ancestors().find(|dir| dir.join(FILE_NAME).is_file()) {
            return Ok(Workspace::new(dir));
        }
        Ok(Workspace::new(
            git.toplevel()?.unwrap_or_else(|| cwd.to_owned()),
        ))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn items_path(&self) -> PathBuf {
        self.root.join(FILE_NAME)
    }

    /// Reads the items file, or `None` if there isn't one.
    pub fn load_items(&self) -> Result<Option<ItemsFile>> {
        let path = self.items_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(Error::io(path, err)),
        };
        let content = String::from_utf8(bytes)
            .map_err(|_| Error::invalid(format!("{FILE_NAME} is not valid UTF-8")))?;
        Ok(Some(ItemsFile::parse(&content)))
    }

    pub fn scan(&self) -> Scan {
        scan::scan(&self.root)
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

    /// Creates an item with a fresh ID, writes it to the items file (creating
    /// the file if needed) and returns it. The ID avoids every ID in the items
    /// file, in anchors and in the history of the items file, so a closed
    /// item's ID is never reused.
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
        let mut file = self.load_items_for_write()?;
        let mut taken: HashSet<String> =
            file.items().map(|(_, item)| item.id.to_string()).collect();
        taken.extend(self.scan().anchors.into_iter().map(|a| a.id.to_string()));
        taken.extend(
            ItemsHistory::read(git, None)?
                .ever_added()
                .into_iter()
                .map(|id| id.to_string()),
        );

        let id = Id::generate(area, |candidate| taken.contains(candidate))?;
        let item = Item::new(id, title, owners, description)?;
        file.insert(item.clone());
        self.write_items(&file)?;
        Ok(item)
    }

    /// Deletes an open item from the items file. Refuses while anchors still
    /// point to it and returns them instead, so nothing is closed with work
    /// left in the code.
    pub fn close_item(&self, id: &Id) -> Result<Closed> {
        let mut file = self.load_items_for_write()?;
        if file.get(id).is_none() {
            return Err(Error::invalid(format!("{id} is not open in {FILE_NAME}")));
        }
        let anchors: Vec<Anchor> = self
            .scan()
            .anchors
            .into_iter()
            .filter(|a| &a.id == id)
            .collect();
        if !anchors.is_empty() {
            return Ok(Closed::AnchorsLeft(anchors));
        }
        let item = file.remove(id).expect("the item was found above");
        self.write_items(&file)?;
        Ok(Closed::Closed(item))
    }

    /// Loads the items file for a change. A missing or blank file starts
    /// empty. A file with a bad header is refused, so we never write a format
    /// we don't understand.
    fn load_items_for_write(&self) -> Result<ItemsFile> {
        let file = match self.load_items()? {
            None => return Ok(ItemsFile::empty()),
            Some(file)
                if file.items().next().is_none()
                    && file.invalid_lines().next().is_none()
                    && *file.header() == Header::Missing =>
            {
                return Ok(ItemsFile::empty());
            }
            Some(file) => file,
        };
        match file.header() {
            Header::Current => Ok(file),
            Header::Missing => Err(Error::invalid(format!(
                "{FILE_NAME} has no version header, add \"{HEADER}\" as its first line"
            ))),
            Header::Unsupported(version) => Err(Error::invalid(format!(
                "{FILE_NAME} uses format version {version}, which this tonka can't write"
            ))),
        }
    }

    /// Writes the items file through a temporary file and a rename, so a
    /// crash never leaves it half written.
    fn write_items(&self, file: &ItemsFile) -> Result<()> {
        let path = self.items_path();
        let tmp = self.root.join(format!(".{FILE_NAME}.tmp"));
        fs::write(&tmp, file.to_string()).map_err(|err| Error::io(&tmp, err))?;
        fs::rename(&tmp, &path).map_err(|err| {
            let _ = fs::remove_file(&tmp);
            Error::io(&path, err)
        })
    }
}

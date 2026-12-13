//! The `commit-msg` hook that adds a `Work:` trailer from the branch name, so
//! a branch called `auth-7f3k-passkeys` gets `Work: auth-7f3k` without anyone
//! typing it. See ADR-0005.

use std::fs;
use std::path::{Path, PathBuf};

use crate::git::Git;
use crate::id::{Id, SUFFIX_LEN};
use crate::items::FILE_NAME;
use crate::workspace::Workspace;
use crate::{Error, Result, atomic};

/// Marks a hook file as ours, so `install` can update it but never replaces
/// a hook somebody else wrote.
const MARKER: &str = "# Installed by tonka.";

pub(crate) fn status(path: &Path) -> Result<&'static str> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok("missing"),
        Err(err) => return Err(Error::io(path, err)),
    };
    if !metadata.is_file() {
        return Ok("disabled");
    }
    let bytes = fs::read(path).map_err(|err| Error::io(path, err))?;
    if !String::from_utf8_lossy(&bytes).contains(MARKER) {
        return Ok("foreign");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Ok("disabled");
        }
    }
    Ok("tonka")
}

/// The hook never blocks a commit: if `tonka` is missing or fails, the
/// commit goes through without a trailer.
pub const SCRIPT: &str = r#"#!/bin/sh
# Installed by tonka. Adds a Work: trailer from the branch name.
# Delete this file to turn it off.
command -v tonka >/dev/null 2>&1 || exit 0
tonka hook commit-msg "$1" || echo "tonka: commit-msg hook failed, committing without a Work: trailer" >&2
exit 0
"#;

const SCISSORS: &str = " ------------------------ >8 ------------------------";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installed {
    Created(PathBuf),
    Updated(PathBuf),
}

/// Writes the hook where git looks for it, honouring `core.hooksPath`.
/// Refuses to replace a hook tonka didn't install unless `force` is set.
pub fn install(git: &dyn Git, force: bool) -> Result<Installed> {
    let path = git
        .git_path("hooks/commit-msg")?
        .ok_or_else(|| Error::invalid("not a git repository"))?;
    let installed = match fs::read_to_string(&path) {
        Ok(existing) if existing.contains(MARKER) || force => Installed::Updated(path.clone()),
        Ok(_) => {
            return Err(Error::invalid(format!(
                "{} already exists and tonka did not install it. Pass --force to replace it, \
                 or add this line to it: tonka hook commit-msg \"$1\"",
                path.display()
            )));
        }
        Err(_) if path.exists() => {
            return Err(Error::invalid(format!(
                "{} exists but can't be read",
                path.display()
            )));
        }
        Err(_) => Installed::Created(path.clone()),
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|err| Error::io(dir, err))?;
    }
    // A half-written hook would break every commit in the repository.
    atomic::replace(&path, SCRIPT.as_bytes()).map_err(|err| Error::io(&path, err))?;
    make_executable(&path)?;
    Ok(installed)
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|err| Error::io(path, err))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<()> {
    Ok(())
}

/// The item ID a branch name starts with, in any `/` segment, followed by
/// the end of the name or by `-`, `_` or `.`. `nil/auth-7f3k-passkeys` gives
/// `auth-7f3k`.
pub fn branch_id(branch: &str) -> Option<Id> {
    branch.split('/').find_map(|segment| {
        let (area, rest) = segment.split_once('-')?;
        let suffix = rest.get(..SUFFIX_LEN)?;
        let after = &rest[SUFFIX_LEN..];
        if !(after.is_empty() || after.starts_with(['-', '_', '.'])) {
            return None;
        }
        Id::parse(&format!("{area}-{suffix}"))
    })
}

/// Runs the hook on the commit message in `message_file`. Adds the trailer
/// and returns the ID when the branch names an item that is open in the
/// working tree or was open at `HEAD` (the commit that closes an item still
/// gets it). Does nothing for other branches, so a branch like
/// `release-2026` never gets a trailer, and nothing for an empty message, so
/// aborting a commit still works.
pub fn commit_msg(workspace: &Workspace, git: &dyn Git, message_file: &Path) -> Result<Option<Id>> {
    let Some(id) = git.current_branch()?.as_deref().and_then(branch_id) else {
        return Ok(None);
    };
    let open_now = workspace
        .load_items()?
        .is_some_and(|items| items.get(&id).is_some());
    let open_at_head = || -> Result<bool> {
        Ok(git
            .show_file("HEAD", &format!("{FILE_NAME}/{id}"))?
            .is_some())
    };
    if !open_now && !open_at_head()? {
        return Ok(None);
    }

    let message = fs::read_to_string(message_file).map_err(|err| Error::io(message_file, err))?;
    if is_empty_message(&message, &comment_prefix(git)?) {
        return Ok(None);
    }
    git.add_trailer(message_file, &format!("Work: {id}"))?;
    Ok(Some(id))
}

/// The prefix git uses for comment lines in commit messages.
fn comment_prefix(git: &dyn Git) -> Result<String> {
    let configured = match git.config("core.commentString")? {
        Some(value) => Some(value),
        None => git.config("core.commentChar")?,
    };
    Ok(configured
        .filter(|value| !value.is_empty() && value != "auto")
        .unwrap_or_else(|| "#".to_owned()))
}

/// True if the message has nothing but comments and blank lines before the
/// scissors line that `git commit --verbose` adds.
fn is_empty_message(message: &str, comment: &str) -> bool {
    for line in message.lines() {
        if let Some(rest) = line.strip_prefix(comment) {
            if rest.starts_with(SCISSORS) {
                break;
            }
            continue;
        }
        if !line.trim().is_empty() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeGit;
    use crate::items::{README_CONTENT, README_NAME};

    #[test]
    fn finds_the_id_in_a_branch_name() {
        for (branch, expected) in [
            ("auth-7f3k", Some("auth-7f3k")),
            ("auth-7f3k-passkeys", Some("auth-7f3k")),
            ("auth-7f3k_passkeys", Some("auth-7f3k")),
            ("nil/auth-7f3k-passkeys", Some("auth-7f3k")),
            ("feature/x/bill-2m9q", Some("bill-2m9q")),
            ("auth-7f3kx", None),
            ("auth-7f3", None),
            ("main", None),
            ("Auth-7f3k", None),
            ("my-auth-7f3k", None),
        ] {
            assert_eq!(
                branch_id(branch).as_ref().map(Id::as_str),
                expected,
                "{branch}"
            );
        }
    }

    #[test]
    fn detects_empty_messages() {
        assert!(is_empty_message("", "#"));
        assert!(is_empty_message("\n# Please enter a message\n#\n", "#"));
        assert!(is_empty_message(
            "# comment\n# ------------------------ >8 ------------------------\ndiff --git a b\n",
            "#"
        ));
        assert!(!is_empty_message("fix\n# comment\n", "#"));
        assert!(!is_empty_message("# not a comment with ;\n", ";"));
        assert!(is_empty_message("; comment\n", ";"));
    }

    fn workspace_with(items: &str) -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let items_dir = dir.path().join(FILE_NAME);
        fs::create_dir(&items_dir).unwrap();
        fs::write(items_dir.join(README_NAME), README_CONTENT).unwrap();
        for line in items
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        {
            let item = crate::items::parse_item_line(line).unwrap();
            fs::write(items_dir.join(item.id.as_str()), format!("{line}\n")).unwrap();
        }
        let workspace = Workspace::new(dir.path());
        (dir, workspace)
    }

    fn run(git: &FakeGit, workspace: &Workspace, message: &str) -> Option<Id> {
        let file = workspace.root().join("COMMIT_EDITMSG");
        fs::write(&file, message).unwrap();
        commit_msg(workspace, git, &file).unwrap()
    }

    #[test]
    fn adds_the_trailer_for_open_items() {
        let (_dir, workspace) = workspace_with("# tonka 1\nauth-7f3k  Passkey login\n");
        let git = FakeGit {
            branch: Some("auth-7f3k-passkeys".into()),
            ..FakeGit::default()
        };
        assert!(run(&git, &workspace, "add model\n").is_some());
        assert_eq!(*git.trailers.borrow(), ["Work: auth-7f3k"]);

        assert!(run(&git, &workspace, "# only comments\n").is_none());
        assert_eq!(git.trailers.borrow().len(), 1);
    }

    #[test]
    fn adds_the_trailer_when_closing_the_item() {
        let (_dir, workspace) = workspace_with("# tonka 1\n");
        let mut git = FakeGit {
            branch: Some("auth-7f3k".into()),
            ..FakeGit::default()
        };
        assert!(run(&git, &workspace, "close\n").is_none());
        git.files.insert(
            "HEAD:TONKA/auth-7f3k".into(),
            "auth-7f3k  Passkey login\n".into(),
        );
        assert!(run(&git, &workspace, "close\n").is_some());
    }

    #[test]
    fn ignores_branches_without_an_item() {
        let (_dir, workspace) = workspace_with("# tonka 1\nauth-7f3k  Passkey login\n");
        for branch in [None, Some("main"), Some("release-2026")] {
            let git = FakeGit {
                branch: branch.map(str::to_owned),
                ..FakeGit::default()
            };
            assert!(run(&git, &workspace, "msg\n").is_none());
            assert!(git.trailers.borrow().is_empty());
        }
    }
}

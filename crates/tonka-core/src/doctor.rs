//! Read-only checks for the local Git and tonka setup.

use std::io::ErrorKind;
use std::path::PathBuf;

use crate::git::{Git, ShellGit};
use crate::items::{HEADER, Header, VERSION};
use crate::workspace::Workspace;
use crate::{Error, Result, hook};

pub struct Report {
    pub git_version: Option<String>,
    pub repository: bool,
    pub shallow: Option<bool>,
    pub format: Option<String>,
    pub hook_path: Option<PathBuf>,
    pub hook_status: &'static str,
    pub issues: Vec<String>,
}

pub fn inspect(workspace: &Workspace, git: &ShellGit) -> Result<Report> {
    let mut issues = Vec::new();
    let git_version = git.version()?;
    let shallow = if git_version.is_some() {
        git.worktree_shallow()?
    } else {
        None
    };
    let mut hook_path = None;
    let mut hook_status = "unavailable";
    if let Some(is_shallow) = shallow {
        if is_shallow {
            issues.push("Shallow clone. Run git fetch --unshallow to get the full history.".into());
        }
        let path = git
            .git_path("hooks/commit-msg")?
            .ok_or_else(|| Error::Git("cannot resolve the commit-msg hook path".into()))?;
        hook_status = match git.config("core.hooksPath")?.as_deref() {
            Some("/dev/null" | "/dev/null/") => "disabled",
            _ => {
                let status = hook::status(&path)?;
                if status == "disabled" {
                    issues.push(format!(
                        "Git cannot run {}. Check that it is an executable file. For a Tonka hook, run tonka hook install.",
                        path.display()
                    ));
                }
                status
            }
        };
        hook_path = Some(path);
    } else if git_version.is_none() {
        issues.push("Git not found. Install Git and add it to PATH.".into());
    } else {
        issues.push(
            "Not in a Git working tree. Run tonka doctor inside your repository or run git init."
                .into(),
        );
    }
    let format = check_format(workspace, &mut issues)?;
    Ok(Report {
        git_version,
        repository: shallow.is_some(),
        shallow,
        format,
        hook_path,
        hook_status,
        issues,
    })
}

fn check_format(workspace: &Workspace, issues: &mut Vec<String>) -> Result<Option<String>> {
    let dir = workspace.items_path();
    if !dir.try_exists().map_err(|err| Error::io(&dir, err))? {
        issues.push("TONKA/ is missing. Run tonka init.".into());
        return Ok(None);
    }
    if !dir.is_dir() {
        issues.push(
            "TONKA is a file. Migrate its items to TONKA/<id> files and run tonka init.".into(),
        );
        return Ok(None);
    }
    match workspace.read_header() {
        Ok(Some(Header::Current)) => return Ok(Some(VERSION.to_string())),
        Ok(Some(Header::Unsupported(version))) => {
            issues.push(format!("Unsupported TONKA/README version {version}. Use a compatible tonka binary or migrate to format {VERSION}."));
            return Ok(Some(version));
        }
        Ok(None | Some(Header::Missing)) => {}
        Err(Error::Io { source, .. })
            if matches!(
                source.kind(),
                ErrorKind::InvalidData | ErrorKind::IsADirectory
            ) => {}
        Err(err) => return Err(err),
    }
    issues.push(format!(
        "Missing or invalid header. Set the first line of TONKA/README to `{HEADER}`."
    ));
    Ok(None)
}

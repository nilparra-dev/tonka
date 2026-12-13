//! `near` and `why` take repository paths as printed by `show`. An explicit
//! `adopt` target instead starts at the caller's current directory.

use std::path::{Component, Path, PathBuf};
use tonka_core::{Error, Result};

fn line_number(text: &str) -> Result<u64> {
    let line = text
        .parse()
        .map_err(|_| Error::Invalid(format!("invalid line number {text:?}")))?;
    if line == 0 {
        return Err(Error::Invalid("line numbers start at 1".into()));
    }
    Ok(line)
}

fn query_path(text: &str) -> PathBuf {
    let path = text.replace('\\', "/");
    PathBuf::from(path.strip_prefix("./").unwrap_or(&path))
}

fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Keep the spelling used by Git blame. `why` checks the file and line
/// before asking Git for history.
pub fn location(text: &str, root: &Path) -> Result<(String, u64)> {
    let (path, line) = text
        .rsplit_once(':')
        .ok_or_else(|| Error::Invalid(format!("expected file:line, got {text:?}")))?;
    let path = query_path(path);
    let relative = path.strip_prefix(root).unwrap_or(&path);
    Ok((slash_path(relative), line_number(line)?))
}

/// `near` can query a deleted file, so a missing path is valid. Only a
/// numeric suffix is a line number, not the colon in a Windows drive.
pub fn near_target(text: &str, root: &Path) -> Result<(String, Option<u64>)> {
    let missing = || Error::Invalid("expected a path, optionally followed by :line".into());
    if text.trim().is_empty() {
        return Err(missing());
    }
    let (path, line) = match text.rsplit_once(':') {
        Some((path, suffix))
            if !path.is_empty()
                && !suffix.is_empty()
                && suffix.bytes().all(|c| c.is_ascii_digit()) =>
        {
            (path, Some(line_number(suffix)?))
        }
        _ => (text, None),
    };
    let candidate = query_path(path);
    if candidate.components().any(|c| c == Component::ParentDir) {
        return Err(Error::Invalid("path is outside the repository".into()));
    }
    let path = relative_to_root(&candidate, root)?;
    if path.is_empty() || path == "." {
        return Err(missing());
    }
    Ok((path, line))
}

/// No target and `.` at the root both mean the whole repository.
pub fn adopt_target(text: &str, root: &Path, cwd: &Path) -> Result<Option<String>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let absolute = cwd.join(text.replace('\\', "/"));
    let path = relative_to_root(&absolute, root)?;
    if path.is_empty() || path == "." {
        return Ok(None);
    }
    if !root.join(&path).exists() {
        return Err(Error::Invalid(format!("path {path:?} does not exist")));
    }
    Ok(Some(path))
}

fn relative_to_root(candidate: &Path, root: &Path) -> Result<String> {
    if !candidate.is_absolute() {
        return Ok(slash_path(candidate));
    }
    // Resolve each side independently so a missing target still matches
    // symlinks such as macOS /var and Windows short names in the root.
    let (root, candidate) = (resolve_path(root), resolve_path(candidate));
    let relative = candidate
        .strip_prefix(&root)
        .map_err(|_| Error::Invalid("path is outside the repository".into()))?;
    Ok(slash_path(relative))
}

/// Resolve the deepest existing ancestor and append any missing components.
fn resolve_path(path: &Path) -> PathBuf {
    let mut folded = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                folded.pop();
            }
            other => folded.push(other.as_os_str()),
        }
    }
    for prefix in folded.ancestors() {
        if let Ok(mut canonical) = std::fs::canonicalize(prefix) {
            canonical.extend(
                folded
                    .strip_prefix(prefix)
                    .expect("ancestor of folded path")
                    .iter(),
            );
            return canonical;
        }
    }
    folded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_share_repository_paths_and_one_based_lines() {
        let root = Path::new("repo");
        let file = r".\src\à [id].rs:2";
        assert_eq!(location(file, root).unwrap(), ("src/à [id].rs".into(), 2));
        assert_eq!(
            near_target(file, root).unwrap(),
            ("src/à [id].rs".into(), Some(2))
        );
        for line in ["0", "18446744073709551616"] {
            let target = format!("file.rs:{line}");
            assert_eq!(
                location(&target, root).unwrap_err().to_string(),
                near_target(&target, root).unwrap_err().to_string()
            );
        }
        assert!(location("deleted.rs", root).is_err());
        assert_eq!(
            near_target("deleted.rs", root).unwrap(),
            ("deleted.rs".into(), None)
        );
    }

    #[test]
    fn a_missing_target_resolves_through_its_existing_ancestor() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("web")).unwrap();
        let canonical = std::fs::canonicalize(dir.path()).unwrap();
        let missing = dir.path().join("web/../nope/file.ts");
        assert_eq!(
            resolve_path(&missing),
            canonical.join("nope").join("file.ts")
        );
    }

    #[test]
    fn adopt_targets_resolve_from_the_current_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("api")).unwrap();
        std::fs::create_dir_all(root.join("web/src")).unwrap();
        std::fs::write(root.join("api/code.rs"), "").unwrap();
        std::fs::write(root.join("web/src/app.ts"), "").unwrap();
        let web = root.join("web");
        let target = |text: &str, cwd: &Path| adopt_target(text, root, cwd).unwrap();
        assert_eq!(target(".", root), None);
        assert_eq!(target("./", root), None);
        assert_eq!(target("", root), None);
        assert_eq!(target(".", &web).as_deref(), Some("web"));
        assert_eq!(target("./", &web).as_deref(), Some("web"));
        assert_eq!(target("src", &web).as_deref(), Some("web/src"));
        assert_eq!(target("../api", &web).as_deref(), Some("api"));
        assert_eq!(target("api/../web", root).as_deref(), Some("web"));
        let absolute = root.join("api");
        assert_eq!(
            target(absolute.to_str().unwrap(), &web).as_deref(),
            Some("api")
        );
        assert_eq!(
            adopt_target("nope", root, &web).unwrap_err().to_string(),
            "path \"web/nope\" does not exist"
        );
        assert_eq!(
            adopt_target("../../..", root, &web)
                .unwrap_err()
                .to_string(),
            "path is outside the repository"
        );
    }
}

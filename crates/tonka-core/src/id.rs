//! Item IDs: an area prefix plus four lowercase Crockford base32 characters,
//! for example `auth-7f3k`. See ADR-0003.

use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::path::{Component, Path};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Error, Result};

/// Lowercase Crockford base32: digits and letters without `i`, `l`, `o`, `u`.
pub const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// Number of random characters after the area prefix.
pub const SUFFIX_LEN: usize = 4;

/// How many random suffixes `generate` tries before giving up on an area.
const MAX_ATTEMPTS: usize = 10_000;

/// Folder names that hold areas instead of being one. `packages/auth/src` is
/// the `auth` area, not the `packages` area.
const CONTAINER_DIRS: &[&str] = &[
    "apps", "cmd", "crates", "internal", "lib", "libs", "modules", "packages", "pkg", "services",
    "src",
];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(String);

impl Id {
    /// Parses a full ID. Returns `None` unless the whole string is a valid ID.
    pub fn parse(s: &str) -> Option<Id> {
        let (area, suffix) = s.split_once('-')?;
        let suffix_ok = suffix.len() == SUFFIX_LEN && suffix.bytes().all(|b| ALPHABET.contains(&b));
        (is_area(area) && suffix_ok).then(|| Id(s.to_owned()))
    }

    /// Picks a random ID in `area` that `taken` doesn't reject.
    pub fn generate(area: &str, mut taken: impl FnMut(&str) -> bool) -> Result<Id> {
        if !is_area(area) {
            return Err(invalid_area(area));
        }
        for _ in 0..MAX_ATTEMPTS {
            let mut bits = random_u64();
            let mut id = String::with_capacity(area.len() + 1 + SUFFIX_LEN);
            id.push_str(area);
            id.push('-');
            for _ in 0..SUFFIX_LEN {
                id.push(ALPHABET[(bits & 31) as usize] as char);
                bits >>= 5;
            }
            if !taken(&id) {
                return Ok(Id(id));
            }
        }
        Err(Error::invalid(format!(
            "could not find a free ID in area {area:?} after {MAX_ATTEMPTS} attempts"
        )))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn area(&self) -> &str {
        self.0.split_once('-').map_or("", |(area, _)| area)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// True if `s` is a valid area prefix: `[a-z][a-z0-9]*`.
pub fn is_area(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

pub(crate) fn invalid_area(area: &str) -> Error {
    Error::invalid(format!(
        "invalid area {area:?}: use lowercase letters and digits, starting with a letter"
    ))
}

/// Turns free text such as a folder name into an area, or `None` if nothing
/// usable is left. `Web-App` becomes `webapp`.
pub fn normalize_area(s: &str) -> Option<String> {
    let area: String = s
        .chars()
        .filter_map(|c| {
            let c = c.to_ascii_lowercase();
            (c.is_ascii_lowercase() || c.is_ascii_digit()).then_some(c)
        })
        .skip_while(|c| c.is_ascii_digit())
        .collect();
    (!area.is_empty()).then_some(area)
}

/// Derives an area from a path relative to the repo root: the first folder
/// that isn't a container like `packages` or `src`. `packages/auth/src`
/// becomes `auth`. Returns `None` at the root.
pub fn derive_area(relative: &Path) -> Option<String> {
    relative
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy()),
            _ => None,
        })
        .find(|name| !CONTAINER_DIRS.contains(&name.to_ascii_lowercase().as_str()))
        .and_then(|name| normalize_area(&name))
}

/// Random bits from the standard library's per-process random hasher keys,
/// mixed with the time and process ID. IDs need to be unpredictable enough to
/// avoid collisions between branches, not cryptographically secure.
fn random_u64() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    hasher.write_u128(nanos);
    hasher.write_u32(std::process::id());
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_ids_only() {
        assert!(Id::parse("auth-7f3k").is_some());
        assert!(Id::parse("a1-0000").is_some());
        assert_eq!(Id::parse("auth-7f3k").unwrap().area(), "auth");
        for bad in [
            "auth-7f3",
            "auth-7f3kk",
            "Auth-7f3k",
            "1auth-7f3k",
            "auth-7f3i",
            "auth-7f3l",
            "auth-7f3o",
            "auth-7f3u",
            "auth_7f3k",
            "-7f3k",
            "auth-",
            "auth-7F3K",
        ] {
            assert!(Id::parse(bad).is_none(), "{bad} should be rejected");
        }
    }

    #[test]
    fn generates_ids_that_parse() {
        for _ in 0..200 {
            let id = Id::generate("auth", |_| false).unwrap();
            assert_eq!(Id::parse(id.as_str()), Some(id.clone()));
            assert_eq!(id.area(), "auth");
        }
    }

    #[test]
    fn generate_skips_taken_ids() {
        let mut calls = 0;
        let id = Id::generate("auth", |_| {
            calls += 1;
            calls < 5
        })
        .unwrap();
        assert_eq!(calls, 5);
        assert!(Id::parse(id.as_str()).is_some());
    }

    #[test]
    fn generate_rejects_bad_areas() {
        assert!(Id::generate("Auth", |_| false).is_err());
        assert!(Id::generate("", |_| false).is_err());
    }

    #[test]
    fn normalizes_areas() {
        assert_eq!(normalize_area("Web-App").as_deref(), Some("webapp"));
        assert_eq!(normalize_area("2fa").as_deref(), Some("fa"));
        assert_eq!(normalize_area("---"), None);
    }

    #[test]
    fn derives_area_from_path() {
        assert_eq!(
            derive_area(Path::new("packages/auth/src")).as_deref(),
            Some("auth")
        );
        assert_eq!(
            derive_area(Path::new("src/billing/pdf")).as_deref(),
            Some("billing")
        );
        assert_eq!(derive_area(Path::new("")), None);
        assert_eq!(derive_area(Path::new("packages")), None);
    }
}

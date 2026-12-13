use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}

fn revision() -> Option<String> {
    // An unpacked crate can be inside another checkout, even Tonka's target/.
    if Path::new(".cargo_vcs_info.json").is_file() {
        println!("cargo::rerun-if-changed=.cargo_vcs_info.json");
        let bytes = fs::read(".cargo_vcs_info.json").ok()?;
        let vcs: Value = serde_json::from_slice(&bytes).ok()?;
        return Some(vcs["git"]["sha1"].as_str()?.to_owned());
    }
    if !Path::new("../../.git").exists() {
        return None;
    }

    // HEAD changes on checkout, but a commit usually updates only its branch.
    // Let Git locate both files, including in linked worktrees.
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in std::iter::once("HEAD").chain(branch.as_deref()) {
        let path = git(&["rev-parse", "--git-path", name])?;
        println!("cargo::rerun-if-changed={path}");
    }
    git(&["rev-parse", "--verify", "HEAD"])
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let version = env!("CARGO_PKG_VERSION");
    if let Some(sha) = revision()
        .filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        println!("cargo::rustc-env=TONKA_REVISION={sha}");
        println!("cargo::rustc-env=TONKA_LONG_VERSION={version} ({sha})");
    } else {
        println!("cargo::rustc-env=TONKA_LONG_VERSION={version}");
    }
}

//! Library behind the `tonka` CLI.
//!
//! `tonka` owns no data. The items directory owns item titles and
//! descriptions, the code owns the anchors and git owns the history. Every
//! function here reads those sources and computes an answer. Nothing in this
//! crate prints to the console or exits the process; that is the CLI's job.

pub mod adopt;
pub mod atomic;
pub mod changes;
pub mod check;
pub mod comment;
pub mod doctor;
mod error;
#[cfg(test)]
mod fake;
pub mod git;
pub mod history;
pub mod hook;
pub mod id;
pub mod items;
pub mod lint;
pub mod list;
pub mod near;
pub mod review;
pub mod scan;
pub mod show;
pub mod text;
pub mod why;
pub mod workspace;

pub use error::{Error, Result};

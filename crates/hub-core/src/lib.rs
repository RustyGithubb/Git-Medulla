//! Cœur du Hub : toute la logique, sans interface.

pub mod accounts;
pub mod config;
pub mod date;
pub mod documents;
mod error;
pub mod forgejo;
pub mod github;
pub mod handoff;
pub mod notes;
pub mod paths;
pub mod projects;
pub mod tasks;
pub mod update;
pub mod vcs;

pub use error::{Error, Result};

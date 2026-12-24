//! Cœur du Hub : toute la logique, sans interface.

pub mod config;
pub mod documents;
mod error;
pub mod paths;
pub mod projects;
pub mod vcs;

pub use error::{Error, Result};

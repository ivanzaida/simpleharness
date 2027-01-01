#![allow(clippy::unwrap_used)]

mod chat;
mod commands;
#[cfg(windows)]
mod data_folder;
mod diff;
mod fault;
mod helper;
mod mail;
mod messages;
mod on_screen;
mod programs;
mod project;
mod runner;
mod scripts;
mod terminal;
mod told;
#[path = "../../../core/tests/all/support/work.rs"]
mod work;
mod worktree;

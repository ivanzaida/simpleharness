//! A path is a text of the runner's computer, which may be another one: the window gives it back and never opens it.
//! A secret goes from the window to the runner and never back.

pub mod address;
pub mod agent;
pub mod approval;
pub mod changes;
pub mod chat;
pub mod commands;
pub mod crash;
#[cfg(any(windows, target_os = "macos"))]
pub mod data_folder;
pub mod devices;
pub mod diff;
pub mod fault;
pub mod folders;
pub mod goal;
pub mod helper;
pub mod import;
pub mod install;
pub mod later;
mod load;
#[cfg(any(windows, target_os = "macos"))]
pub mod local;
pub mod mail;
pub mod memory;
pub mod messages;
pub mod notice;
pub mod on_screen;
pub mod pages;
pub mod phone;
pub mod project;
pub mod question;
pub mod runner;
pub mod scripts;
pub mod serve;
pub mod server;
pub mod settings;
pub mod sign_in;
pub mod storage;
pub mod task;
pub mod terminal;
pub mod told;
pub mod tools;
pub mod turn;
pub mod update;
pub mod visible;
pub mod window;
pub mod wire;
pub mod woken;
pub mod worktree;

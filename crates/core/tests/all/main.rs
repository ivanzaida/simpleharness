#![allow(clippy::unwrap_used)]

mod support;

mod apply_patch;
mod approval;
mod ask_user;
mod browser;
mod changes;
mod chat;
mod claude_code;
mod codex;
mod commands;
#[cfg(windows)]
mod computer;
mod conversation;
mod delegate;
mod door;
mod edit_file;
mod find_tools;
#[cfg(windows)]
mod hands;
#[cfg(windows)]
mod hands_act;
#[cfg(windows)]
mod hands_look;
mod instructions;
mod list_files;
mod outside;
#[cfg(target_os = "macos")]
mod path_of_shell;
mod paths;
mod practice;
mod process;
mod prove;
mod read_file;
mod room;
mod runner;
mod scripts;
mod search;
mod searching;
mod secrets;
mod server;
mod servers;
mod settings;
mod sign_in;
mod slash;
mod storage;
mod times;
mod together;
mod turn;
mod web;
mod web_search;
mod worktrees;
mod write_file;

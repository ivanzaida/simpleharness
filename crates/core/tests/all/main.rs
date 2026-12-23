//! Every test of the core from the outside, in one program: each more would be linked for itself, in every worktree.
#![allow(clippy::unwrap_used)]

mod support;

mod apply_patch;
mod approval;
mod ask_user;
mod changes;
mod chat;
mod claude_code;
mod codex;
mod commands;
mod conversation;
mod delegate;
mod door;
mod edit_file;
mod find_tools;
mod instructions;
mod list_files;
mod outside;
mod paths;
mod practice;
mod process;
mod prove;
mod read_file;
mod room;
mod runner;
mod search;
mod server;
mod servers;
mod settings;
mod sign_in;
mod together;
mod turn;
mod web;
mod write_file;

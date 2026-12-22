//! Every test of the core from the outside, in one program: each more would be linked for itself, in every worktree.
#![allow(clippy::unwrap_used)]

mod support;

mod chat;
mod claude_code;
mod codex;
mod process;
mod prove;
mod server;
mod tools;
mod turn;

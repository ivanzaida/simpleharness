//! What the window and a runner say to each other, and how it gets there.
//!
//! A runner is the program that does the work: agents, tools, chats, keys. The window shows it and nothing more, and one
//! can crash without the other. So that a runner can also be on another computer one day, everything in here holds
//! there too:
//!
//! - A path is a text as the runner writes it. The window shows it and gives it back, and never opens it.
//! - A secret goes from the window to the runner and never back.
//! - Nothing here knows how the messages travel, except the [`runner::Runner`] that opens the way.

pub mod agent;
pub mod approval;
pub mod changes;
pub mod chat;
pub mod diff;
mod load;
pub mod local;
pub mod messages;
pub mod project;
pub mod question;
pub mod runner;
pub mod serve;
pub mod server;
pub mod settings;
pub mod task;
pub mod tools;
pub mod turn;
pub mod visible;
pub mod window;
pub mod wire;

//! The window of simpleharness. It shows what a runner does and tells it what the person wants, and does nothing by itself:
//! it opens no file but a picture that is attached, and starts no program but the runner.
//!
//! `start.rs` puts it together. What every part has at hand is a [`desk::Desk`]: what the runner has said (`known.rs`),
//! where the person is (`place.rs`), the clock, the keys. `story.rs` makes lines of what happens in a chat. `parts/` has
//! what the screens are made of, and the rest are the screens, named after what they show.

pub mod chat;
pub mod chats;
pub mod clock;
pub mod closing;
pub mod command_line;
pub mod desk;
pub mod dialogs;
pub mod errand;
pub mod first_start;
pub mod frame;
pub mod keys;
pub mod known;
pub mod outside;
pub mod parts;
pub mod place;
pub mod printed;
pub mod projects;
pub mod runner_gone;
pub mod settings;
pub mod side;
pub mod sidebar;
mod signals;
pub mod start;
pub mod story;
pub mod theme;
pub mod words;

//! What the screens are put together from: the page `Components` of `designs/harness.pen`.
//!
//! Whoever builds a screen takes these and writes no look of its own. What a part is called here is what it does, and most
//! of them are controls of lurq that look like ours, so everything that lurq says about them works: `.id("send")`,
//! `.disabled(..)`, `.on_click(..)`.

pub mod chat;
pub mod code;
pub mod controls;
pub mod copy;
pub mod dialog;
pub mod diff;
pub mod menu;
pub mod models;
pub mod notice;
pub mod output;
pub mod page;
pub mod picture;
pub mod plan;
pub mod question;
pub mod reply;
pub mod rows;
pub mod sent;
pub mod step;

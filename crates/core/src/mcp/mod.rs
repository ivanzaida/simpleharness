//! The person's own MCP servers.

mod resources;
mod servers;
mod sign_in;

pub use sign_in::{SignIn, SignInError};
pub use simpleharness_link::server::{Client, Field, Server, ServerPlace, Value};

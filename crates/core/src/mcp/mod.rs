//! The person's own MCP servers.

pub mod resources;
pub mod servers;
pub mod sign_in;

pub use sign_in::{SignIn, SignInError};
pub use simpleharness_link::server::{Client, Field, Server, ServerPlace, Value};

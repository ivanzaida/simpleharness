//! The person's own MCP servers.

pub mod resources;
pub mod servers;
pub mod sign_in;

pub use resources::{ListMcpResources, ReadMcpResource};
pub use servers::Servers;
pub use sign_in::{Lasts, SignIn, SignInError};
pub use simpleharness_link::server::{
  Client, Field, Server, ServerPlace, ServerState, ServerStatus, ServerTool, Value,
};

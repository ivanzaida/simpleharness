//! Signing in to an MCP server on the web, in the person's browser.

use std::sync::Arc;

use url::Url;

use super::Client;
use crate::keys::Keys;
use crate::secret::Secret;

/// The sign-in to one server. Its tokens are in [`Keys`], under names that begin with `mcp/` and the server's address.
pub struct SignIn {
  #[expect(dead_code, reason = "task 12 of modules/finish-core.md")]
  server: Url,
  #[expect(dead_code, reason = "task 12 of modules/finish-core.md")]
  client: Option<Client>,
  #[expect(dead_code, reason = "task 12 of modules/finish-core.md")]
  keys: Arc<dyn Keys>,
}

#[derive(Debug, thiserror::Error)]
pub enum SignInError {
  /// Nobody has signed in yet, or what was signed in is no longer good.
  #[error("the server wants you to sign in")]
  Needed,
  /// Anything else, as a whole sentence for the person.
  #[error("{0}")]
  Failed(String),
}

impl SignIn {
  pub fn new(server: Url, client: Option<Client>, keys: Arc<dyn Keys>) -> Self {
    Self { server, client, keys }
  }

  /// A token for the next request, renewed if the old one has run out.
  pub async fn token(&self) -> Result<Secret, SignInError> {
    Err(SignInError::Needed)
  }

  /// Lets the person sign in. `show` opens an address in their browser. `challenge` is the `WWW-Authenticate` header of
  /// the server's refusal, if it sent one. Waits until they are done; dropping the future cancels it.
  pub async fn begin(&self, _challenge: Option<&str>, _show: impl FnOnce(&Url) + Send) -> Result<(), SignInError> {
    Err(SignInError::Needed)
  }

  /// Forgets the sign-in.
  pub async fn sign_out(&self) -> Result<(), SignInError> {
    Ok(())
  }
}

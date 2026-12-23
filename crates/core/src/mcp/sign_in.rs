//! Signing in to an MCP server on the web, in the person's browser.
//!
//! After the authorization part of the MCP specification of 2026-07-28. rmcp 3.16.0 finds out where to sign in, registers
//! us there and makes the address for the browser; the rest is ours.

use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use rmcp::transport::auth::{
  AuthError, AuthorizationManager, AuthorizationMetadata, InMemoryStateStore, OAuthAddressPolicy, OAuthClientConfig,
  StateStore, StoredAuthorizationState, WWWAuthenticateParams,
};
use serde_json::Value;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use url::Url;

use super::Client;
use crate::agent::Browser;
use crate::here::is_here;
use crate::keys::Keys;
use crate::secret::Secret;
use answer::{Page, Query, Reception};
use kept::{Kept, Place, Tokens};
use provider::{Code, Provider, Trouble, cause, host, is_private, short};
use requests::Requests;

mod answer;
mod kept;
mod provider;
mod requests;

/// What we are called where the person allows it.
const NAME: &str = "simpleharness";
/// Time enough to look for a password and a phone. After it nobody is there any more.
const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);
/// For telling a server that a sign-in is over. Whoever signs out waits for it, and gains nothing by it.
const LONGEST_FAREWELL: Duration = Duration::from_secs(10);

/// The sign-in to one server. Its tokens are in [`Keys`], under names that begin with `mcp/` and the server's address.
/// Whoever changes the address or the client, or removes the server, calls [`SignIn::sign_out`] with the old ones first.
pub struct SignIn {
  server: Url,
  client: Option<Client>,
  place: Place,
  longest_wait: Duration,
  longest_farewell: Duration,
}

/// How long a sign-in is of use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasts {
  /// Nobody is signed in.
  NotAtAll,
  /// Its token ends then, and there is nothing to renew it with.
  For(Duration),
  /// Until somebody ends it.
  WithoutEnd,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum SignInError {
  /// Nobody has signed in yet, or what was signed in is no longer good.
  #[error("the server wants you to sign in")]
  Needed,
  /// Anything else, as a whole sentence for the person.
  #[error("{0}")]
  Failed(String),
}

impl SignIn {
  /// A client that the person registered themselves has to allow `http://127.0.0.1/callback` with any port.
  pub fn new(server: Url, client: Option<Client>, keys: Arc<dyn Keys>) -> Self {
    Self {
      place: Place::new(&server, client.as_ref(), keys),
      server,
      client,
      longest_wait: LONGEST_WAIT,
      longest_farewell: LONGEST_FAREWELL,
    }
  }

  /// How long [`SignIn::begin`] waits for the person. Tests take a short one.
  pub fn with_longest_wait(mut self, wait: Duration) -> Self {
    self.longest_wait = wait;
    self
  }

  /// How long [`SignIn::sign_out`] tries to tell the server. Tests take a short one.
  pub fn with_longest_farewell(mut self, wait: Duration) -> Self {
    self.longest_farewell = wait;
    self
  }

  /// When a token is renewed for which the server gave no end. Tests take a short one.
  pub fn with_usual_life(mut self, life: Duration) -> Self {
    self.place.set_usual_life(life);
    self
  }

  /// How long the person is still signed in, as far as is known here: the server is not asked. They are also when it wants
  /// more than what they have allowed it.
  pub async fn lasts(&self) -> Result<Lasts, SignInError> {
    self.place.lasts().await
  }

  /// Hears of everything from now on after which [`SignIn::lasts`] may say something else, whoever has done it. Nobody tells
  /// that a time is over.
  pub fn changes(&self) -> watch::Receiver<()> {
    self.place.changes()
  }

  /// Whether both are the same sign-in: to one address, with one client.
  pub fn is(&self, other: &Self) -> bool {
    self.place.is(&other.place)
  }

  /// A token for the next request, renewed if the old one has run out.
  pub async fn token(&self) -> Result<Secret, SignInError> {
    let tokens = self.place.read().await?.and_then(|kept| kept.tokens);
    match tokens.ok_or(SignInError::Needed)? {
      tokens if self.place.is_good(&tokens) => Ok(tokens.secret()),
      _ => self.place.renewal(renew(self.place.clone())).await,
    }
  }

  /// Says that the server refused this token before its time. If it is still the one in hand, the next
  /// [`SignIn::token`] renews it; if somebody else has a newer one already, nothing happens. A server that refuses the new
  /// one too wants something else, and would refuse a third.
  pub async fn refused(&self, token: &Secret) -> Result<(), SignInError> {
    self.place.end(token).await
  }

  /// Lets the person sign in, in their `browser`. `challenge` is the `WWW-Authenticate` header of the server's refusal, if
  /// it sent one. Waits until they are done, and ends at once if the browser does not open. Dropping the future cancels it.
  pub async fn begin(&self, challenge: Option<&str>, browser: &Browser) -> Result<(), SignInError> {
    let server = host(&self.server);
    if !is_private(&self.server, &self.server) {
      return Err(failed(format!(
        "{server} is reached over HTTP, where everybody on the way could read your sign-in. Use an address with https."
      )));
    }
    // Before the person has done anything.
    let own = self.place.client_secret().await?;
    let before = self.place.read().await?;
    let address = self.server.clone();
    let manager = match is_here(&address) {
      true => AuthorizationManager::new_with_oauth_http_client(address, Arc::new(Requests)).await,
      // At a private address there may be a company's own servers. What they are asked for goes over HTTPS all the same.
      false => AuthorizationManager::new_allowing_private_addresses(address).await,
    };
    let mut manager = manager.map_err(|error| self.told(error))?;
    let states = InMemoryStateStore::new();
    manager.set_state_store(states.clone());

    let found = manager.resolve_metadata_from_challenge(challenge).await;
    let found = found.map_err(|error| self.told(error))?;
    if !found.source.is_discovered() {
      return Err(failed(format!("{server} wants a sign-in, but does not say where.")));
    }
    let mut provider = self.check(&found.metadata)?;
    let registers = found.metadata.registration_endpoint.is_some();
    manager.set_metadata(found.metadata);
    let other = before
      .as_ref()
      .is_some_and(|before| before.provider.issuer != provider.issuer);
    if self.client.is_some() && other {
      return Err(failed(format!(
        "{server} now sends you to {} to sign in, where your client is not registered. If that is right, sign out and \
         enter the new client.",
        provider.issuer
      )));
    }

    let scopes = self.scopes(&manager, challenge, before.as_ref()).await;
    let asked: Vec<_> = scopes.iter().map(String::as_str).collect();
    let reception = Reception::open().await;
    let reception = reception.map_err(|error| {
      failed(format!(
        "No port could be opened on this computer for the answer of the sign-in: {error}."
      ))
    })?;
    let redirect = reception.address().to_owned();
    self
      .register(&mut manager, &mut provider, registers, &redirect, &asked)
      .await?;

    let address = manager.get_authorization_url(&asked).await;
    let address = address.and_then(|address| Ok(Url::parse(&address)?));
    let mut address = address.map_err(|error| self.told(error))?;
    let state = states.load(&parameter(&address, "state")).await;
    let expected = state.and_then(|state| state.ok_or(AuthError::AuthorizationRequired));
    let expected = expected.map_err(|error| self.told(error))?;
    provider.resource = parameter(&address, "resource");
    if asked.contains(&"offline_access") {
      // OpenID Connect gives the means to renew a token only to somebody who was asked.
      address.query_pairs_mut().append_pair("prompt", "consent");
    }

    let not_shown = async {
      match browser.show_for_server(&address).await {
        Ok(()) => pending().await,
        Err(error) => error,
      }
    };
    // Showing it may take as long as it likes: the person can have answered before it comes back.
    let (answer, visitor) = tokio::select! {
      answer = reception.answer(|query| read(query, &expected)) => answer,
      error = not_shown => {
        return Err(failed(format!(
          "Nobody could sign in to {server}, for the browser did not open: {}.",
          cause(&error)
        )));
      }
      () = sleep(self.longest_wait) => {
        let minutes = self.longest_wait.as_secs().div_ceil(60);
        return Err(failed(format!(
          "Nobody signed in to {server} within {minutes} minutes. Try again."
        )));
      }
    };
    let done = match answer {
      Ok(code) => {
        let code = Code {
          code: &code,
          verifier: &expected.pkce_verifier,
          redirect: &redirect,
        };
        self.keep(provider, own, code, scopes).await
      }
      Err(why) => Err(failed(format!("The sign-in to {server} was refused: {why}."))),
    };
    let page = match done {
      Ok(()) => Page::SignedIn,
      Err(_) => Page::NotSignedIn,
    };
    visitor.show(page).await;
    done
  }

  /// Forgets the sign-in, and then has ten seconds to tell the server. Fails only if the tokens could not be removed here;
  /// that the server could not be told is in the log.
  pub async fn sign_out(&self) -> Result<(), SignInError> {
    if let Some(Kept {
      provider,
      tokens: Some(tokens),
      ..
    }) = self.place.take().await?
    {
      take_back(&self.place, &provider, &tokens, self.longest_farewell).await;
    }
    Ok(())
  }

  /// What we have to know of the one who gives out the tokens, if it is one to trust with them.
  fn check(&self, metadata: &AuthorizationMetadata) -> Result<Provider, SignInError> {
    let server = host(&self.server);
    let private = |address: &str| {
      let parsed = Url::parse(address).ok();
      let parsed = parsed.filter(|address| is_private(address, &self.server));
      parsed.ok_or_else(|| {
        failed(format!(
          "To sign in, {server} wants to use an address that is not safe: `{address}`."
        ))
      })
    };
    let issuer = metadata.issuer.clone().unwrap_or_default();
    private(&issuer)?;
    // It is opened in the browser: with another scheme it could start any program.
    private(&metadata.authorization_endpoint)?;
    if let Some(registration) = &metadata.registration_endpoint {
      private(registration)?;
    }
    let methods = metadata.code_challenge_methods_supported.as_deref().unwrap_or_default();
    if !methods.iter().any(|method| method == "S256") {
      return Err(failed(format!(
        "{issuer} does not say that it supports PKCE. Without it somebody else could take over your sign-in."
      )));
    }
    let more = &metadata.additional_fields;
    let ways = more
      .get("token_endpoint_auth_methods_supported")
      .and_then(Value::as_array);
    let has = |way: &str| ways.is_some_and(|ways| ways.iter().any(|known| known == way));
    let revocation = more.get("revocation_endpoint").and_then(Value::as_str);
    Ok(Provider {
      token_endpoint: private(&metadata.token_endpoint)?,
      revocation_endpoint: revocation.and_then(|address| private(address).ok()),
      issuer,
      resource: String::new(),
      client: String::new(),
      secret: None,
      // RFC 8414: whoever says nothing takes the header.
      secret_in_form: has("client_secret_post") && !has("client_secret_basic"),
    })
  }

  /// Says who we are: the client of the person, or one that is registered for this sign-in alone. Its port is another one
  /// each time, and not every server lets a client come back with another port.
  async fn register(
    &self,
    manager: &mut AuthorizationManager,
    provider: &mut Provider,
    registers: bool,
    redirect: &str,
    scopes: &[&str],
  ) -> Result<(), SignInError> {
    if let Some(client) = &self.client {
      provider.client = client.id.clone();
      let config = OAuthClientConfig::new(&client.id, redirect);
      return manager.configure_client(config).map_err(|error| self.told(error));
    }
    if !registers {
      return Err(failed(format!(
        "{} lets only programs sign in that it knows. Register one there and enter its client ID in the settings of this \
         server.",
        host(&self.server)
      )));
    }
    let client = manager.register_client(NAME, redirect, scopes).await;
    let client = client.map_err(|error| self.told(error))?;
    provider.client = client.client_id;
    provider.secret = client.client_secret;
    Ok(())
  }

  /// What to ask for: what the server wants for this, or everything it lists. If the person wrote something down, that and
  /// what the server wants.
  async fn scopes(
    &self,
    manager: &AuthorizationManager,
    challenge: Option<&str>,
    before: Option<&Kept>,
  ) -> Vec<String> {
    let challenge = challenge.map(|challenge| WWWAuthenticateParams::parse(challenge, &self.server));
    let challenge = challenge.unwrap_or_default();
    let mut scopes = match &self.client {
      Some(client) if !client.scopes.is_empty() => client.scopes.clone(),
      _ => manager.select_initial_scopes(&[]).await,
    };
    let wanted = challenge.scope.iter().flat_map(|scope| scope.split_whitespace());
    // It wants more for one thing, and what was allowed for the others is not to be lost.
    let before = before.filter(|_| challenge.is_insufficient_scope());
    let allowed = before.iter().flat_map(|before| &before.scopes).map(String::as_str);
    for scope in wanted.chain(allowed) {
      if !scopes.iter().any(|known| known == scope) {
        scopes.push(scope.into());
      }
    }
    scopes
  }

  /// Turns the code into tokens and keeps them.
  async fn keep(
    &self,
    provider: Provider,
    own: Option<Secret>,
    code: Code<'_>,
    scopes: Vec<String>,
  ) -> Result<(), SignInError> {
    let granted = match provider.exchange(own.as_ref(), code).await {
      Ok(granted) => granted,
      Err(Trouble::Refused(why) | Trouble::Failed(why)) => return Err(failed(why)),
    };
    let kept = Kept {
      provider,
      scopes: granted.scopes.clone().unwrap_or(scopes),
      tokens: Some(self.place.tokens(granted, None)),
    };
    self.place.write(kept).await
  }

  /// What rmcp found wrong, for the person.
  fn told(&self, error: AuthError) -> SignInError {
    let server = host(&self.server);
    failed(match error {
      AuthError::DiscoveryRequestFailed { url, source } => {
        format!(
          "{} cannot be asked how to sign in to {server}: {}.",
          host(&url),
          cause(&*source)
        )
      }
      AuthError::RegistrationFailed(why) => format!("{server} did not register {NAME}: {why}"),
      AuthError::AuthorizationServersUnavailable {
        authorization_servers, ..
      } => {
        // See `requests.rs`: rmcp does not even ask there.
        let policy = OAuthAddressPolicy::new(&self.server);
        let is_left_out = |page: &String| Url::parse(page).is_ok_and(|page| !policy.allows_url(&page));
        let why = match is_here(&self.server) && authorization_servers.iter().any(is_left_out) {
          true => "a server on this computer has to give the name of such a page, not a number of your network",
          false => "nothing there says how",
        };
        format!(
          "{server} sends you to {} to sign in, but {why}.",
          authorization_servers.join(", ")
        )
      }
      other => format!("The sign-in to {server} is not possible: {other}."),
    })
  }
}

/// Reads what the browser brought: the code, or why there is none. Nothing, if it does not belong to this sign-in.
fn read(query: &Query, expected: &StoredAuthorizationState) -> Option<Result<String, String>> {
  if query.get("state") != Some(&expected.csrf_token) {
    return None;
  }
  // RFC 9207: a server that names itself has to be the one we sent the person to.
  let right = match query.get("iss") {
    Some(issuer) => Some(issuer) == expected.expected_issuer.as_ref(),
    None => !expected.require_issuer,
  };
  if !right {
    return None;
  }
  match query.get("error") {
    Some(error) => {
      let why = query.get("error_description").unwrap_or(error);
      Some(Err(why.trim().trim_end_matches('.').to_owned()))
    }
    None => query.get("code").filter(|code| !code.is_empty()).cloned().map(Ok),
  }
}

/// Gets a new token with the means the server gave for it, and keeps it before anybody has it.
async fn renew(place: Place) -> Result<Secret, SignInError> {
  let kept = place.read().await?.ok_or(SignInError::Needed)?;
  let old = kept.tokens.clone().ok_or(SignInError::Needed)?;
  // Somebody else may have been faster.
  if place.is_good(&old) {
    return Ok(old.secret());
  }
  let refresh = old.refresh.as_deref().ok_or(SignInError::Needed)?;
  let own = place.client_secret().await?;
  let new = match kept.provider.renew(own.as_ref(), refresh).await {
    Ok(granted) => Some(place.tokens(granted, Some(refresh))),
    Err(trouble) => {
      let (Trouble::Refused(why) | Trouble::Failed(why)) = &trouble;
      tracing::warn!(why, "a token could not be renewed");
      // Also after a no: some servers never renew, and the token may do for long yet.
      if let Some(rest) = place.not_renewed(&old).await? {
        return Ok(rest.secret());
      }
      if let Trouble::Failed(why) = trouble {
        return Err(failed(why));
      }
      None
    }
  };
  let provider = kept.provider.clone();
  let renewed = Kept {
    tokens: new.clone(),
    ..kept
  };
  if place.replace(&old, renewed).await? {
    return new.map(|new| new.secret()).ok_or(SignInError::Needed);
  }
  // The person signed out meanwhile, or in again.
  if let Some(new) = &new {
    take_back(&place, &provider, new, LONGEST_FAREWELL).await;
  }
  let tokens = place.read().await?.and_then(|kept| kept.tokens);
  tokens.map(|tokens| tokens.secret()).ok_or(SignInError::Needed)
}

/// Has the server forget tokens that nobody keeps any more.
async fn take_back(place: &Place, provider: &Provider, tokens: &Tokens, longest: Duration) {
  let told = async {
    let own = place.client_secret().await;
    let own = own.map_err(|error| Trouble::Failed(error.to_string()))?;
    provider.revoke(own.as_ref(), tokens).await
  };
  let told = timeout(longest, told).await;
  let told = told.unwrap_or_else(|_| Err(Trouble::Failed("It took too long to answer.".into())));
  if let Err(Trouble::Refused(why) | Trouble::Failed(why)) = told {
    tracing::warn!(why, "the server could not be told of a sign-out");
  }
}

fn parameter(address: &Url, name: &str) -> String {
  let found = address.query_pairs().filter(|(known, _)| known == name).last();
  found.map(|(_, value)| value.into_owned()).unwrap_or_default()
}

/// Most of our sentences have something in them that a server said.
fn failed(sentence: String) -> SignInError {
  SignInError::Failed(short(sentence))
}

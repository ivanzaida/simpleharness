//! After the authorization part of the MCP specification of 2026-07-28, with rmcp 3.16.0.

use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use rmcp::transport::auth::{
  AuthError, AuthorizationManager, AuthorizationMetadata, InMemoryStateStore, OAuthAddressPolicy, OAuthClientConfig,
  StateStore, StoredAuthorizationState, WWWAuthenticateParams,
};
use serde_json::Value;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use url::Url;

use super::servers::{Hidden, opened};
use super::{Client, ServerPlace};
use crate::agent::Browser;
use crate::here::is_here;
use crate::keys::Keys;
use crate::reach;
use crate::secret::Secret;
pub(crate) use answer::Page;
use answer::{Query, Reception};
use kept::{Kept, Place, Tokens};
use provider::{Code, Provider, Trouble, host, is_private, short};
use requests::Requests;

mod answer;
mod kept;
mod provider;
mod requests;

const NAME: &str = "simpleharness";
/// Time enough to look for a password and a phone.
const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);
/// Whoever signs out waits for it, and gains nothing by it.
const LONGEST_FAREWELL: Duration = Duration::from_secs(10);

/// Whoever changes the address or the client, or removes the server, calls [`SignIn::sign_out`] with the old ones
/// first.
pub struct SignIn {
  server: Url,
  client: Option<Client>,
  place: Place,
  keys: Arc<dyn Keys>,
  hidden: Hidden,
  longest_wait: Duration,
  longest_farewell: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasts {
  NotAtAll,
  /// There is nothing to renew its token with.
  For(Duration),
  WithoutEnd,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum SignInError {
  /// Also if what was signed in is no longer good.
  #[error("{}", self.told())]
  Needed,
  #[error("{0}")]
  Failed(Told),
}

impl SignInError {
  pub fn told(&self) -> Told {
    match self {
      Self::Needed => told!("sign_in.needed"),
      Self::Failed(told) => told.clone(),
    }
  }
}

impl SignIn {
  /// A client that the person registered themselves has to allow `http://127.0.0.1/callback` with any port.
  pub fn new(name: &str, server: Url, client: Option<Client>, keys: Arc<dyn Keys>) -> Self {
    Self {
      place: Place::new(name, &server, client.as_ref(), keys.clone()),
      keys,
      hidden: Hidden::default(),
      server,
      client,
      longest_wait: LONGEST_WAIT,
      longest_farewell: LONGEST_FAREWELL,
    }
  }

  pub fn with_longest_wait(mut self, wait: Duration) -> Self {
    self.longest_wait = wait;
    self
  }

  pub fn with_longest_farewell(mut self, wait: Duration) -> Self {
    self.longest_farewell = wait;
    self
  }

  /// It goes up with each token that comes, is renewed or goes.
  pub fn with_count(mut self, count: Arc<AtomicU64>) -> Self {
    self.place.set_count(count);
    self
  }

  /// For a token to which the server gave no end.
  pub fn with_usual_life(mut self, life: Duration) -> Self {
    self.place.set_usual_life(life);
    self
  }

  /// The server is not asked. The person is also signed in when it wants more than what they have allowed it.
  pub async fn lasts(&self) -> Result<Lasts, SignInError> {
    self.place.lasts().await
  }

  /// Nobody tells that a time is over.
  pub fn changes(&self) -> watch::Receiver<()> {
    self.place.changes()
  }

  pub fn is(&self, other: &Self) -> bool {
    self.place.is(&other.place)
  }

  pub async fn token(&self) -> Result<Secret, SignInError> {
    let tokens = self.place.read().await?.and_then(|kept| kept.tokens);
    match tokens.ok_or(SignInError::Needed)? {
      tokens if self.place.is_good(&tokens) => Ok(tokens.secret()),
      _ => self.place.renewal(renew(self.place.clone())).await,
    }
  }

  /// Nothing happens if somebody has a newer one already. A server that refuses the new one too wants something else,
  /// and would refuse a third.
  pub async fn refused(&self, token: &Secret) -> Result<(), SignInError> {
    self.place.end(token).await
  }

  /// `challenge` is the `WWW-Authenticate` header of the server's refusal. Dropping the future cancels the sign-in.
  pub async fn begin(&self, challenge: Option<&str>, browser: &Browser) -> Result<(), SignInError> {
    let server = host(&self.server);
    if !is_private(&self.server, &self.server) {
      return Err(failed(told!("sign_in.not_private", server)));
    }
    // Before the person has done anything.
    let own = self.place.client_secret().await?;
    let before = self.place.read().await?;
    let address = self.address().await?;
    let manager = match is_here(&address) {
      true => AuthorizationManager::new_with_oauth_http_client(address, Arc::new(Requests)).await,
      // At a private address there may be a company's own servers. What they are asked for goes over HTTPS all the
      // same.
      false => AuthorizationManager::new_allowing_private_addresses(address).await,
    };
    let mut manager = manager.map_err(|error| self.told(error))?;
    let states = InMemoryStateStore::new();
    manager.set_state_store(states.clone());

    let found = manager.resolve_metadata_from_challenge(challenge).await;
    let found = found.map_err(|error| self.told(error))?;
    if !found.source.is_discovered() {
      return Err(failed(told!("sign_in.nowhere", server)));
    }
    let mut provider = self.check(&found.metadata)?;
    let registers = found.metadata.registration_endpoint.is_some();
    manager.set_metadata(found.metadata);
    let other = before
      .as_ref()
      .is_some_and(|before| before.provider.issuer != provider.issuer);
    if self.client.is_some() && other {
      let page = &provider.issuer;
      return Err(failed(told!("sign_in.other_page", server, page)));
    }

    let scopes = self.scopes(&manager, challenge, before.as_ref()).await;
    let asked: Vec<_> = scopes.iter().map(String::as_str).collect();
    let reception = Reception::open().await;
    let reception = reception.map_err(|error| failed(told!("sign_in.no_port", why = &error)))?;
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
        return Err(failed(told!("sign_in.no_browser", server, why = &error)));
      }
      () = sleep(self.longest_wait) => {
        let count = self.longest_wait.as_secs().div_ceil(60);
        return Err(failed(told!("sign_in.nobody_came", server, count)));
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
      Err(refused) => Err(failed(refused.told(server))),
    };
    let page = match done {
      Ok(()) => Page::SignedIn,
      Err(_) => Page::NotSignedIn,
    };
    visitor.show(page).await;
    done
  }

  /// Fails only if the tokens could not be removed here.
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

  fn check(&self, metadata: &AuthorizationMetadata) -> Result<Provider, SignInError> {
    let server = host(&self.server);
    let private = |address: &str| {
      let parsed = Url::parse(address).ok();
      let parsed = parsed.filter(|address| is_private(address, &self.server));
      parsed.ok_or_else(|| failed(told!("sign_in.unsafe_address", server = &server, address)))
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
      return Err(failed(told!("sign_in.no_pkce", server = issuer)));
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

  /// A client is registered for each sign-in alone: the port is another one each time, and not every server lets a
  /// client come back with another port.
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
      return Err(failed(told!(
        "sign_in.only_known_programs",
        server = host(&self.server)
      )));
    }
    let client = manager.register_client(NAME, redirect, scopes).await;
    let client = client.map_err(|error| self.told(error))?;
    provider.client = client.client_id;
    provider.secret = client.client_secret;
    Ok(())
  }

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

  async fn keep(
    &self,
    provider: Provider,
    own: Option<Secret>,
    code: Code<'_>,
    scopes: Vec<String>,
  ) -> Result<(), SignInError> {
    let granted = match provider.exchange(self.place.who(), own.as_ref(), code).await {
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

  async fn address(&self) -> Result<Url, SignInError> {
    let place = ServerPlace::Web {
      url: self.server.clone(),
      headers: Vec::new(),
      client: None,
    };
    let (keys, hidden) = (self.keys.clone(), self.hidden.clone());
    let opened = tokio::task::spawn_blocking(move || opened(&place, &*keys, &hidden)).await;
    match opened.unwrap_or_else(|_| Err(told!("server.not_prepared"))) {
      Ok(ServerPlace::Web { url, .. }) => Ok(url),
      Ok(ServerPlace::Program { .. }) => Ok(self.server.clone()),
      Err(why) => Err(failed(why)),
    }
  }

  fn told(&self, error: AuthError) -> SignInError {
    let server = host(&self.server);
    let told = match error {
      AuthError::DiscoveryRequestFailed { url, source } => {
        let (asked, why) = (host(&url), reach::why(self.place.who(), &*source));
        told!("sign_in.not_asked", asked, server, why)
      }
      AuthError::HttpError(error) => told!(
        "sign_in.not_reached",
        server,
        why = reach::why(self.place.who(), &error)
      ),
      AuthError::RegistrationFailed(why) => told!("sign_in.not_registered", server, why),
      AuthError::AuthorizationServersUnavailable {
        authorization_servers, ..
      } => {
        // See `requests.rs`: rmcp does not even ask there.
        let policy = OAuthAddressPolicy::new(&self.server);
        let is_left_out = |page: &String| Url::parse(page).is_ok_and(|page| !policy.allows_url(&page));
        let pages = authorization_servers.join(", ");
        match is_here(&self.server) && authorization_servers.iter().any(is_left_out) {
          true => told!("sign_in.page_by_number", server, pages),
          false => told!("sign_in.page_without_a_way", server, pages),
        }
      }
      other => told!("sign_in.not_possible", server, why = other.to_string()),
    };
    failed(told.each(&|text| self.hidden.in_failures().text(text.to_owned())))
  }
}

struct Refused {
  code: String,
  why: Option<String>,
}

impl Refused {
  fn told(self, server: String) -> Told {
    let Self { code, why } = self;
    match (&*code, why) {
      ("access_denied", None) => told!("sign_in.you_refused", server),
      // A provider that refuses by its own rules sends the same code, and only its words tell that.
      ("access_denied", Some(why)) => told!("sign_in.you_refused_because", server, why),
      (_, why) => told!("sign_in.refused", server, why = why.unwrap_or(code)),
    }
  }
}

/// `None` if what the browser brought does not belong to this sign-in.
fn read(query: &Query, expected: &StoredAuthorizationState) -> Option<Result<String, Refused>> {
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
    Some(code) => {
      let why = query.get("error_description");
      let why = why.map(|why| why.trim().trim_end_matches('.').to_owned());
      Some(Err(Refused {
        code: code.clone(),
        why: why.filter(|why| !why.is_empty()),
      }))
    }
    None => query.get("code").filter(|code| !code.is_empty()).cloned().map(Ok),
  }
}

/// The new token is kept before anybody has it.
async fn renew(place: Place) -> Result<Secret, SignInError> {
  let kept = place.read().await?.ok_or(SignInError::Needed)?;
  let old = kept.tokens.clone().ok_or(SignInError::Needed)?;
  // Somebody else may have been faster.
  if place.is_good(&old) {
    return Ok(old.secret());
  }
  let refresh = old.refresh.as_deref().ok_or(SignInError::Needed)?;
  let own = place.client_secret().await?;
  let new = match kept.provider.renew(place.who(), own.as_ref(), refresh).await {
    Ok(granted) => Some(place.tokens(granted, Some(refresh))),
    Err(trouble) => {
      let (Trouble::Refused(why) | Trouble::Failed(why)) = &trouble;
      tracing::warn!(why = why.sentence, "a token could not be renewed");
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

async fn take_back(place: &Place, provider: &Provider, tokens: &Tokens, longest: Duration) {
  let told = async {
    let own = place.client_secret().await;
    let own = own.map_err(|error| Trouble::Failed(error.told()))?;
    provider.revoke(place.who(), own.as_ref(), tokens).await
  };
  let told = timeout(longest, told).await;
  let told = told.unwrap_or_else(|_| Err(Trouble::Failed(told!("sign_in.took_too_long"))));
  if let Err(Trouble::Refused(why) | Trouble::Failed(why)) = told {
    tracing::warn!(why = why.sentence, "the server could not be told of a sign-out");
  }
}

fn parameter(address: &Url, name: &str) -> String {
  let found = address.query_pairs().filter(|(known, _)| known == name).last();
  found.map(|(_, value)| value.into_owned()).unwrap_or_default()
}

/// Most of our sentences have something in them that a server said.
fn failed(told: Told) -> SignInError {
  SignInError::Failed(told.each(&short))
}

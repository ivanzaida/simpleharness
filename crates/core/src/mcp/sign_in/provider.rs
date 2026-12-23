//! The server that gives out the tokens, and what is asked of it.
//!
//! rmcp 3.16.0 could do a part of this, but it writes the code of a sign-in into its log, looks everything up again before
//! it renews a token, and cannot take one back.

use std::error::Error;
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::{Client, Response, StatusCode, redirect};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::form_urlencoded::{self, Serializer};
use url::{Host, Url};

use super::kept::Tokens;
use crate::halves;
use crate::here::past_proxy;
use crate::secret::Secret;

const LONGEST_REQUEST: Duration = Duration::from_secs(30);
/// In bytes. An answer is a few tokens.
const LONGEST_ANSWER: usize = 1024 * 1024;
/// In characters. A server may answer with a whole page.
const LONGEST_SENTENCE: usize = 600;
/// What is sent in these is nobody's business.
const SECRET_FIELDS: [&str; 5] = ["client_secret", "code", "code_verifier", "refresh_token", "token"];

/// Who gave the tokens, and who we are there. It is kept with them: they go back to these addresses and to no other,
/// whatever the MCP server says later.
#[derive(Clone, Serialize, Deserialize)]
pub struct Provider {
  pub issuer: String,
  pub token_endpoint: Url,
  pub revocation_endpoint: Option<Url>,
  /// What the tokens are for, as the MCP server calls itself.
  pub resource: String,
  /// The ID of the client.
  pub client: String,
  /// Only a secret that came with a registration of ours. The person's own is read from their keys each time.
  pub secret: Option<String>,
  /// Where the secret goes, if there is one: into the form or into a header.
  pub secret_in_form: bool,
}

/// What came of a request, as a sentence for the person.
pub enum Trouble {
  /// The server said no, and will say so again.
  Refused(String),
  /// It could not be reached, or had a fault. Another time it may work.
  Failed(String),
}

/// What the browser brought, with what only we know about it.
pub struct Code<'a> {
  pub code: &'a str,
  pub verifier: &'a str,
  pub redirect: &'a str,
}

/// Tokens as they were just given out.
pub struct Granted {
  pub access: String,
  pub refresh: Option<String>,
  /// In seconds.
  pub lasts: Option<u64>,
  /// Left out if they are the ones that were asked for.
  pub scopes: Option<Vec<String>>,
}

impl Provider {
  /// `own` is the secret of the person's own client, here and below.
  pub async fn exchange(&self, own: Option<&Secret>, code: Code<'_>) -> Result<Granted, Trouble> {
    let form = [
      ("grant_type", "authorization_code"),
      ("code", code.code),
      ("code_verifier", code.verifier),
      ("redirect_uri", code.redirect),
      ("resource", &self.resource),
    ];
    self.granted(self.post(&self.token_endpoint, own, &form).await?)
  }

  pub async fn renew(&self, own: Option<&Secret>, refresh: &str) -> Result<Granted, Trouble> {
    let form = [
      ("grant_type", "refresh_token"),
      ("refresh_token", refresh),
      ("resource", &self.resource),
    ];
    self.granted(self.post(&self.token_endpoint, own, &form).await?)
  }

  /// Tells the server that nobody needs them any more, if it wants to know.
  pub async fn revoke(&self, own: Option<&Secret>, tokens: &Tokens) -> Result<(), Trouble> {
    let Some(endpoint) = &self.revocation_endpoint else {
      return Ok(());
    };
    // First the one with which new ones could still be made.
    if let Some(refresh) = &tokens.refresh {
      let form = [("token", refresh.as_str()), ("token_type_hint", "refresh_token")];
      self.post(endpoint, own, &form).await?;
    }
    let form = [("token", tokens.access.as_str()), ("token_type_hint", "access_token")];
    self.post(endpoint, own, &form).await.map(drop)
  }

  async fn post(&self, endpoint: &Url, own: Option<&Secret>, form: &[(&str, &str)]) -> Result<Value, Trouble> {
    let host = host(endpoint);
    let mut form = form.to_vec();
    let mut header = None;
    let secret = own.map(Secret::reveal).or(self.secret.as_deref());
    match secret {
      // RFC 6749, 2.3.1: both are encoded like a form before they are put together.
      Some(secret) if !self.secret_in_form => header = Some((encoded(&self.client), encoded(secret))),
      _ => {
        form.push(("client_id", &self.client));
        form.extend(secret.map(|secret| ("client_secret", secret)));
      }
    }
    // The server may repeat what it was sent.
    let hidden = |sentence: String| {
      let sent = form.iter().filter(|(name, _)| SECRET_FIELDS.contains(name));
      let secrets = sent
        .map(|(_, value)| *value)
        .chain(secret)
        .filter(|value| !value.is_empty());
      short(secrets.fold(sentence, |sentence, value| sentence.replace(value, "<hidden>")))
    };

    let failed = |error: reqwest::Error| Trouble::Failed(format!("{host} cannot be reached: {}.", cause(&error)));
    // What is sent goes to this address and nowhere else.
    let mut request = client(endpoint, redirect::Policy::none())
      .map_err(failed)?
      .post(endpoint.clone())
      .header(ACCEPT, "application/json")
      .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
      .body(Serializer::new(String::new()).extend_pairs(&form).finish());
    if let Some((client, secret)) = header {
      request = request.basic_auth(client, Some(secret));
    }
    let response = request.send().await.map_err(failed)?;
    let status = response.status();
    let said: Value = halves::read(whole(response).await.map_err(failed)?).unwrap_or_default();
    if status.is_success() && said["error"].is_null() {
      return Ok(said);
    }
    let error = said["error"].as_str().unwrap_or_default();
    let why = said["error_description"].as_str().unwrap_or(error).trim();
    let sentence = match why.trim_end_matches('.') {
      "" => format!("{host} did not answer as it should ({status})."),
      why => hidden(format!("{host} refused: {why}.")),
    };
    // Not every server says no in OAuth's words, so only what sounds like "later" counts as that. Taken for a no, it costs
    // the person one more sign-in; a no taken for "later" would never let them sign in again.
    let later = status.is_server_error()
      || [
        StatusCode::REQUEST_TIMEOUT,
        StatusCode::TOO_EARLY,
        StatusCode::TOO_MANY_REQUESTS,
      ]
      .contains(&status)
      || ["server_error", "slow_down", "temporarily_unavailable"].contains(&error);
    Err(match later {
      true => Trouble::Failed(sentence),
      false => Trouble::Refused(sentence),
    })
  }

  /// What is wrong with an answer is said without its text, which has a token in it.
  fn granted(&self, said: Value) -> Result<Granted, Trouble> {
    let host = host(&self.token_endpoint);
    // It answered, so it would do so again.
    let useless = |what: &str| Trouble::Refused(format!("{host} {what}."));
    let access = said["access_token"].as_str().unwrap_or_default();
    if access.is_empty() {
      return Err(useless("let you sign in, but gave no token"));
    }
    if !access.bytes().all(|byte| byte.is_ascii_graphic()) {
      return Err(useless("gave a token that cannot be sent"));
    }
    let kind = said["token_type"].as_str().unwrap_or("bearer");
    if !kind.eq_ignore_ascii_case("bearer") {
      return Err(useless("gave a token of a kind that simpleharness does not know"));
    }
    let lasts = &said["expires_in"];
    let refresh = said["refresh_token"].as_str().filter(|refresh| !refresh.is_empty());
    let scopes = said["scope"].as_str();
    Ok(Granted {
      access: access.into(),
      refresh: refresh.map(Into::into),
      // Some servers write the number as a text or with a point. With 0 they can only mean that they do not know.
      lasts: lasts
        .as_f64()
        .or_else(|| lasts.as_str()?.trim().parse().ok())
        .map(|seconds| seconds as u64)
        .filter(|seconds| *seconds > 0),
      scopes: scopes.map(|scopes| scopes.split_whitespace().map(Into::into).collect()),
    })
  }
}

/// Whether a secret may go there on behalf of this MCP server: over HTTPS, or over HTTP without leaving this computer.
/// A server elsewhere does not get to send us to what runs here.
pub fn is_private(address: &Url, server: &Url) -> bool {
  address.scheme() == "https" || address.scheme() == "http" && is_here(address) && is_here(server)
}

/// Stricter than for a proxy: a name such as `a.localhost` can be looked up elsewhere, and a secret would go there.
fn is_here(address: &Url) -> bool {
  match address.host() {
    Some(Host::Domain(name)) => name == "localhost",
    Some(Host::Ipv4(address)) => address.is_loopback(),
    Some(Host::Ipv6(address)) => address.is_loopback(),
    None => false,
  }
}

/// How the person knows a server.
pub fn host(address: &Url) -> String {
  address.host_str().unwrap_or("the server").into()
}

/// A sentence that can be shown, whatever a server put into it.
pub fn short(sentence: String) -> String {
  let sentence = sentence.replace(char::is_control, " ");
  match sentence.char_indices().nth(LONGEST_SENTENCE) {
    Some((end, _)) => format!("{}...", &sentence[..end]),
    None => sentence,
  }
}

/// What is at the bottom of an error. The HTTP library only says "error sending request".
pub fn cause(error: &(dyn Error + 'static)) -> String {
  let mut deepest = error;
  while let Some(source) = deepest.source() {
    deepest = source;
  }
  deepest.to_string().trim_end_matches('.').to_owned()
}

/// For one request to this address.
pub fn client(endpoint: &Url, redirects: redirect::Policy) -> reqwest::Result<Client> {
  let client = Client::builder().timeout(LONGEST_REQUEST).redirect(redirects);
  past_proxy(client, endpoint).build()
}

/// Its body, or nothing if that is too long.
pub async fn whole(mut response: Response) -> reqwest::Result<Vec<u8>> {
  let mut body = Vec::new();
  while let Some(bytes) = response.chunk().await? {
    body.extend_from_slice(&bytes);
    if body.len() > LONGEST_ANSWER {
      // Nothing can be read from half an answer, and it is then treated as none.
      return Ok(Vec::new());
    }
  }
  Ok(body)
}

fn encoded(text: &str) -> String {
  form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

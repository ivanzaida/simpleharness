//! What is kept of a sign-in, and who may change it.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tokio::task::{AbortHandle, spawn_blocking};
use url::Url;

use super::provider::{Granted, Provider};
use super::{Client, Lasts, SignInError};
use crate::keys::Keys;
use crate::secret::Secret;

/// In seconds. A token is renewed when it has less than this to go, or less than half of its time.
const EARLY: u64 = 60;
/// If the server does not say how long a token lasts but gives the means to renew it. OAuth's own examples have an hour.
const USUAL: Duration = Duration::from_secs(60 * 60);
/// How long nobody tries again after a renewal failed while the old token is still good. A server that does not answer
/// holds up whoever asks, and with this at most once in the last minute of a token.
const PAUSE: Duration = Duration::from_secs(60);

/// One secret in the store of keys, so that it is there whole or not at all. It has no `Debug`: it is full of tokens.
#[derive(Clone, Serialize, Deserialize)]
pub struct Kept {
  pub provider: Provider,
  /// What was allowed.
  pub scopes: Vec<String>,
  /// None once the server no longer takes them. The person's own client still belongs to that provider.
  pub tokens: Option<Tokens>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Tokens {
  pub access: String,
  pub refresh: Option<String>,
  /// In seconds since 1970, like the next.
  renew_at: Option<u64>,
  ends_at: Option<u64>,
}

impl Tokens {
  /// A server that gives no new token for renewing means that the old one stays good.
  fn new(granted: Granted, refresh: Option<&str>, now: u64, usual: Duration) -> Self {
    let refresh = granted.refresh.or_else(|| refresh.map(Into::into));
    let ends_at = granted.lasts.map(|lasts| now.saturating_add(lasts));
    let renew_at = match (ends_at, granted.lasts) {
      (Some(ends_at), Some(lasts)) => Some(ends_at - EARLY.min(lasts.div_ceil(2))),
      _ => Some(now + usual.as_secs()),
    };
    Self {
      access: granted.access,
      renew_at: renew_at.filter(|_| refresh.is_some()).or(ends_at),
      refresh,
      ends_at,
    }
  }

  /// The server refused it before its time.
  fn end(&mut self, now: u64) {
    self.renew_at = Some(now);
    self.ends_at = Some(now);
  }

  fn is_to_renew(&self, now: u64) -> bool {
    self.renew_at.is_some_and(|at| at <= now)
  }

  fn is_over(&self, now: u64) -> bool {
    self.ends_at.is_some_and(|at| at <= now)
  }

  fn lasts(&self, now: u64) -> Lasts {
    match self.ends_at.filter(|_| self.refresh.is_none()) {
      None => Lasts::WithoutEnd,
      Some(_) if self.is_over(now) => Lasts::NotAtAll,
      Some(at) => Lasts::For(Duration::from_secs(at - now)),
    }
  }

  pub fn secret(&self) -> Secret {
    Secret::new(self.access.clone())
  }
}

fn now() -> u64 {
  let since = SystemTime::now().duration_since(UNIX_EPOCH);
  since.map(|since| since.as_secs()).unwrap_or_default()
}

/// The place of one sign-in in the person's store of keys.
#[derive(Clone)]
pub struct Place {
  keys: Arc<dyn Keys>,
  name: Arc<str>,
  /// The name of the secret of the person's own client.
  secret: Option<Arc<str>>,
  common: Arc<Common>,
  usual: Duration,
}

/// A token for renewing is often good for one time only, and a server that sees it twice ends the sign-in. So whoever
/// signs in to the same server with the same client shares this, however many [`super::SignIn`] there are.
#[derive(Default)]
struct Common {
  /// Held while the place is read or changed, never while anything is asked of a server.
  changing: Mutex<()>,
  renewal: Mutex<Option<(AbortHandle, Renewal)>>,
  /// The access token whose renewal failed last, and when.
  failure: Mutex<Option<(String, Instant)>>,
  /// Told whenever something else may be kept now.
  changed: watch::Sender<()>,
}

type Renewal = Shared<BoxFuture<'static, Result<Secret, SignInError>>>;

/// By the names of the places. Small, and no more of them than servers the person ever set up while this runs.
static COMMON: LazyLock<Mutex<HashMap<Arc<str>, Arc<Common>>>> = LazyLock::new(Mutex::default);

impl Place {
  pub fn new(server: &Url, client: Option<&Client>, keys: Arc<dyn Keys>) -> Self {
    let name: Arc<str> = name(server, client).into();
    let common = lock(&COMMON).entry(name.clone()).or_default().clone();
    Self {
      keys,
      name,
      secret: client.and_then(|client| client.secret.as_deref()).map(Into::into),
      common,
      usual: USUAL,
    }
  }

  pub fn set_usual_life(&mut self, usual: Duration) {
    self.usual = usual;
  }

  /// Tokens that were given out just now, in place of ones with this refresh token.
  pub fn tokens(&self, granted: Granted, refresh: Option<&str>) -> Tokens {
    Tokens::new(granted, refresh, now(), self.usual)
  }

  pub async fn read(&self) -> Result<Option<Kept>, SignInError> {
    self.alone(Self::look).await
  }

  /// How long there is something that a token can still come from, as far as is known without asking the server.
  pub async fn lasts(&self) -> Result<Lasts, SignInError> {
    let tokens = self.read().await?.and_then(|kept| kept.tokens);
    Ok(tokens.map_or(Lasts::NotAtAll, |tokens| tokens.lasts(now())))
  }

  /// Hears of everything from now on that is done to what is kept.
  pub fn changes(&self) -> watch::Receiver<()> {
    self.common.changed.subscribe()
  }

  fn tell(&self) {
    self.common.changed.send_replace(());
  }

  pub fn is(&self, other: &Self) -> bool {
    self.name == other.name
  }

  pub async fn write(&self, kept: Kept) -> Result<(), SignInError> {
    self.alone(move |place| place.put(&kept)).await
  }

  /// Whether these can be handed out without asking the server.
  pub fn is_good(&self, tokens: &Tokens) -> bool {
    let now = now();
    let rests = || {
      let failure = lock(&self.common.failure);
      failure
        .as_ref()
        .is_some_and(|(access, at)| *access == tokens.access && at.elapsed() < PAUSE)
    };
    !tokens.is_to_renew(now) || !tokens.is_over(now) && rests()
  }

  /// Remembers that these could not be renewed. Gives what is to be used for now, if there is something: meanwhile they
  /// may have run out or been refused, and the person may have signed out.
  pub async fn not_renewed(&self, tokens: &Tokens) -> Result<Option<Tokens>, SignInError> {
    *lock(&self.common.failure) = Some((tokens.access.clone(), Instant::now()));
    let there = self.read().await?.and_then(|kept| kept.tokens);
    let there = there.ok_or(SignInError::Needed)?;
    Ok(Some(there).filter(|there| self.is_good(there)))
  }

  /// Ends this token, if it is still the one that is kept.
  pub async fn end(&self, token: &Secret) -> Result<(), SignInError> {
    let token = token.clone();
    let ended = self.alone(move |place| {
      let Some(mut kept) = place.look()? else {
        return Ok(());
      };
      match &mut kept.tokens {
        Some(tokens) if tokens.access == token.reveal() => tokens.end(now()),
        _ => return Ok(()),
      }
      place.put(&kept)
    });
    ended.await
  }

  /// Writes only if these tokens are still the ones that are kept, and says whether it did.
  pub async fn replace(&self, old: &Tokens, kept: Kept) -> Result<bool, SignInError> {
    let old = old.access.clone();
    self
      .alone(move |place| {
        let there = place.look()?.and_then(|there| there.tokens);
        let same = there.is_some_and(|there| there.access == old);
        if same {
          place.put(&kept)?;
        }
        Ok(same)
      })
      .await
  }

  /// Removes it, also if it cannot be read. Fails only if it is still there.
  pub async fn take(&self) -> Result<Option<Kept>, SignInError> {
    let taken = self.alone(|place| {
      let kept = place.look();
      let removed = place.keys.remove(&place.name);
      place.tell();
      removed?;
      Ok(kept.unwrap_or_else(|error| {
        tracing::warn!(%error, "a sign-in was removed without a look at it");
        None
      }))
    });
    taken.await
  }

  /// The secret of the person's own client, if it has one.
  pub async fn client_secret(&self) -> Result<Option<Secret>, SignInError> {
    let Some(name) = self.secret.clone() else {
      return Ok(None);
    };
    let secret = self.alone(move |place| place.keys.read(&name)).await?;
    let missing = || SignInError::Failed("The secret of the client is missing. Enter it again in the settings.".into());
    secret.map(Some).ok_or_else(missing)
  }

  /// Waits for the renewal that is under way, or begins one. It goes on if nobody waits any more: once the server has
  /// answered, the old token is worth nothing.
  pub async fn renewal(
    &self,
    work: impl Future<Output = Result<Secret, SignInError>> + Send + 'static,
  ) -> Result<Secret, SignInError> {
    let renewal = {
      let mut renewal = lock(&self.common.renewal);
      match renewal.as_ref().filter(|(task, _)| !task.is_finished()) {
        Some((_, renewal)) => renewal.clone(),
        None => {
          let task = tokio::spawn(work);
          let handle = task.abort_handle();
          let broken =
            || SignInError::Failed("The sign-in could not be renewed because of a fault in simpleharness.".into());
          let begun = async move { task.await.unwrap_or_else(|_| Err(broken())) }
            .boxed()
            .shared();
          *renewal = Some((handle, begun.clone()));
          begun
        }
      }
    };
    renewal.await
  }

  /// Does something with the keys that nobody else interrupts, where it may block.
  async fn alone<T: Send + 'static>(
    &self,
    work: impl FnOnce(&Self) -> io::Result<T> + Send + 'static,
  ) -> Result<T, SignInError> {
    let place = self.clone();
    let done = spawn_blocking(move || {
      let _changing = lock(&place.common.changing);
      work(&place)
    });
    let done = done.await.unwrap_or_else(|broken| Err(io::Error::other(broken)));
    done.map_err(|error| SignInError::Failed(format!("The place where sign-ins are kept cannot be used: {error}.")))
  }

  fn look(&self) -> io::Result<Option<Kept>> {
    let Some(secret) = self.keys.read(&self.name)? else {
      return Ok(None);
    };
    let kept = serde_json::from_str(secret.reveal()).ok();
    if kept.is_none() {
      // Why would be said with a piece of what is in it.
      tracing::warn!(name = &*self.name, "what is kept of a sign-in cannot be read");
    }
    Ok(kept)
  }

  fn put(&self, kept: &Kept) -> io::Result<()> {
    let written = self.keys.write(&self.name, &Secret::new(serde_json::to_string(kept)?));
    self.tell();
    written
  }
}

/// Windows shows these names to anybody who opens its list. So the address is there without what may hold a key of the
/// person's, and the sum at the end tells apart what then looks the same.
fn name(server: &Url, client: Option<&Client>) -> String {
  let mut shown = server.clone();
  shown.set_query(None);
  shown.set_fragment(None);
  // Fails only for an address without a host, and that has nobody to sign in to.
  let _ = shown.set_password(None);
  let _ = shown.set_username("");
  let mut sum = Sha256::new();
  sum.update(server.as_str());
  if let Some(client) = client {
    sum.update([0]);
    sum.update(&client.id);
  }
  let sum: String = sum
    .finalize()
    .iter()
    .take(8)
    .map(|byte| format!("{byte:02x}"))
    .collect();
  format!("mcp/{shown} {sum}")
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn granted(lasts: Option<u64>, refresh: Option<&str>) -> Granted {
    Granted {
      access: "access".into(),
      refresh: refresh.map(Into::into),
      lasts,
      scopes: None,
    }
  }

  #[test]
  fn a_token_is_renewed_before_it_runs_out() {
    let tokens = Tokens::new(granted(Some(3600), Some("refresh")), None, 1000, USUAL);
    assert!(!tokens.is_to_renew(1000 + 3600 - EARLY - 1));
    assert!(tokens.is_to_renew(1000 + 3600 - EARLY));
    assert!(!tokens.is_over(1000 + 3599));
    assert!(tokens.is_over(1000 + 3600));
    assert_eq!(tokens.lasts(1000 + 3600), Lasts::WithoutEnd);

    // One that is short-lived is not renewed for every request.
    let tokens = Tokens::new(granted(Some(20), Some("refresh")), None, 1000, USUAL);
    assert!(!tokens.is_to_renew(1009));
    assert!(tokens.is_to_renew(1010));
  }

  #[test]
  fn a_token_that_cannot_be_renewed_is_used_to_its_end() {
    let tokens = Tokens::new(granted(Some(3600), None), None, 1000, USUAL);
    assert!(!tokens.is_to_renew(1000 + 3599));
    assert_eq!(tokens.lasts(1000 + 3599), Lasts::For(Duration::from_secs(1)));
    assert!(tokens.is_to_renew(1000 + 3600));
    assert_eq!(tokens.lasts(1000 + 3600), Lasts::NotAtAll);
    let tokens = Tokens::new(granted(None, None), None, 1000, USUAL);
    assert!(!tokens.is_to_renew(u64::MAX));
    assert_eq!(tokens.lasts(u64::MAX), Lasts::WithoutEnd);
  }

  #[test]
  fn a_token_without_an_end_is_renewed_now_and_then() {
    let tokens = Tokens::new(granted(None, None), Some("the old one"), 1000, USUAL);
    assert_eq!(tokens.refresh.as_deref(), Some("the old one"));
    assert!(!tokens.is_to_renew(1000 + USUAL.as_secs() - 1));
    assert!(tokens.is_to_renew(1000 + USUAL.as_secs()));
    assert!(!tokens.is_over(u64::MAX));
  }

  #[test]
  fn a_name_belongs_to_one_server_and_client_and_tells_no_key() {
    let url = |text: &str| Url::parse(text).unwrap();
    let client = |id: &str| Client {
      id: id.into(),
      secret: None,
      scopes: Vec::new(),
    };
    let plain = name(&url("https://mcp.example.com/mcp"), None);
    assert!(plain.starts_with("mcp/https://mcp.example.com/mcp "), "{plain}");
    let keyed = name(&url("https://me:hush@mcp.example.com/mcp?key=hush"), None);
    assert!(keyed.starts_with("mcp/https://mcp.example.com/mcp "), "{keyed}");
    let names = [
      plain,
      keyed,
      name(&url("https://mcp.example.com/other"), None),
      name(&url("https://mcp.example.com/mcp"), Some(&client("one"))),
      name(&url("https://mcp.example.com/mcp"), Some(&client("two"))),
    ];
    let different: std::collections::HashSet<_> = names.iter().collect();
    assert_eq!(different.len(), names.len());
  }
}

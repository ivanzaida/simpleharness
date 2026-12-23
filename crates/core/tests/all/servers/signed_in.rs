//! Servers that want a sign-in, with the real one behind them: who gets which token, and how often.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::post;
use futures_util::future::join_all;
use serde_json::{Value, json};
use simpleharness_core::agent::Browser;
use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::{Server, ServerPlace, ServerState, ServerStatus, Servers, SignIn, SignInError};
use simpleharness_core::secret::Secret;
use tokio::time::timeout;

use super::stand_in::{SOON, Script, Web, tool};
use super::{Chat, locked, off, open};
use crate::sign_in::{World, browse, opens};
use crate::support::keys::MemoryKeys;
use crate::support::model::serve;
use crate::support::project::{refused, succeeds};

/// A server that takes only these tokens, and says that `world` gives them out.
async fn guarded(world: &World, takes: &[&str]) -> Web {
  let web = Web::with(Script {
    tools: vec![tool("a")],
    takes: Some(Vec::new()),
    ..Script::default()
  })
  .await;
  let address = format!("http://127.0.0.1:{}/mcp", web.port);
  let resource = json!({"resource": address, "authorization_servers": [world.provider]});
  let page = "/.well-known/oauth-protected-resource/mcp";
  web.script().pages = [(page.into(), resource)].into();
  takes_only(&web, takes);
  web
}

fn takes_only(web: &Web, tokens: &[&str]) {
  web.script().takes = Some(tokens.iter().map(|token| (*token).into()).collect());
}

/// The tokens that came with these messages, in their order.
fn tokens(web: &Web, method: &str) -> Vec<String> {
  let heard = web.heard(method).into_iter();
  let token = heard.map(|heard| heard.headers.get("authorization").cloned());
  let token = token.map(|token| token.map_or(String::new(), |token| token.to_str().unwrap().into()));
  token.map(|token| token.replace("Bearer ", "")).collect()
}

fn needs_sign_in(state: &ServerState) -> bool {
  *state == ServerState::NeedsSignIn
}

/// Which of the servers the person is signed in to, in the order of the list.
fn signed_in(servers: &Servers) -> Vec<bool> {
  servers
    .states()
    .borrow()
    .iter()
    .map(|status| status.signed_in)
    .collect()
}

async fn until_signed_in(servers: &Servers, expected: &[bool]) {
  let so = |states: &Vec<ServerStatus>| {
    states
      .iter()
      .map(|status| status.signed_in)
      .eq(expected.iter().copied())
  };
  let waits = timeout(SOON, servers.states().wait_for(so)).await.is_ok();
  assert!(waits, "{:?}", servers.states().borrow());
}

async fn signs_in(servers: &Servers, name: &str) {
  let (browser, mut shown) = opens();
  let person = async { browse(shown.recv().await.unwrap()).await };
  let both = async { tokio::join!(servers.sign_in(name, &browser), person) };
  let (done, (_, page)) = timeout(SOON, both).await.expect("it ends");
  done.unwrap();
  assert!(page.contains("You are signed in"), "{page}");
}

impl Chat {
  async fn signs_in(&self) {
    signs_in(&self.servers, "web").await;
    self.ready("web").await;
  }

  async fn calls(&self) -> String {
    succeeds(self.call("web__a", json!({})).await)
  }
}

#[tokio::test]
async fn servers_are_connected_once_the_person_has_signed_in() {
  let world = World::new().await;
  let web = guarded(&world, &["access-1"]).await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.until("web", needs_sign_in).await;

  // Nobody could ever finish this one.
  let closed = Browser::new(|_| Err(io::Error::other("the window is gone")));
  let done = timeout(SOON, chat.servers.sign_in("web", &closed)).await;
  assert!(
    matches!(done, Ok(Err(SignInError::Failed(why))) if why.ends_with("the browser did not open: the window is gone.")),
  );
  assert!(needs_sign_in(&chat.servers.states().borrow()[0].state));

  chat.signs_in().await;
  assert_eq!(chat.calls().await, "a");
  assert_eq!(tokens(&web, "tools/call"), ["access-1"]);
  // It stays so after a new start of the runner.
  let again = Servers::new(chat.keys.clone());
  again.set(vec![web.server("web")]);
  let ready =
    |states: &Vec<simpleharness_core::mcp::ServerStatus>| matches!(states[0].state, ServerState::Ready { .. });
  timeout(SOON, again.states().wait_for(ready)).await.unwrap().unwrap();
  drop(again);

  chat.servers.sign_out("web").await.unwrap();
  chat.until("web", needs_sign_in).await;
  assert_eq!(world.script().revoked, ["refresh-1", "access-1"]);
  assert_eq!(chat.keys.names(), ["a key"]);
}

#[tokio::test]
async fn servers_have_a_sign_in_or_not_and_are_not_asked_for_it() {
  let world = World::new().await;
  let web = guarded(&world, &["access-1"]).await;
  let chat = Chat::new();
  // A second one at the same address has the same sign-in, and one that has a header for it has none.
  let list = |web: Server| {
    let twin = Server {
      name: "twin".into(),
      ..off(&web)
    };
    vec![web, twin]
  };
  let mut servers = list(web.server("web"));
  servers.push(off(&web.with_headers("own", vec![open("Authorization", "Basic x")])));
  chat.servers.set(servers);
  chat.until("web", needs_sign_in).await;
  assert_eq!(signed_in(&chat.servers), [false; 3]);
  chat.signs_in().await;
  until_signed_in(&chat.servers, &[true, true, false]).await;

  // The next runner finds it, also where nobody can be asked.
  let heard = web.heard("initialize").len();
  let again = Servers::new(chat.keys.clone());
  again.set(list(off(&web.server("web"))));
  until_signed_in(&again, &[true; 2]).await;
  assert_eq!((web.heard("initialize").len(), world.script().renewed), (heard, 0));

  // It neither goes nor comes back when the server is switched off and on.
  let mut states = chat.servers.states();
  for server in [off(&web.server("web")), web.server("web")] {
    chat.servers.set(vec![server]);
    assert_eq!(signed_in(&chat.servers), [true]);
  }
  chat.ready("web").await;
  assert!(states.borrow_and_update()[0].signed_in);
  chat.servers.set(vec![off(&web.server("renamed"))]);
  until_signed_in(&chat.servers, &[true]).await;
  // At another address it is no longer the same.
  let elsewhere = web.server("renamed");
  let elsewhere = match elsewhere.place.clone() {
    ServerPlace::Web {
      mut url,
      headers,
      client,
    } => {
      url.set_path("/elsewhere");
      let place = ServerPlace::Web { url, headers, client };
      off(&Server { place, ..elsewhere })
    }
    place => panic!("{place:?}"),
  };
  chat.servers.set(vec![elsewhere]);
  assert_eq!(signed_in(&chat.servers), [false]);

  chat.servers.set(list(web.server("web")));
  chat.ready("web").await;
  until_signed_in(&chat.servers, &[true; 2]).await;
  chat.servers.sign_out("web").await.unwrap();
  assert!(
    !signed_in(&chat.servers)[0],
    "whoever has waited for it knows it already"
  );
  until_signed_in(&chat.servers, &[false; 2]).await;
  until_signed_in(&again, &[false; 2]).await;
}

/// Keys that take their time, longer than anything else here.
#[derive(Default)]
struct SlowKeys(MemoryKeys);

impl Keys for SlowKeys {
  fn read(&self, name: &str) -> io::Result<Option<Secret>> {
    std::thread::sleep(Duration::from_millis(300));
    self.0.read(name)
  }

  fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
    self.0.write(name, secret)
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    self.0.remove(name)
  }
}

#[tokio::test]
async fn servers_have_a_sign_in_before_whoever_waits_for_it_goes_on() {
  let world = World::new().await;
  let web = guarded(&world, &["access-1"]).await;
  let servers = Servers::new(Arc::new(SlowKeys::default()));
  servers.set(vec![web.server("web")]);
  signs_in(&servers, "web").await;
  assert_eq!(signed_in(&servers), [true]);
  timeout(SOON, servers.sign_out("web")).await.unwrap().unwrap();
  assert_eq!(signed_in(&servers), [false]);
}

#[tokio::test]
async fn servers_lose_a_sign_in_that_is_no_longer_good() {
  let world = World::new().await;
  let web = guarded(&world, &["access-1"]).await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.until("web", needs_sign_in).await;
  chat.signs_in().await;

  // It gives no new token for the old one.
  takes_only(&web, &["access-2"]);
  world.script().instead = Some((400, json!({"error": "invalid_grant"})));
  refused(chat.call("web__a", json!({})).await, "wants the user to sign in");
  until_signed_in(&chat.servers, &[false]).await;

  // One that gives nothing to renew a token with refuses it before its time.
  world.script().instead = None;
  world.script().no_refresh = true;
  chat.signs_in().await;
  assert_eq!(chat.calls().await, "a");
  takes_only(&web, &[]);
  refused(chat.call("web__a", json!({})).await, "wants the user to sign in");
  until_signed_in(&chat.servers, &[false]).await;

  // Or the token comes to its end.
  takes_only(&web, &["access-3"]);
  world.script().lasts = json!(3);
  chat.signs_in().await;
  let over = async { while !chat.call("web__a", json!({})).await.failed {} };
  timeout(SOON, over).await.unwrap();
  until_signed_in(&chat.servers, &[false]).await;
  // The next runner does not take it for one either.
  let again = Servers::new(chat.keys.clone());
  again.set(vec![web.server("web")]);
  let mut states = again.states();
  let done = states.wait_for(|states| {
    assert!(!states[0].signed_in);
    states[0].state == ServerState::NeedsSignIn
  });
  timeout(SOON, done).await.unwrap().unwrap();

  // Somebody else forgets it: the settings do that for a server that is removed.
  world.script().no_refresh = false;
  world.script().lasts = json!(3600);
  takes_only(&web, &["access-4"]);
  chat.signs_in().await;
  let ServerPlace::Web { url, .. } = web.server("web").place else {
    panic!("it is on the web")
  };
  SignIn::new(url, None, chat.keys.clone()).sign_out().await.unwrap();
  until_signed_in(&chat.servers, &[false]).await;
}

/// Nobody asks for a token of a server that is off.
#[tokio::test]
async fn servers_that_are_off_lose_a_sign_in_when_its_time_is_over() {
  let (renews, ends) = (World::new().await, World::new().await);
  for world in [&renews, &ends] {
    world.script().lasts = json!(4);
  }
  ends.script().no_refresh = true;
  let (first, second) = (guarded(&renews, &[]).await, guarded(&ends, &[]).await);
  let servers = Servers::new(Arc::new(MemoryKeys::default()));
  servers.set(vec![off(&first.server("renews")), off(&second.server("ends"))]);
  // The one that can be renewed is as old, and stays.
  signs_in(&servers, "renews").await;
  signs_in(&servers, "ends").await;
  assert_eq!(signed_in(&servers), [true, true]);
  until_signed_in(&servers, &[true, false]).await;
  assert_eq!((renews.script().renewed, ends.script().renewed), (0, 0));
}

#[tokio::test]
async fn servers_that_refuse_a_token_before_its_time_get_a_new_one_once() {
  let world = World::new().await;
  let web = guarded(&world, &["access-1"]).await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.until("web", needs_sign_in).await;
  chat.signs_in().await;

  // Taken back at the server, an hour too early. The agent does not even notice.
  takes_only(&web, &["access-2"]);
  assert_eq!(chat.calls().await, "a");
  assert_eq!(tokens(&web, "tools/call"), ["access-1", "access-2"]);
  // And of several at the same time, one gets the new token for all.
  takes_only(&web, &["access-3"]);
  for said in join_all((0..5).map(|_| chat.calls())).await {
    assert_eq!(said, "a");
  }
  assert_eq!(world.script().renewed, 2);

  // It refuses everything, also what was given out just now. Then nobody goes on trying.
  takes_only(&web, &[]);
  let before = tokens(&web, "tools/call").len();
  refused(
    chat.call("web__a", json!({})).await,
    "The server `web` wants the user to sign in.",
  );
  assert_eq!(tokens(&web, "tools/call")[before..], ["access-3", "access-4"]);
  chat.until("web", needs_sign_in).await;
  web.hears("DELETE", 1).await;
  refused(chat.call("web__a", json!({})).await, "There is no tool `web__a`");
  assert_eq!(world.script().renewed, 3);

  takes_only(&web, &["access-5"]);
  chat.signs_in().await;
  assert_eq!(chat.calls().await, "a");
}

/// The person has signed in, and that is still good. They cannot do anything about the rest.
#[tokio::test]
async fn servers_keep_a_sign_in_that_cannot_be_renewed_just_now() {
  let world = World::new().await;
  let web = guarded(&world, &["access-1"]).await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.until("web", needs_sign_in).await;
  chat.signs_in().await;
  takes_only(&web, &["access-2"]);
  world.script().instead = Some((503, Value::Null));
  let answer = chat.call("web__a", json!({})).await;
  assert!(
    answer.text.ends_with("Try again in a moment, or go on without it."),
    "{}",
    answer.text
  );
  refused(
    answer,
    "127.0.0.1 did not answer as it should (503 Service Unavailable).",
  );
  assert_eq!(signed_in(&chat.servers), [true]);
  assert!(matches!(
    chat.servers.states().borrow()[0].state,
    ServerState::Ready { .. }
  ));
  world.script().instead = None;
  assert_eq!(chat.calls().await, "a");

  // Here only they can help.
  takes_only(&web, &["access-3"]);
  world.script().instead = Some((400, json!({"error": "invalid_grant"})));
  refused(chat.call("web__a", json!({})).await, "wants the user to sign in");
  chat.until("web", needs_sign_in).await;
}

#[tokio::test]
async fn servers_are_signed_out_of_although_nobody_answers() {
  let world = World::new().await;
  let silent = post(async || std::future::pending::<()>().await);
  let (silent, _served) = serve(Router::new().route("/revoke", silent)).await;
  world.set("revocation_endpoint", json!(format!("{silent}/revoke")));
  let web = guarded(&world, &["access-1"]).await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.until("web", needs_sign_in).await;
  chat.signs_in().await;
  let signs_out = chat.servers.sign_out("web");
  let gone = async {
    // At once, while the server is still being told.
    chat.until("web", needs_sign_in).await;
    assert_eq!(chat.keys.names(), ["a key"]);
  };
  let calls = async {
    let answer = loop {
      let answer = chat.call("web__a", json!({})).await;
      if answer.failed {
        break answer;
      }
    };
    refused(answer, "wants the user to sign in");
  };
  let (done, ..) = timeout(SOON, async { tokio::join!(signs_out, gone, calls) })
    .await
    .expect("it ends");
  done.unwrap();
}

/// In the settings nothing has changed then: the key has the same name as before.
#[tokio::test(flavor = "multi_thread")]
async fn servers_get_a_key_that_was_replaced_from_the_next_call_on() {
  let web = Web::start(&["a"]).await;
  let chat = Chat::new();
  let server = web.with_headers("web", vec![locked("X-Key")]);
  chat.servers.set(vec![server.clone()]);
  chat.ready("web").await;
  for number in 0..30 {
    let key = format!("the-new-key-{number}");
    chat.keys.write("a key", &Secret::new(&key)).unwrap();
    // Nothing is new in the list.
    chat.servers.set(vec![server.clone()]);
    chat.servers.reconnect("web");
    let before = web.heard("tools/call").len();
    // While it is being connected a call is refused, and goes to nobody.
    let calls = async {
      loop {
        let answer = chat.call("web__a", json!({})).await;
        match answer.failed {
          true => refused(answer, "is being connected"),
          false => break,
        }
        tokio::task::yield_now().await;
      }
    };
    timeout(SOON, calls).await.unwrap();
    let heard = web.heard("tools/call");
    let keys: Vec<_> = heard[before..].iter().map(|heard| &heard.headers["x-key"]).collect();
    assert_eq!(keys, [&*key], "{number}");
  }
}

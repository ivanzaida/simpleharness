use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use axum::http::header::CONTENT_TYPE;
use axum::middleware::{Next, from_fn};
use axum::response::IntoResponse;
use rmcp::model::{
  CallToolRequestParams, CallToolResult, ContentBlock, JsonObject, ListToolsResult, PaginatedRequestParams,
  ProtocolVersion, ServerCapabilities, ServerConfig, SubscriptionFilter, Tool,
};
use rmcp::service::{RequestContext, RoleServer, SubscriptionContext};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, ServerHandler};
use serde_json::json;
use simpleharness_core::mcp::{Server, ServerPlace};
use tokio::sync::{Notify, watch};
use tokio::time::{sleep, timeout};
use tokio_util::task::AbortOnDropHandle;

use super::words::told;
use super::{Chat, SOON};
use crate::support::model::serve;
use crate::support::project::{refused, succeeds};

#[derive(Clone, Default)]
struct Modern {
  tools: Arc<Mutex<Vec<&'static str>>>,
  words: Arc<Mutex<&'static str>>,
  news: Arc<Notify>,
  listed: Arc<watch::Sender<usize>>,
  is_quiet: bool,
  hangs_up: Arc<Notify>,
  breaks_off: Arc<AtomicBool>,
  begun: Arc<Notify>,
  goes_on: Arc<Notify>,
}

impl Modern {
  fn has(&self, tools: &[&'static str], words: &'static str) {
    *self.tools.lock().unwrap() = tools.to_vec();
    *self.words.lock().unwrap() = words;
  }

  async fn serve(&self) -> (Server, AbortOnDropHandle<()>) {
    let door = self.clone();
    let service = StreamableHttpService::new(
      move || Ok(door.clone()),
      Arc::new(LocalSessionManager::default()),
      StreamableHttpServerConfig::default(),
    );
    let breaks_off = self.breaks_off.clone();
    let answer = move |request: Request, next: Next| {
      let is_broken = breaks_off.swap(false, Ordering::Relaxed);
      async move {
        match is_broken {
          true => ([(CONTENT_TYPE, "text/event-stream")], "").into_response(),
          false => next.run(request).await,
        }
      }
    };
    let router = Router::new().route_service("/mcp", service).layer(from_fn(answer));
    let (url, served) = serve(router).await;
    let server = Server {
      name: "new".into(),
      on: true,
      place: ServerPlace::Web {
        url: format!("{url}/mcp").parse().unwrap(),
        headers: Vec::new(),
        client: None,
      },
      timeout: SOON,
    };
    (server, served)
  }
}

impl ServerHandler for Modern {
  fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
    Cow::Borrowed(&[ProtocolVersion::V_2026_07_28])
  }

  fn get_info(&self) -> ServerConfig {
    let mut capabilities = ServerCapabilities::builder().enable_tools().build();
    capabilities.tools.as_mut().unwrap().list_changed = Some(!self.is_quiet);
    ServerConfig::new(capabilities).with_instructions(*self.words.lock().unwrap())
  }

  fn accepted_subscription_filter(&self, requested: &SubscriptionFilter) -> Option<SubscriptionFilter> {
    Some(requested.supported_by(&self.get_info().capabilities))
  }

  async fn list_tools(
    &self,
    _: Option<PaginatedRequestParams>,
    _: RequestContext<RoleServer>,
  ) -> Result<ListToolsResult, ErrorData> {
    let tools = self.tools.lock().unwrap().clone();
    self.listed.send_modify(|times| *times += 1);
    let tools = tools
      .into_iter()
      .map(|name| Tool::new(name, "Does it.", JsonObject::new()));
    Ok(ListToolsResult::with_all_items(tools.collect()))
  }

  async fn call_tool(
    &self,
    request: CallToolRequestParams,
    _: RequestContext<RoleServer>,
  ) -> Result<rmcp::model::CallToolResponse, ErrorData> {
    if request.name == "long" {
      self.begun.notify_one();
      self.goes_on.notified().await;
    }
    Ok(CallToolResult::success(vec![ContentBlock::text(request.name.to_string())]).into())
  }

  async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
    loop {
      tokio::select! {
        () = context.cancelled() => return Ok(()),
        () = self.hangs_up.notified() => return Ok(()),
        () = self.news.notified() => {
          let _ = context.sink().notify_tool_list_changed().await;
        }
      }
    }
  }
}

#[tokio::test]
async fn servers_may_speak_only_the_newest_protocol() {
  let modern = Modern::default();
  modern.has(&["one"], "Take `one` first.");
  let (server, _served) = modern.serve().await;
  let chat = Chat::new();
  chat.servers.set(vec![server]);
  assert_eq!(chat.ready("new").await, ["one"]);
  assert_eq!(succeeds(chat.call("new__one", json!({})).await), "one");
  let words = told(&chat);
  assert!(words.ends_with("\n\n> Take `one` first."), "{words}");

  modern.tools.lock().unwrap().push("two");
  modern.news.notify_one();
  chat.tools_are("new", &["one", "two"]).await;
}

#[tokio::test]
async fn servers_without_a_session_are_heard_anew_once_they_were_gone() {
  // One that tells news is asked for its tools once more as soon as somebody listens.
  for (is_quiet, asked) in [(false, 2), (true, 1)] {
    let modern = Modern {
      is_quiet,
      ..Modern::default()
    };
    modern.has(&["one"], "Take `one` first.");
    let (server, _served) = modern.serve().await;
    let chat = Chat::new();
    chat.servers.set(vec![server]);
    assert_eq!(chat.ready("new").await, ["one"]);
    let mut listed = modern.listed.subscribe();
    let all_asked = timeout(SOON, listed.wait_for(|times| *times == asked)).await;
    all_asked.expect("the last look at its tools").unwrap();

    modern.has(&["two"], "Take `two` first.");
    if is_quiet {
      modern.breaks_off.store(true, Ordering::Relaxed);
      refused(chat.call("new__one", json!({})).await, "was gone before it answered");
    } else {
      modern.hangs_up.notify_one();
    }
    chat.tools_are("new", &["two"]).await;
    let words = told(&chat);
    assert!(words.ends_with("\n\n> Take `two` first."), "{words}");
  }
}

#[tokio::test]
async fn servers_that_a_long_call_kept_from_being_heard_anew_are_heard_after_it() {
  let modern = Modern::default();
  modern.has(&["long"], "Take `long` first.");
  let (server, _served) = modern.serve().await;
  let chat = Chat::new();
  chat.servers.set(vec![server]);
  assert_eq!(chat.ready("new").await, ["long"]);
  let mut listed = modern.listed.subscribe();
  let all_asked = timeout(SOON, listed.wait_for(|times| *times == 2)).await;
  all_asked.expect("the last look at its tools").unwrap();

  let started_again_meanwhile = async {
    modern.begun.notified().await;
    modern.has(&["two"], "Take `two` first.");
    modern.hangs_up.notify_one();
    chat.tools_are("new", &["two"]).await;
    let words = told(&chat);
    assert!(words.ends_with("\n\n> Take `long` first."), "{words}");
    modern.goes_on.notify_one();
  };
  let (answer, ()) = tokio::join!(chat.call("new__long", json!({})), started_again_meanwhile);
  succeeds(answer);
  let is_heard = async {
    while !told(&chat).ends_with("\n\n> Take `two` first.") {
      sleep(Duration::from_millis(20)).await;
    }
  };
  timeout(SOON, is_heard).await.expect("the new words");
}

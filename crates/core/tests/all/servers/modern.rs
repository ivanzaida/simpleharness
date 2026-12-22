//! A server that only speaks the protocol of 2026-07-28, which has another greeting and tells its news in another way.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use axum::Router;
use rmcp::model::{
  CallToolRequestParams, CallToolResult, ContentBlock, JsonObject, ListToolsResult, PaginatedRequestParams,
  ProtocolVersion, ServerCapabilities, ServerConfig, SubscriptionFilter, Tool,
};
use rmcp::service::{RequestContext, RoleServer, SubscriptionContext};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, ServerHandler};
use serde_json::json;
use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::{Server, ServerPlace};
use simpleharness_core::secret::Secret;
use tokio::sync::Notify;

use super::{Chat, SOON, locked};
use crate::support::model::serve;
use crate::support::project::succeeds;

#[derive(Clone, Default)]
struct Modern {
  tools: Arc<Mutex<Vec<&'static str>>>,
  news: Arc<Notify>,
}

impl ServerHandler for Modern {
  fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
    Cow::Borrowed(&[ProtocolVersion::V_2026_07_28])
  }

  fn get_info(&self) -> ServerConfig {
    let capabilities = ServerCapabilities::builder().enable_tools().enable_tool_list_changed();
    ServerConfig::new(capabilities.build())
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
    Ok(CallToolResult::success(vec![ContentBlock::text(request.name.to_string())]).into())
  }

  async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
    loop {
      tokio::select! {
        () = context.cancelled() => return Ok(()),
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
  modern.tools.lock().unwrap().push("one");
  let door = modern.clone();
  let service = StreamableHttpService::new(
    move || Ok(door.clone()),
    Arc::new(LocalSessionManager::default()),
    StreamableHttpServerConfig::default(),
  );
  let (url, _served) = serve(Router::new().route_service("/mcp", service)).await;
  let chat = Chat::new();
  // Also the word of a tool may be locked. Such a server compares the name in the message with the one in a header.
  chat.keys.write("a key", &Secret::new("three")).unwrap();
  chat.servers.set(vec![Server {
    name: "new".into(),
    on: true,
    place: ServerPlace::Web {
      url: format!("{url}/mcp").parse().unwrap(),
      headers: vec![locked("X-Key")],
      client: None,
    },
    timeout: SOON,
  }]);
  assert_eq!(chat.ready("new").await, ["one"]);
  assert_eq!(succeeds(chat.call("new__one", json!({})).await), "one");

  modern.tools.lock().unwrap().push("three_times");
  modern.news.notify_one();
  chat.tools_are("new", &["one", "[hidden]_times"]).await;
  let answer = chat.call("new___hidden__times", json!({})).await;
  assert_eq!(succeeds(answer), "[hidden]_times");
}

use std::borrow::Cow;
use std::io;
use std::iter;
use std::net::Ipv4Addr;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::{FutureExt, StreamExt};
use rmcp::model::{
  CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult, MetaObject,
  PaginatedRequestParams, ProtocolVersion, RequestMetaObject, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
  object,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::agent::ToolAccess;
use crate::halves;
use crate::secret::Secret;
use crate::tools::delegate::runs_beside_others;
use crate::tools::{ToolAnswer, ToolCall, Toolbox};

/// Without it Claude Code 2.1.312 gives its model the path of a file instead of an answer above some 48,000 characters,
/// and the model has no tool that could open it.
const LONGEST_ANSWER: u32 = 500_000;

/// Where Claude Code 2.1.312 tells which step of its turn a call is. Codex 0.164.0 has no such thing: its `itemId` is
/// the same for all calls of one script.
const STEP_ID: &str = "claudecode/toolUseId";
const LONGEST_ID: usize = 200;

/// Dropping it closes it, and gives up the calls that are still running.
pub struct ToolServer {
  access: ToolAccess,
  _open: DropGuard,
}

impl ToolServer {
  pub async fn start(tools: Arc<dyn Toolbox>, agent: &str) -> io::Result<Self> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let mut token = [0; 32];
    getrandom::fill(&mut token).map_err(io::Error::other)?;
    let token: String = token.iter().map(|byte| format!("{byte:02x}")).collect();

    let closed = CancellationToken::new();
    let door = Door {
      tools,
      agent: agent.into(),
    };
    let mut sessions = LocalSessionManager::default();
    // An agent may think for longer than the five minutes after which rmcp forgets it. Ours end with the token below.
    sessions.session_config.keep_alive = None;
    // Without this a client that lost its connection would come back for the answer. We give up its call instead.
    sessions.session_config.sse_retry = None;
    let settings = StreamableHttpServerConfig::default()
      .with_sse_retry(None)
      .with_allowed_hosts([address.to_string()])
      // With no origin allowed, every request that a web page makes is refused.
      .enforce_origin_validation()
      .with_cancellation_token(closed.clone());
    let longest = settings.max_request_body_bytes;
    let mcp = StreamableHttpService::new(move || Ok(door.clone()), Arc::new(sessions), settings);
    let token = Secret::new(token);
    let router = Router::new()
      .route_service("/mcp", mcp)
      .layer(middleware::from_fn_with_state(longest, mend))
      .layer(middleware::from_fn_with_state(token.clone(), admit));

    let served = axum::serve(listener, router).with_graceful_shutdown(closed.clone().cancelled_owned());
    tokio::spawn(served.into_future());

    Ok(Self {
      access: ToolAccess {
        url: format!("http://{address}/mcp"),
        token,
      },
      _open: closed.drop_guard(),
    })
  }

  pub fn access(&self) -> &ToolAccess {
    &self.access
  }
}

#[derive(Clone)]
struct Gone(CancellationToken);

async fn admit(State(token): State<Secret>, mut request: Request, next: Next) -> Response {
  let given = request.headers().get(header::AUTHORIZATION).map(HeaderValue::as_bytes);
  let given = given.and_then(|given| given.strip_prefix(b"Bearer "));
  if !given.is_some_and(|given| is_same(given, token.reveal().as_bytes())) {
    return StatusCode::UNAUTHORIZED.into_response();
  }
  // rmcp keeps a call running when its client is gone, for it could come back for the answer. An edit nobody waits for
  // must not happen, so the call gets to know when its response is dropped.
  let gone = CancellationToken::new();
  request.extensions_mut().insert(Gone(gone.clone()));
  let listening = gone.drop_guard();
  next.run(request).await.map(|body| {
    Body::from_stream(body.into_data_stream().inspect(move |_| {
      let _ = &listening;
    }))
  })
}

/// Claude Code 2.1.312 sends half an emoji on as its model wrote it, and rmcp would then read nothing of the request.
async fn mend(State(longest): State<usize>, request: Request, next: Next) -> Response {
  let (head, body) = request.into_parts();
  let Ok(body) = to_bytes(body, longest).await else {
    let refusal = format!("A call has at most {longest} bytes. Do it in several smaller ones.");
    return (StatusCode::PAYLOAD_TOO_LARGE, refusal).into_response();
  };
  let mended = str::from_utf8(&body).ok().and_then(halves::mended);
  let body = mended.map_or_else(|| Body::from(body), Body::from);
  next.run(Request::from_parts(head, body)).await
}

/// Looks at every byte, so that the time does not tell how much of a guess was right. The length is no secret.
fn is_same(given: &[u8], token: &[u8]) -> bool {
  let different = given.iter().zip(token).fold(0, |different, (a, b)| different | (a ^ b));
  given.len() == token.len() && std::hint::black_box(different) == 0
}

fn step_id(meta: &RequestMetaObject) -> Option<String> {
  let told = meta.0.0.get(STEP_ID)?.as_str()?;
  let is_id = !told.trim().is_empty() && told.len() <= LONGEST_ID;
  is_id.then(|| told.to_owned())
}

#[derive(Clone)]
struct Door {
  tools: Arc<dyn Toolbox>,
  agent: Arc<str>,
}

impl ServerHandler for Door {
  fn get_info(&self) -> ServerConfig {
    ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
      .with_server_info(Implementation::new(ToolAccess::SERVER, env!("CARGO_PKG_VERSION")))
  }

  /// Not the newest, 2026-07-28: there rmcp sends nothing at all until the tool has answered, and a client that waits
  /// for an approval would take the connection for dead.
  fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
    Cow::Borrowed(ProtocolVersion::known_up_to(&ProtocolVersion::LATEST_WITH_INITIALIZE))
  }

  async fn list_tools(
    &self,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
  ) -> Result<ListToolsResult, ErrorData> {
    let meta = MetaObject(object(json!({"anthropic/maxResultSizeChars": LONGEST_ANSWER})));
    let tools = self.tools.definitions().into_iter().map(|tool| {
      let is_beside = runs_beside_others(&tool.name);
      let told = Tool::new(tool.name, tool.description, object(tool.parameters)).with_meta(meta.clone());
      match is_beside {
        true => told.with_annotations(ToolAnnotations::new().read_only(true)),
        false => told,
      }
    });
    Ok(ListToolsResult::with_all_items(tools.collect()))
  }

  async fn call_tool(
    &self,
    request: CallToolRequestParams,
    context: RequestContext<RoleServer>,
  ) -> Result<CallToolResponse, ErrorData> {
    let head = context.extensions.get::<Parts>();
    let Some(Gone(gone)) = head.and_then(|head| head.extensions.get()).cloned() else {
      return Err(ErrorData::internal_error(
        "the request did not come through the door",
        None,
      ));
    };
    let call = ToolCall {
      id: step_id(&context.meta).unwrap_or_else(|| context.id.to_string()),
      tool: request.name.into_owned(),
      arguments: Value::Object(request.arguments.unwrap_or_default()),
    };
    // rmcp would lose a panic and leave the agent waiting for an answer.
    let call = AssertUnwindSafe(async { self.tools.call(&self.agent, call).await }).catch_unwind();
    // Leaving the `select!` drops the call.
    let given_up = || Err(ErrorData::internal_error("the call was given up", None));
    let answer = tokio::select! {
      biased;
      () = context.ct.cancelled() => return given_up(),
      () = gone.cancelled() => return given_up(),
      answer = call => answer
        .unwrap_or_else(|_| ToolAnswer::failed("The tool stopped because of a fault in simpleharness.")),
    };
    let images = answer
      .images
      .iter()
      .map(|image| ContentBlock::image(BASE64_STANDARD.encode(&image.bytes), &image.media_type));
    let content = iter::once(ContentBlock::text(answer.text)).chain(images).collect();
    Ok(match answer.failed {
      false => CallToolResult::success(content).into(),
      true => CallToolResult::error(content).into(),
    })
  }
}

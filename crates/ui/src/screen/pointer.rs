use std::thread;
use std::time::{Duration, Instant};

use lurq::core::{ElementRect, ElementRef as Element, NodeId};
use lurq::mcp::rmcp::serve_server;
use lurq::mcp::{McpConfig, McpHandle, McpService};
use lurq::node::{CursorIcon, ElementRef};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex, split};

use super::Screen;

const ACROSS: [f32; 3] = [0.5, 0.05, 0.95];

/// Also one that hears a click only to keep it from what is around it.
#[derive(Clone, Debug)]
pub struct Control {
  pub role: String,
  pub name: String,
  pub id: String,
  pub is_field: bool,
  pub is_unavailable: bool,
  element: NodeId,
  around: NodeId,
  inside: Vec<NodeId>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointed {
  pub cursor: CursorIcon,
  pub is_disabled: bool,
}

impl Screen {
  pub fn cursor(&self) -> CursorIcon {
    self.tree.cursor()
  }

  /// Only the tools that lurq has for a model tell what hears a click. Text that can be selected does as well, and a button that
  /// stays without a press to keep the focus: both are left out.
  #[track_caller]
  pub fn controls(&mut self) -> Vec<Control> {
    self.turn();
    let tools = self.tree.enable_mcp(McpConfig::new().hosted());
    let all = json!({"max_depth": 1000, "max_nodes": 5000});
    let told = self.asks_lurq(&tools, "lurq_inspect", all);
    self.tree.shutdown_mcp();
    assert_eq!(told["truncated"], false, "there is more on the screen than lurq tells");
    let mut controls = Vec::new();
    if let Some(root) = self.tree.root() {
      gather(root, root.node_id(), &told["tree"], &mut controls);
    }
    controls
  }

  #[track_caller]
  pub(super) fn asks_lurq(&mut self, tools: &McpHandle, tool: &'static str, arguments: Value) -> Value {
    let call = json!({"name": tool, "arguments": arguments});
    let asked = self.backstage.runtime().spawn(calls(tools.service(), call));
    let began = Instant::now();
    while !asked.is_finished() {
      self.tree.drain_mcp_requests(&mut self.app);
      self.backstage.is_patient(began, tool);
      thread::sleep(Duration::from_millis(1));
    }
    self.backstage.block_on(asked).expect("lurq answers")
  }

  /// Without the places that belong to another control in it, are cut off or lie under something.
  pub fn points_at(&mut self, control: &Control) -> Vec<Pointed> {
    let Some(whole) = self.part(control.element).map(|element| element.bounds()) else {
      return Vec::new();
    };
    let inside = control.inside.iter().filter_map(|inside| self.part(*inside));
    let inside: Vec<_> = inside.map(|inside| inside.bounds()).collect();
    let y = whole.y + whole.height / 2.0;
    let places = ACROSS.map(|across| whole.x + whole.width * across).into_iter();
    let own = places.filter(|x| !inside.iter().any(|inside| is_in(inside, *x, y)));
    own.filter_map(|x| self.points_at_place(control, x, y)).collect()
  }

  fn points_at_place(&mut self, control: &Control, x: f32, y: f32) -> Option<Pointed> {
    self.hover_at(x, y);
    let [is_hovered, is_around_hovered] = self.are_hovered([control.element, control.around], (x, y));
    // What is disabled leaves the pointer to what it stands in.
    (is_hovered || is_around_hovered).then(|| Pointed {
      cursor: self.cursor(),
      is_disabled: !is_hovered,
    })
  }

  fn are_hovered<const N: usize>(&mut self, elements: [NodeId; N], (x, y): (f32, f32)) -> [bool; N] {
    // Only what somebody has asked for hears that it is hovered, and forgets it when it is rendered again.
    for element in elements {
      self.part(element);
    }
    self.tree.mouse_leave_window();
    self.tree.mouse_move(x, y);
    elements.map(|element| self.part(element).is_some_and(|element| element.hovered()))
  }

  /// Not while it is dimmed, or while something lies over it.
  #[track_caller]
  pub fn takes_a_press(&mut self, id: &str) -> bool {
    if !self.is_there(id) {
      return false;
    }
    self.hover(id);
    let at = self.bounds(id).center();
    let Some(element) = self.found(id).map(|element| element.node_id()) else {
      return false;
    };
    let [is_hovered] = self.are_hovered([element], at);
    is_hovered
  }

  fn part(&mut self, element: NodeId) -> Option<Element> {
    self.tree.find_element(|other| other.node_id() == element)
  }
}

fn is_in(bounds: &ElementRect, x: f32, y: f32) -> bool {
  (bounds.x..bounds.x + bounds.width).contains(&x) && (bounds.y..bounds.y + bounds.height).contains(&y)
}

async fn calls(tools: McpService, call: Value) -> Value {
  let (own, other) = duplex(1 << 16);
  tokio::spawn(async move {
    let serving = serve_server(tools, other).await.expect("the tools begin");
    let _ = serving.waiting().await;
  });
  let (hears, mut says) = split(own);
  let mut hears = BufReader::new(hears).lines();
  let client =
    json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "screen", "version": "0"}});
  let mut told = Value::Null;
  for (id, method, params) in [
    (Some(1), "initialize", client),
    (None, "notifications/initialized", json!({})),
    (Some(2), "tools/call", call),
  ] {
    let mut asks = json!({"jsonrpc": "2.0", "method": method, "params": params});
    if let Some(id) = id {
      asks["id"] = json!(id);
    }
    says
      .write_all(format!("{asks}\n").as_bytes())
      .await
      .expect("the tools hear");
    if id.is_some() {
      let line = hears
        .next_line()
        .await
        .expect("the tools answer")
        .expect("the tools answer");
      told = serde_json::from_str(&line).expect("the tools answer in JSON");
    }
  }
  told["result"]["structuredContent"].take()
}

fn gather(element: ElementRef<'_>, around: NodeId, told: &Value, controls: &mut Vec<Control>) {
  let (at, none) = (controls.len(), Vec::new());
  let says = |name: &str| told[name].as_str().unwrap_or_default().to_owned();
  let all = |name: &str| told[name].as_array().unwrap_or(&none);
  let is_control = all("actions").iter().any(|action| action == "invoke")
    && ["document", "group"].iter().all(|role| told["role"] != *role);
  if is_control {
    controls.push(Control {
      role: says("role"),
      name: says("name"),
      id: says("id"),
      is_field: told["state"]["value"].is_string(),
      is_unavailable: (all("attrs").iter())
        .any(|own| own[0] == "a11y_busy" || own[0] == "a11y_disabled" && own[1] == "true"),
      element: element.node_id(),
      around,
      inside: Vec::new(),
    });
  }
  let (children, told) = (element.children(), all("children"));
  assert_eq!(
    children.len(),
    told.len(),
    "lurq keeps to itself what is in {}",
    says("role")
  );
  for (child, told) in children.iter().zip(told) {
    gather(child, element.node_id(), told, controls);
  }
  if is_control {
    let inside = controls[at + 1..].iter().map(|inside| inside.element).collect();
    controls[at].inside = inside;
  }
}

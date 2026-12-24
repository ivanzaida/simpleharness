use std::mem::{self, Discriminant};
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::node::padding::Padding;
use lurq::ui::{Button, ButtonPart, Recipe};

use super::{ALL, OnPress, Press, folding};
use crate::accounts::Becomes;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::in_one_line;
use crate::rows::{badge, card, card_heading, help, row};
use crate::theme::{Shade, Space, Type};
use crate::words;

#[derive(Clone)]
pub struct Servers {
  /// Those that need the person have to come first, for the others can be hidden.
  pub servers: Arc<[Server]>,
  pub is_open: Signal<bool>,
  pub on_press: OnPress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
  pub name: Arc<str>,
  pub state: ServerState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerState {
  Works,
  Connects,
  NeedsSignIn { why: Option<Arc<str>> },
  WaitsForBrowser,
  Failed { why: Option<Arc<str>> },
}

impl PartialEq for Servers {
  fn eq(&self, other: &Self) -> bool {
    self.servers == other.servers
      && self.is_open.id() == other.is_open.id()
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Servers> for Element {
  fn from(card: Servers) -> Self {
    Element::component_keyed::<ServersCard>("servers", card)
  }
}

struct ServersCard;

impl Component for ServersCard {
  type Props = Servers;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Servers {
      servers,
      is_open,
      on_press,
    } = ctx.props::<Servers>().clone();
    let shown = |server: &Server| Shown {
      server: server.clone(),
      on_press: on_press.clone(),
    };
    let rows = servers.iter().map(shown);
    let rows = rows
      .map(|row| Element::component_keyed::<ServerRow>(row.server.name.clone(), row))
      .collect();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let opens = keys.presses().once("servers", move || on_press(Press::Servers));
    let heading = card_heading(&words.t("common.mcp_servers"))
      .id("servers")
      .opens()
      .on_click(opens);
    card()
      .child(heading)
      .child(folding(ctx, "more-servers", &is_open, rows))
  }
}

#[derive(Clone)]
struct Shown {
  server: Server,
  on_press: OnPress,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    self.server == other.server && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct ServerRow {
  row: ElementRef,
  helps: Becomes<Discriminant<ServerState>>,
}

impl Component for ServerRow {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self {
      row: ElementRef::new(),
      helps: Becomes::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown { server, on_press } = ctx.props::<Shown>().clone();
    let words = Words::of(ctx);
    let has_button = !matches!(server.state, ServerState::Works | ServerState::Connects);
    let now = has_button.then(|| mem::discriminant(&server.state));
    self.helps.hands_on_the_focus(ctx, now, &self.row);
    let marked = |button: Button| Row::new().ref_element(self.helps.at.clone()).child(button);
    let name = &server.name;
    let keys = Keys::of(ctx);
    let once = |id: String, press: Press| {
      let on_press = on_press.clone();
      keys.presses().once(&id, move || on_press(press.clone()))
    };
    let id = |what: &str| format!("{what}-{name}");
    let shown = in_one_line(name);
    let line = row(&shown)
      .id(id("server"))
      .leading(badge(&shown))
      .on_click(once(id("server"), Press::Servers));
    let (line, says) = match &server.state {
      ServerState::Works => (line, None),
      ServerState::Connects => (line.running(true), None),
      ServerState::NeedsSignIn { why } => {
        let sign_in = helps(&words.t("common.sign_in"), Shade::Attention)
          .id(id("sign-in"))
          .on_click(once(id("sign-in"), Press::SignIn(name.clone())));
        (line.control(marked(sign_in)), why.as_deref().map(words::sentence))
      }
      ServerState::WaitsForBrowser => {
        let cancel = helps(&words.t("common.cancel"), Shade::Soft)
          .id(id("cancel"))
          .on_click(once(id("cancel"), Press::Cancel(name.clone())));
        let says = words.t("common.waiting_for_browser").to_string();
        (line.running(true).control(marked(cancel)), Some(says))
      }
      ServerState::Failed { why } => {
        let reconnect = helps(&words.t("common.reconnect"), Shade::Attention)
          .id(id("reconnect"))
          .on_click(once(id("reconnect"), Press::Reconnect(name.clone())));
        (line.control(marked(reconnect)), why.as_deref().map(words::sentence))
      }
    };
    let below = says.filter(|says| !says.is_empty()).map(|says| {
      let begins = 2.0 * Space::Sm.px() + Space::Lg.px();
      let shade = match server.state {
        ServerState::WaitsForBrowser => Shade::Soft,
        _ => Shade::Attention,
      };
      Row::new()
        .width(ALL)
        .id(format!("server-{name}-says"))
        .padding(Padding::new().left(begins).right(Space::Sm).bottom(Space::Xs))
        .child(
          Text::new(&says)
            .variant(Type::Caption.wrapped())
            .color(shade)
            .flex_shrink(1.0),
        )
    });
    Column::new()
      .ref_element(self.row.clone())
      .child(line)
      .with_children(below)
  }
}

/// The words end where the notes of the other rows do, so there is no room for a ground under the pointer.
pub(super) fn helps(label: &str, shade: Shade) -> Button {
  const NOTHING: Color = Color::new(0, 0, 0, 0);
  let words = Recipe::new()
    .base(ButtonPart::Root, |style| style.padding_x(0.0).foreground(shade))
    .base(ButtonPart::Label, |style| style.typography(Type::Label))
    .hovered(ButtonPart::Root, |style| {
      style.background(NOTHING).foreground(Shade::Text)
    })
    .pressed(ButtonPart::Root, |style| style.veil(NOTHING));
  help(label).rules(&words)
}

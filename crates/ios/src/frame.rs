use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::window::AppEvent;
use lurq::components::{NavigationItem, Router, StackOutlet, StackOutletProps};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::router::{RouterHandle, Routes};
use simpleharness_ui::dialogs::{Dialog, Dialogs, Opened};
use simpleharness_ui::keys::Keys;
use simpleharness_ui::reply::NoPagesBeside;
use simpleharness_ui::theme::Shade;

use crate::phone::{Connection, Phone};
use crate::screens::by_hand::ByHand;
use crate::screens::chat::ChatScreen;
use crate::screens::chats::Chats;
use crate::screens::connect::Connect;
use crate::screens::connecting::{ConnectingScreen, Failed, NoCamera};
use crate::screens::scan::Scan;
use crate::screens::search::Search;
use crate::screens::settings::Settings;

/// The parts of the desktop ask which one of these is in front. A sheet of the phone is none.
#[derive(Clone, PartialEq)]
enum NoDialog {}

impl Dialog for NoDialog {
  fn draw(_: &mut Ctx, _: Opened<Self>) -> Element {
    Element::new()
  }
}

pub struct Frame;

impl Component for Frame {
  type Props = Connection;

  fn create(ctx: &mut Ctx) -> Self {
    let connection = ctx.props::<Connection>().clone();
    ctx.provide(connection.around.clock.clone());
    ctx.provide(Keys::new(Dialogs::<NoDialog>::default(), Signal::new(true)));
    ctx.provide(NoPagesBeside);
    ctx.window().on_app_event(move |event| {
      // While the app was away the system has closed its connections without a word.
      if matches!(event, AppEvent::Foreground)
        && let Some(phone) = connection.phone.get_untracked()
      {
        phone.tries_again();
      }
    });
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let connection = ctx.props::<Connection>().clone();
    match connection.phone.get() {
      Some(phone) => ctx.mount_keyed::<Connected>("connected", phone),
      None => ctx.mount_keyed::<Before>("before", connection),
    }
  }
}

struct Before(RouterHandle);

impl Component for Before {
  type Props = Connection;

  fn create(ctx: &mut Ctx) -> Self {
    let connection = ctx.props::<Connection>().clone();
    let [first_of_all, scan, no_camera, by_hand, connecting, failed] = std::array::from_fn(|_| connection.clone());
    let routes = Routes::new().layout("/", outlet, move |inside| {
      inside
        .route("/", move |ctx| ctx.mount::<Connect>(first_of_all.clone()))
        .route("/scan", move |ctx| swiped_back::<Scan>(ctx, scan.clone()))
        .route("/no-camera", move |ctx| swiped_back::<NoCamera>(ctx, no_camera.clone()))
        .route("/by-hand", move |ctx| swiped_back::<ByHand>(ctx, by_hand.clone()))
        .route("/connecting", move |ctx| {
          swiped_back::<ConnectingScreen>(ctx, connecting.clone())
        })
        .route("/failed", move |ctx| swiped_back::<Failed>(ctx, failed.clone()))
    });
    Self(first(ctx, routes))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Router::mount(ctx, self.0.clone())
  }
}

struct Connected(RouterHandle);

impl Component for Connected {
  type Props = Phone;

  fn create(ctx: &mut Ctx) -> Self {
    let phone = ctx.props::<Phone>().clone();
    let [chats, search, chat, settings] = std::array::from_fn(|_| phone.clone());
    let routes = Routes::new().layout("/", outlet, move |inside| {
      inside
        .route("/", move |ctx| ctx.mount::<Chats>(chats.clone()))
        .route("/search", move |ctx| swiped_back::<Search>(ctx, search.clone()))
        .route("/chat/:computer/:id", move |ctx| shown(ctx, &chat))
        .route("/settings", move |ctx| swiped_back::<Settings>(ctx, settings.clone()))
    });
    Self(first(ctx, routes))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Router::mount(ctx, self.0.clone())
  }
}

pub fn path_of(computer: &str, chat: u64) -> String {
  format!("/chat/{computer}/{chat}")
}

fn shown(ctx: &mut Ctx, phone: &Phone) -> Element {
  let params = ctx.route_params();
  let id = params.get("id").and_then(|id| id.parse().ok());
  let computer = params.get("computer").and_then(|id| phone.computer(id));
  let (Some(id), Some(computer)) = (id, computer) else {
    return Element::new();
  };
  can_be_swiped_back(ctx);
  ctx.mount_keyed::<ChatScreen>(&path_of(&computer.id, id), phone.here(&computer, id))
}

fn swiped_back<C: Component>(ctx: &mut Ctx, props: C::Props) -> Element {
  can_be_swiped_back(ctx);
  ctx.mount::<C>(props)
}

/// lurq lets a finger take back only a screen that has said something of itself, although it promises it for all.
fn can_be_swiped_back(ctx: &mut Ctx) {
  ctx.navigation_item(NavigationItem::new(""));
}

fn first(ctx: &mut Ctx, routes: Routes) -> RouterHandle {
  let router = ctx.router(routes);
  // Without a first path there is nothing to go back to.
  router.replace("/");
  router
}

fn outlet(ctx: &mut Ctx) -> Element {
  let ground = ctx.theme().palette_color(Shade::Frame);
  StackOutlet::mount_with(ctx, StackOutletProps::new().background(ground))
}

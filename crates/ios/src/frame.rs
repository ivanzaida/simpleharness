use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Router, StackOutlet, StackOutletProps};
use lurq::node::Element;
use lurq::router::{RouterHandle, Routes};
use simpleharness_ui::theme::Shade;

use crate::phone::{Connection, Phone};
use crate::screens::by_hand::ByHand;
use crate::screens::chat::{ChatScreen, Shown};
use crate::screens::chats::Chats;
use crate::screens::connect::Connect;
use crate::screens::connecting::{CodeFailed, ConnectingScreen, NoCamera, RelayFailed};
use crate::screens::scan::Scan;
use crate::screens::search::Search;
use crate::screens::settings::Settings;

pub struct Frame;

impl Component for Frame {
  type Props = Connection;

  fn create(_ctx: &mut Ctx) -> Self {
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
    let [scan, by_hand, connecting, failed] = std::array::from_fn(|_| connection.clone());
    let routes = Routes::new().layout("/", outlet, move |inside| {
      inside
        .route("/", |ctx| ctx.mount::<Connect>(()))
        .route("/scan", move |ctx| ctx.mount::<Scan>(scan.clone()))
        .route("/no-camera", |ctx| ctx.mount::<NoCamera>(()))
        .route("/by-hand", move |ctx| ctx.mount::<ByHand>(by_hand.clone()))
        .route("/connecting", move |ctx| {
          ctx.mount::<ConnectingScreen>(connecting.clone())
        })
        .route("/failed/code", |ctx| ctx.mount::<CodeFailed>(()))
        .route("/failed/relay", move |ctx| ctx.mount::<RelayFailed>(failed.clone()))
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
        .route("/search", move |ctx| ctx.mount::<Search>(search.clone()))
        .route("/chat/:id", move |ctx| {
          let id = ctx.route_params().get("id").unwrap_or_default().to_owned();
          let shown = Shown {
            phone: chat.clone(),
            id: id.clone(),
          };
          ctx.mount_keyed::<ChatScreen>(&id, shown)
        })
        .route("/settings", move |ctx| ctx.mount::<Settings>(settings.clone()))
    });
    Self(first(ctx, routes))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Router::mount(ctx, self.0.clone())
  }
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

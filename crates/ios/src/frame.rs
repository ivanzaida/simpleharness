use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Router, StackOutlet, StackOutletProps};
use lurq::node::Element;
use lurq::router::{RouterHandle, Routes};
use simpleharness_ui::theme::Shade;

use crate::phone::Phone;
use crate::screens::chat::{ChatScreen, Shown};
use crate::screens::chats::Chats;
use crate::screens::connect::Connect;
use crate::screens::not_found::NotFound;
use crate::screens::scan::Scan;
use crate::screens::settings::Settings;

pub struct Frame {
  before: RouterHandle,
  connected: RouterHandle,
}

impl Component for Frame {
  type Props = Phone;

  fn create(ctx: &mut Ctx) -> Self {
    let phone = ctx.props::<Phone>().clone();
    let [first, scan, gone, chats, chat, settings, another] = std::array::from_fn(|_| phone.clone());
    let before = Routes::new().layout("/", outlet, move |inside| {
      inside
        .route("/", move |ctx| ctx.mount::<Connect>(first.clone()))
        .route("/scan", move |ctx| ctx.mount::<Scan>(scan.clone()))
        .route("/not-found", move |ctx| ctx.mount::<NotFound>(gone.clone()))
    });
    let connected = Routes::new().layout("/", outlet, move |inside| {
      inside
        .route("/", move |ctx| ctx.mount::<Chats>(chats.clone()))
        .route("/chat/:id", move |ctx| {
          let id = ctx.route_params().get("id").unwrap_or_default().to_owned();
          ctx.mount_keyed::<ChatScreen>(
            &id.clone(),
            Shown {
              phone: chat.clone(),
              id,
            },
          )
        })
        .route("/settings", move |ctx| ctx.mount::<Settings>(settings.clone()))
        .route("/scan", move |ctx| ctx.mount::<Scan>(another.clone()))
    });
    let [before, connected] = [before, connected].map(|routes| ctx.router(routes));
    // Without a first path there is nothing to go back to.
    before.replace("/");
    connected.replace("/");
    Self { before, connected }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let is_connected = ctx.props::<Phone>().is_connected.get();
    match is_connected {
      true => Router::mount(ctx, self.connected.clone()).key("connected"),
      false => Router::mount(ctx, self.before.clone()).key("before"),
    }
  }
}

fn outlet(ctx: &mut Ctx) -> Element {
  let ground = ctx.theme().palette_color(Shade::Frame);
  StackOutlet::mount_with(ctx, StackOutletProps::new().background(ground))
}

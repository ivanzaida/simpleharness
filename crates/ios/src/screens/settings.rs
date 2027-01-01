use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::window::Appearance;
use lurq::components::{Column, ScrollVertical};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::look::{BAR, MARGIN};
use crate::parts::bar::{screen, with_title};
use crate::parts::rows::{INSET, ListRow, foot, group};
use crate::parts::{ALL, divider};
use crate::phone::Phone;
use crate::stubs::Stub;

pub struct Settings {
  asks_the_face: Signal<bool>,
  appearance: Signal<Option<Appearance>>,
}

impl Component for Settings {
  type Props = Phone;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      asks_the_face: ctx.signal(true),
      appearance: ctx.signal(ctx.theme().preferred_appearance()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let words = Words::of(ctx);
    let safe = ctx.safe_area();
    let [navigator, leaves_by] = std::array::from_fn(|_| ctx.navigator());
    let computer = ListRow {
      id: "connected",
      symbol: "monitor",
      says: &phone.world.computer,
      value: Some(&words.t("phone_settings.connected")),
      ends_with: None,
      shade: Shade::Text,
    };
    let another = ListRow {
      id: "connect-another",
      symbol: "scan-line",
      says: &words.t("phone_settings.another"),
      value: None,
      ends_with: Some("chevron-right"),
      shade: Shade::Text,
    };
    let another = another.row(move || {
      if let Some(navigator) = &navigator {
        navigator.push("/scan");
      }
    });
    let face = ListRow {
      id: "face-id",
      symbol: "scan-face",
      says: &words.t("phone_settings.face"),
      value: None,
      ends_with: None,
      shade: Shade::Text,
    };
    let (asks, now) = (self.asks_the_face.clone(), self.asks_the_face.get());
    let face = face.switch(now, move || {
      Stub::FaceId.stands_in();
      asks.update(|asks| *asks = !*asks);
    });
    let theme = ctx.theme().clone();
    let (chosen, next) = match self.appearance.get() {
      None => ("phone_settings.automatic", Some(Appearance::Light)),
      Some(Appearance::Light) => ("phone_settings.light", Some(Appearance::Dark)),
      Some(Appearance::Dark) => ("phone_settings.dark", None),
    };
    let appearance = ListRow {
      id: "appearance",
      symbol: "moon",
      says: &words.t("phone_settings.appearance"),
      value: Some(&words.t(chosen)),
      ends_with: Some("chevrons-up-down"),
      shade: Shade::Text,
    };
    let chosen = self.appearance.clone();
    let appearance = appearance.row(move || {
      Stub::Appearance.stands_in();
      chosen.set(next);
      theme.set_preferred_appearance(next);
    });
    let disconnect = ListRow {
      id: "disconnect",
      symbol: "unplug",
      says: &words.t("phone_settings.disconnect"),
      value: None,
      ends_with: None,
      shade: Shade::Removed,
    };
    let leaves = phone.clone();
    let disconnect = disconnect.row(move || {
      Stub::Disconnect.stands_in();
      if let Some(navigator) = &leaves_by {
        navigator.back();
      }
      leaves.is_connected.set(false);
    });
    let list = Column::new()
      .width(ALL)
      .padding_top(safe.top + BAR + MARGIN)
      .padding_horizontal(MARGIN)
      .padding_bottom(safe.bottom + MARGIN)
      .spacing(8.0)
      .child(group(
        Shade::Panel,
        [computer.row(|| {}), divider(Shade::Edge, INSET, MARGIN), another],
      ))
      .child(foot(&words.t("phone_settings.network")))
      .child(group(Shade::Panel, [face]))
      .child(foot(&words.t("phone_settings.face_text")))
      .child(group(Shade::Panel, [appearance]))
      .child(foot(&words.t("phone_settings.size")))
      .child(group(Shade::Panel, [disconnect]));
    let list = ScrollVertical::new(list).id("settings-list").size(ALL, ALL);
    let top = with_title(ctx, Shade::Frame, &words.t("phone_settings.title"), None, None);
    screen(Shade::Frame, list, top, None)
  }
}

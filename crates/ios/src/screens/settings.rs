use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, ScrollVertical};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::devices::Line;
use simpleharness_link::settings::Theme;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::computer::Reached;
use crate::look::{self, BAR, MARGIN, Size, wrapped};
use crate::parts::ALL;
use crate::parts::bar::{screen, with_title};
use crate::parts::buttons::{prominent, quiet};
use crate::parts::card::Card;
use crate::parts::menu::{Choosing, ChoosingRow, Offer};
use crate::parts::rows::{INSET, ListRow, divided, foot, group};
use crate::parts::sheet::{Inside, sheet};
use crate::phone::Phone;

const LOOKS: [Option<Theme>; 3] = [None, Some(Theme::Light), Some(Theme::Dark)];
const MENU: f32 = 220.0;

pub struct Settings {
  leaves: Signal<bool>,
}

impl Component for Settings {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      leaves: Signal::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let words = Words::of(ctx);
    let safe = ctx.safe_area();
    let leaves = self.leaves.clone();
    let list = Column::new()
      .width(ALL)
      .padding_top(safe.top + BAR + MARGIN)
      .padding_horizontal(MARGIN)
      .padding_bottom(safe.bottom + MARGIN)
      .spacing(24.0)
      .child(computers(&phone, &words))
      .child(relay(&phone, &words))
      .child(with_a_foot(face(&phone, &words), &words.t("phone_settings.face_text")))
      .child(with_a_foot(
        appearance(ctx, &phone, &words),
        &words.t("phone_settings.size"),
      ))
      .child(quiet(
        "disconnect",
        &words.t("phone_settings.disconnect"),
        Shade::Removed,
        move || leaves.set(true),
      ));
    let list = ScrollVertical::new(list).id("settings-list").size(ALL, ALL);
    let top = with_title(ctx, Shade::Frame, &words.t("phone_settings.title"), None, None);
    let asks_first = self.asks_first(ctx, phone);
    Column::new()
      .size(ALL, ALL)
      .child(screen(Shade::Frame, list, top, None))
      .child(asks_first)
  }
}

impl Settings {
  fn asks_first(&self, ctx: &mut Ctx, phone: Phone) -> Element {
    let open = self.leaves.clone();
    sheet(ctx, self.leaves.clone(), false, move |ctx| {
      let words = Words::of(ctx);
      let (stays, connection) = (open.clone(), phone.connection.clone());
      let says = wrapped(&words.t("phone_settings.leaves_text"), Size::Subhead, Shade::Soft);
      let trouble = connection.trouble.get().map(|why| {
        let card = Card {
          id: "leave-refused",
          says: &words.told(&why),
          shade: Shade::Attention,
          is_in_a_sheet: true,
        };
        card.only_says()
      });
      let buttons = Column::new()
        .width(ALL)
        .padding_top(4.0)
        .spacing(10.0)
        .child(prominent("stay", &words.t("phone_settings.cancel"), move || {
          stays.set(false)
        }))
        .child(quiet(
          "leave",
          &words.t("phone_settings.leave"),
          Shade::Removed,
          move || connection.disconnects(),
        ));
      Inside {
        title: words.t("phone_settings.leaves"),
        back: None,
        parts: std::iter::once(says.width(ALL).into()).chain(trouble).collect(),
        last: buttons.into(),
      }
    })
  }
}

fn appearance(ctx: &mut Ctx, phone: &Phone, words: &Words) -> Element {
  let names = [
    words.t("phone_settings.automatic"),
    words.t("phone_settings.light"),
    words.t("phone_settings.dark"),
  ];
  let kept = phone.around().kept.clone();
  let now = kept.theme.get();
  let chosen = LOOKS.iter().position(|look| *look == now).unwrap_or_default();
  let theme = ctx.theme().clone();
  let row = Choosing {
    id: "appearance",
    symbol: "moon",
    says: words.t("phone_settings.appearance"),
    value: names[chosen].clone(),
    is_wrong: false,
    width: MENU,
    offers: names.into_iter().map(Offer::plain).collect(),
    chosen: Some(chosen),
    picks: Arc::new(move |number| {
      kept.shows_in(LOOKS[number]);
      look::shows_in(&theme, LOOKS[number]);
    }),
  };
  group(Shade::Panel, [ctx.mount_keyed::<ChoosingRow>("appearance", row)])
}

fn with_a_foot(group: Element, says: &str) -> Element {
  Column::new()
    .width(ALL)
    .spacing(8.0)
    .child(group)
    .child(foot(says))
    .into()
}

fn only_shows(id: &str, symbol: &'static str, says: &str, value: &str) -> Element {
  let row = ListRow {
    id,
    symbol: Some(symbol),
    says,
    value: Some(value),
    ends_with: None,
    shade: Shade::Text,
  };
  row.button(Shade::Soft).into()
}

fn computers(phone: &Phone, words: &Words) -> Element {
  let computers = phone.computers.get();
  let rows = computers.iter().map(|computer| {
    let value = match computer.reached.get() {
      Reached::There => words.t("phone_settings.connected"),
      Reached::Looking => words.t("phone_settings.connecting"),
      Reached::Away { .. } => words.t("phone_settings.offline"),
      Reached::Refused(_) => words.t("phone_settings.refused"),
    };
    let name = computer.name.get();
    only_shows(&format!("computer-{name}"), "monitor", &name, &value)
  });
  let whole = divided(Shade::Panel, INSET, rows.collect::<Vec<_>>());
  let refused = computers.iter().filter_map(|computer| match computer.reached.get() {
    Reached::Refused(why) => Some(foot(&words.told(&why))),
    Reached::There | Reached::Looking | Reached::Away { .. } => None,
  });
  Column::new()
    .width(ALL)
    .spacing(8.0)
    .child(whole)
    .with_children(refused)
    .into()
}

fn relay(phone: &Phone, words: &Words) -> Element {
  let row = only_shows("relay", "server", &words.t("phone_settings.relay"), &phone.relay);
  let row = group(Shade::Panel, [row]);
  let relay = [("relay", &*phone.relay)];
  match phone.line.get() {
    Line::Connected | Line::Connecting => row,
    Line::NotReached => with_a_foot(row, &words.t_args("chats.relay_is_silent", relay)),
    Line::NotIn => with_a_foot(row, &words.t_args("phone_settings.not_in_the_relay", relay)),
  }
}

fn face(phone: &Phone, words: &Words) -> Element {
  let kept = phone.around().kept.clone();
  let row = ListRow {
    id: "face-id",
    symbol: Some("scan-face"),
    says: &words.t("phone_settings.face"),
    value: None,
    ends_with: None,
    shade: Shade::Text,
  };
  let is_on = kept.asks_the_face.get();
  let row = row.switch(is_on, move || kept.asks_the_face(!is_on));
  group(Shade::Panel, [row])
}

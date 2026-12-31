use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::window::Appearance;
use lurq::components::{Column, ScrollVertical};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::look::{BAR, MARGIN, Size, wrapped};
use crate::parts::ALL;
use crate::parts::bar::{screen, with_title};
use crate::parts::buttons::{prominent, quiet};
use crate::parts::menu::{Choosing, ChoosingRow, Offer};
use crate::parts::rows::{INSET, ListRow, divided, foot, group};
use crate::parts::sheet::{Inside, sheet};
use crate::phone::Phone;
use crate::stubs::Stub;

const LOOKS: [Option<Appearance>; 3] = [None, Some(Appearance::Light), Some(Appearance::Dark)];
const MENU: f32 = 220.0;

pub struct Settings {
  appearance: Signal<Option<Appearance>>,
  leaves: Signal<bool>,
}

impl Component for Settings {
  type Props = Phone;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      appearance: ctx.signal(ctx.theme().preferred_appearance()),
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
      .child(with_a_foot(
        notices(&phone, &words),
        &words.t("phone_settings.notices_text"),
      ))
      .child(with_a_foot(
        relay(&phone, &words),
        &words.t("phone_settings.chosen_on_a_computer"),
      ))
      .child(with_a_foot(face(&phone, &words), &words.t("phone_settings.face_text")))
      .child(with_a_foot(
        self.appearance(ctx, &words),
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
  fn appearance(&self, ctx: &mut Ctx, words: &Words) -> Element {
    let names = [
      words.t("phone_settings.automatic"),
      words.t("phone_settings.light"),
      words.t("phone_settings.dark"),
    ];
    let now = self.appearance.get();
    let chosen = LOOKS.iter().position(|look| *look == now).unwrap_or_default();
    let (theme, picks) = (ctx.theme().clone(), self.appearance.clone());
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
        Stub::Appearance.stands_in();
        picks.set(LOOKS[number]);
        theme.set_preferred_appearance(LOOKS[number]);
      }),
    };
    group(Shade::Panel, [ctx.mount_keyed::<ChoosingRow>("appearance", row)])
  }

  fn asks_first(&self, ctx: &mut Ctx, phone: Phone) -> Element {
    let open = self.leaves.clone();
    sheet(ctx, self.leaves.clone(), false, move |ctx| {
      let words = Words::of(ctx);
      let (stays, connection) = (open.clone(), phone.connection.clone());
      let says = wrapped(&words.t("phone_settings.leaves_text"), Size::Subhead, Shade::Soft);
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
        parts: vec![says.width(ALL).into()],
        last: buttons.into(),
      }
    })
  }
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
  let rows = phone.world.computers.iter().map(|computer| {
    let value = match phone.offline_since(&computer.name) {
      Some(_) => words.t("phone_settings.offline"),
      None => words.t("phone_settings.connected"),
    };
    only_shows(
      &format!("computer-{}", computer.name),
      "monitor",
      &computer.name,
      &value,
    )
  });
  divided(Shade::Panel, INSET, rows.collect::<Vec<_>>())
}

fn relay(phone: &Phone, words: &Words) -> Element {
  let relay = words.t("phone_settings.relay");
  let own = words.t("phone_settings.this_iphone");
  let rows = [
    only_shows("relay", "server", &relay, &phone.world.relay),
    only_shows("this-iphone", "hand", &own, &words.t("phone_settings.may_look_and_act")),
  ];
  group(Shade::Panel, rows)
}

fn notices(phone: &Phone, words: &Words) -> Element {
  let says = words.t("phone_settings.notices");
  switches("notices", "bell", &says, &phone.tells, Stub::Notices)
}

fn face(phone: &Phone, words: &Words) -> Element {
  let says = words.t("phone_settings.face");
  switches("face-id", "scan-face", &says, &phone.asks_the_face, Stub::FaceId)
}

fn switches(id: &str, symbol: &'static str, says: &str, on: &Signal<bool>, stub: Stub) -> Element {
  let row = ListRow {
    id,
    symbol: Some(symbol),
    says,
    value: None,
    ends_with: None,
    shade: Shade::Text,
  };
  let (is_on, turns) = (on.get(), on.clone());
  let row = row.switch(is_on, move || {
    stub.stands_in();
    turns.update(|on| *on = !*on);
  });
  group(Shade::Panel, [row])
}

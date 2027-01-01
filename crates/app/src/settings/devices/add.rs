use std::collections::HashSet;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Text};
use lurq::core::{Effect, Signal};
use lurq::node::Element;
use simpleharness_link::devices::{Ask, Device, Reply, Stands as Devices};
use simpleharness_ui::code::Stands;
use simpleharness_ui::controls::main;
use simpleharness_ui::dialog::{buttons, dialog, says, to_scan};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::output::{Output, Printed};
use simpleharness_ui::theme::{Space, Type};

use super::devices_of;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::{Dialog, Opened};
use crate::settings::choice::refused;

const WIDTH: f32 = 524.0;

#[derive(Clone, PartialEq)]
pub struct AddDeviceProps {
  pub opened: Opened,
}

pub struct AddDevice {
  desk: Desk,
  offered: Signal<Option<Line>>,
  offers: Errand,
  _closes: Effect,
}

#[derive(Clone)]
struct Line {
  printed: Signal<Printed>,
  for_phone: Arc<str>,
  typed: Signal<Printed>,
  until: u64,
}

fn known(stands: Option<&Devices>) -> impl Iterator<Item = &Device> {
  let devices = stands.into_iter().flat_map(|stands| &stands.devices);
  devices.filter(|device| device.is_known)
}

impl Component for AddDevice {
  type Props = AddDeviceProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (devices, offers, offered) = (devices_of(&desk), Errand::default(), ctx.signal(None));
    let (asks, shows) = (devices.clone(), offered.clone());
    let made = async move { asks.ask(Ask::Offer).await };
    offers.run(&desk, made, move |reply| {
      if let Reply::Offered(offer) = reply {
        shows.set(Some(Line {
          printed: Printed::whole(offer.line),
          typed: Printed::whole(&*offer.for_phone),
          for_phone: offer.for_phone.into(),
          until: offer.until,
        }));
      }
    });
    let closes = {
      let (dialogs, opened) = (desk.dialogs.clone(), ctx.props::<AddDeviceProps>().opened.clone());
      let stands = devices.stands().clone();
      let ids = |device: &Device| device.id.clone();
      let before: HashSet<_> = stands.with_untracked(|stands| known(stands.as_deref()).map(ids).collect());
      Effect::new(move || {
        let new = stands.with(|stands| {
          let mut known = known(stands.as_deref());
          known.find(|device| !before.contains(&device.id)).cloned()
        });
        let is_open = dialogs.all().with_untracked(|all| all.contains(&opened));
        match new.filter(|_| is_open) {
          Some(phone) if phone.is_phone && phone.by.is_empty() => dialogs.open(Dialog::NamePhone {
            device: phone.id,
            name: phone.name,
            is_new: true,
          }),
          // It is in the list behind this.
          Some(_) => dialogs.close(&opened),
          None => {}
        }
      })
    };
    Self {
      desk,
      offered,
      offers,
      _closes: closes,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let opened = ctx.props::<AddDeviceProps>().opened.clone();
    let offered = self.offered.get();
    let until = |key: &str, line: &Line| {
      let clock = &self.desk.clock;
      let time = words.for_time(line.until, clock.by_the_minute(), &clock.zone());
      Some(words.t_args(key, [("time", time)]))
    };
    let phone = offered.as_ref().map(|line| {
      let typed = Output {
        id: "line-for-phone".into(),
        label: words.t("devices.add.phone"),
        heading: until("devices.add.line_for_phone", line),
        printed: line.typed.clone(),
        stands: Stands::InChat,
      };
      let beside = Column::new()
        .spacing(Space::Sm)
        .child(Text::new(&words.t("devices.add.phone")).variant(Type::Strong))
        .child(says(&words.t("devices.add.phone_says")))
        .child(Element::from(typed));
      to_scan(
        "code-for-phone",
        &words.t("devices.add.to_scan"),
        &line.for_phone,
        beside,
      )
    });
    let line = offered.map(|line| {
      Element::from(Output {
        id: "relay-and-code".into(),
        label: words.t("devices.add.computer"),
        heading: until("devices.add.line", &line),
        printed: line.printed,
        stands: Stands::InChat,
      })
    });
    let making = self.offers.is_busy().then(|| says(&words.t("devices.add.making")));
    let computer = Text::new(&words.t("devices.add.computer")).variant(Type::Strong);
    let body = come_and_go("body")
      .gap(Space::Lg)
      .row_if("making", making)
      .row_if("phone", phone)
      .row("computer", computer)
      .row("says", says(&words.t("devices.add.computer_says")))
      .row_if("line", line)
      .row("once", says(&words.t("devices.add.once")))
      .row_if("refused", refused(&words, self.offers.refused()));
    let done = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      let closes = move || dialogs.close(&opened);
      main(&words.t("devices.add.done"))
        .id("add-device-done")
        .on_click(self.desk.keys.presses().once("add-device-done", closes))
    };
    dialog(ctx, &opened, &words.t("devices.add.title"))
      .id("add-a-device")
      .width(WIDTH)
      .child(body)
      .footer(buttons([done]))
  }
}

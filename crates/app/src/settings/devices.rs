mod add;
mod connect;
mod phone;
mod remove;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::{Effect, ElementRef};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::ui::{ButtonSize, Styled};
use simpleharness_link::devices::{Ask, Device, Line, Relay, Stands};
use simpleharness_link::visible::written_out;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::{quiet, switch};
use simpleharness_ui::dialog::refused as refusal;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{heading, note, section, setting, settings, settings_by_name};
use simpleharness_ui::theme::Space;

pub use self::add::{AddDevice, AddDeviceProps};
pub use self::connect::{ConnectToRelay, ConnectToRelayProps};
pub use self::phone::{NamePhone, NamePhoneProps};
pub use self::remove::{DisconnectRelay, OfRelay, RemoveDevice, RemoveDeviceProps};
use crate::desk::Desk;
use crate::devices::{Another, Devices, Following};
use crate::errand::Errand;
use crate::place::Dialog;
use crate::settings::choice::{refused, with_refusal};
use crate::settings::lines::Lines;

pub(super) fn devices_of(desk: &Desk) -> Devices {
  let devices = desk.devices.clone();
  devices.expect("a window that works with another computer does not lead here")
}

pub(super) fn name_of(words: &Words, device: &Device) -> Arc<str> {
  match (device.is_known, device.name.is_empty()) {
    (false, _) => words.t("devices.unknown"),
    (true, true) => words.t("devices.new_device"),
    (true, false) => written_out(&device.name).into(),
  }
}

/// With when and from whom this computer has it, for a device that was let in can let in others under any name.
pub(super) fn with_origin(
  words: &Words,
  clock: &Clock,
  keys: [&'static str; 2],
  name: Option<&str>,
  device: &Device,
) -> Arc<str> {
  let since = words.date_of(device.since, clock.by_the_minute(), &clock.zone());
  let by = (!device.by.is_empty()).then(|| written_out(&device.by));
  let [by_code, by_device] = keys;
  let key = if by.is_some() { by_device } else { by_code };
  let name = name.map(|name| ("name", name));
  let by = by.as_deref().map(|by| ("by", by));
  words.t_args(key, [("since", &*since)].into_iter().chain(name).chain(by))
}

pub struct DevicesPage {
  devices: Devices,
  _following: Following,
}

impl Component for DevicesPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let devices = devices_of(&desk);
    Self {
      _following: devices.follow(desk.runtime()),
      devices,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let trouble = self.devices.trouble().get();
    let trouble = trouble.map(|why| refusal(&words.told(&why)).id("devices-trouble"));
    let stands = self.devices.stands().get().map(|stands| match &stands.relay {
      None => ctx.mount_keyed::<NoRelay>("no-relay", OfStands { stands }),
      Some(_) => ctx.mount_keyed::<Connected>("connected", OfStands { stands }),
    });
    Column::new()
      .spacing(Space::Xl)
      .child(heading(&words.t("devices.title"), &words.t("devices.note"), None))
      .with_children(trouble)
      .with_children(stands)
  }
}

#[derive(Clone, PartialEq)]
struct OfStands {
  stands: Arc<Stands>,
}

struct NoRelay {
  desk: Desk,
}

impl Component for NoRelay {
  type Props = OfStands;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let stands = ctx.props::<OfStands>().stands.clone();
    let (dialogs, name) = (self.desk.dialogs.clone(), stands.name.clone());
    let opens = move || dialogs.open(Dialog::ConnectToRelay { name: name.clone() });
    let connect = quiet(&words.t("devices.connect.button"))
      .id("connect-relay")
      .on_click(self.desk.keys.presses().once("connect-relay", opens));
    let row = setting(&words.t("devices.none.name"), &words.t("devices.none.says"), connect);
    let removed = stands.removed_from.as_ref().map(|relay| {
      let says = words.t_args("devices.removed", [("relay", written_out(relay))]);
      note(&says).id("removed-from-relay")
    });
    Column::new()
      .spacing(Space::Sm)
      .child(settings([row]))
      .with_children(removed)
  }
}

struct Connected {
  desk: Desk,
  lines: Lines,
  _leads_on: Effect,
}

impl Component for Connected {
  type Props = OfStands;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, lines) = (Desk::of(ctx), Lines::provide(ctx));
    let stands = devices_of(&desk).stands().clone();
    let as_listed = move || {
      let id = |device: &Device| device.id.clone();
      stands.with(|stands| stands.iter().flat_map(|stands| stands.devices.iter().map(id)).collect())
    };
    let leads_on = lines.leads_on_after_removal(&desk, as_listed, |dialog| match dialog {
      Dialog::RemoveDevice { device, .. } => Some(device.clone()),
      _ => None,
    });
    Self {
      desk,
      lines,
      _leads_on: leads_on,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let stands = ctx.props::<OfStands>().stands.clone();
    let relay = stands
      .relay
      .as_ref()
      .map(|relay| self.relay(&words, relay, &stands.name));
    let is_connected = stands.relay.as_ref().is_some_and(|relay| relay.line == Line::Connected);
    let add = {
      let dialogs = self.desk.dialogs.clone();
      quiet(&words.t("devices.add.button"))
        .size(ButtonSize::Sm)
        .icon("plus")
        .id("add-device")
        .ref_element(self.lines.adds().clone())
        .disabled(!is_connected)
        .on_click(
          self
            .desk
            .keys
            .presses()
            .once("add-device", move || dialogs.open(Dialog::AddDevice)),
        )
    };
    let own = setting(
      &written_out(&stands.name),
      &words.t("devices.this_computer"),
      Row::new(),
    );
    let own = (Arc::from("this-computer"), Element::from(own));
    let others = stands.devices.iter().map(|device| {
      let row = Element::component_keyed::<DeviceRow>(device.id.clone(), DeviceRowProps { device: device.clone() });
      (Arc::from(&*device.id), row)
    });
    let devices = settings_by_name([own].into_iter().chain(others));
    Column::new()
      .spacing(Space::Xl)
      .with_children(relay)
      .child(section(&words.t("devices.yours"), Some(add.into()), devices))
      .child(ctx.mount::<LetsUse>(OfUse {
        lets_use: stands.lets_use,
      }))
  }
}

impl Connected {
  fn relay(&self, words: &Words, relay: &Relay, name: &str) -> Column {
    let says = words.t(match relay.line {
      Line::Connecting => "devices.relay.connecting",
      Line::Connected => "devices.relay.connected",
      Line::NotReached => "devices.relay.not_reached",
      Line::NotIn => "devices.relay.not_in",
    });
    let (dialogs, address, name) = (self.desk.dialogs.clone(), relay.address.clone(), name.to_owned());
    let opens = move || {
      dialogs.open(Dialog::DisconnectRelay {
        relay: address.clone(),
        name: name.clone(),
      });
    };
    let disconnect = quiet(&words.t("devices.disconnect.button"))
      .id("disconnect-relay")
      .on_click(self.desk.keys.presses().once("disconnect-relay", opens));
    let row = setting(&written_out(&relay.address), &says, disconnect);
    section(&words.t("devices.relay.title"), None, settings([row]))
  }
}

#[derive(Clone, PartialEq)]
struct DeviceRowProps {
  device: Device,
}

struct DeviceRow {
  desk: Desk,
  removes: ElementRef,
}

impl Component for DeviceRow {
  type Props = DeviceRowProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, removes) = (Desk::of(ctx), ElementRef::new());
    let id = ctx.props::<DeviceRowProps>().device.id.clone();
    Lines::of(ctx).are_led_to(&id, [removes.clone()]);
    Self { desk, removes }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let device = ctx.props::<DeviceRowProps>().device.clone();
    let (name, presses) = (name_of(&words, &device), self.desk.keys.presses());
    let open = (device.is_here && device.is_known && !device.is_phone).then(|| {
      let another = Another {
        id: device.id.clone(),
        name: name.to_string(),
      };
      let (outside, id) = (self.desk.outside.clone(), format!("open-{}", device.id));
      quiet(&words.t("devices.open"))
        .id(&*id)
        .describe("a11y_name", words.t_args("devices.open_of", [("name", &name)]))
        .on_click(presses.once(&id, move || outside.open_computer(&another)))
    });
    let rename = (device.is_phone && device.is_known).then(|| {
      let (dialogs, id) = (self.desk.dialogs.clone(), format!("rename-{}", device.id));
      let (phone, called) = (device.id.clone(), device.name.clone());
      quiet(&words.t("common.rename"))
        .id(&*id)
        .describe("a11y_name", words.t_args("devices.rename_of", [("name", &name)]))
        .on_click(presses.once(&id, move || {
          dialogs.open(Dialog::NamePhone {
            device: phone.clone(),
            name: called.clone(),
            is_new: false,
          });
        }))
    });
    let remove = {
      let (dialogs, id) = (self.desk.dialogs.clone(), format!("remove-{}", device.id));
      let (removed, called) = (device.id.clone(), name.to_string());
      quiet(&words.t("common.remove"))
        .id(&*id)
        .describe("a11y_name", words.t_args("common.of.remove", [("name", &name)]))
        .ref_element(self.removes.clone())
        .on_click(presses.once(&id, move || {
          dialogs.open(Dialog::RemoveDevice {
            device: removed.clone(),
            name: called.clone(),
          });
        }))
    };
    let controls = Row::new()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children(open)
      .with_children(rename)
      .child(remove);
    let says = |keys| with_origin(&words, &self.desk.clock, keys, None, &device);
    let says = match (device.is_known, device.is_here) {
      (false, _) => words.t("devices.unknown_says"),
      (true, true) => says(["devices.online", "devices.online_by"]),
      (true, false) => says(["devices.offline", "devices.offline_by"]),
    };
    setting(&name, &says, controls).id(format!("device-{}", device.id))
  }
}

#[derive(Clone, PartialEq)]
struct OfUse {
  lets_use: bool,
}

struct LetsUse {
  desk: Desk,
  turning: Errand,
}

impl Component for LetsUse {
  type Props = OfUse;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      turning: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let lets_use = ctx.props::<OfUse>().lets_use;
    let name = words.t("devices.use.name");
    let (desk, turning) = (self.desk.clone(), self.turning.clone());
    let control = self.desk.keys.presses().control("lets-use");
    let turn = switch(&name).id("lets-use").on(lets_use).on_change(move |lets_use| {
      if control.hears() {
        let devices = devices_of(&desk);
        let turned = async move { devices.ask(Ask::LetsUse(lets_use)).await };
        turning.run(&desk, turned, drop);
      }
    });
    let row = setting(&name, &words.t("devices.use.says"), turn);
    let section = section(&words.t("devices.this_computer"), None, settings([row]));
    with_refusal(section, refused(&words, self.turning.refused()))
  }
}

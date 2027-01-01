use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::devices::Ask;
use simpleharness_ui::controls::{field, input, main};
use simpleharness_ui::dialog::{NARROW, buttons, dialog, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{come_and_go, grows};
use simpleharness_ui::theme::Space;

use super::devices_of;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;
use crate::settings::accounts::on_enter;

#[derive(Clone, PartialEq)]
pub struct NamePhoneProps {
  pub opened: Opened,
  pub device: String,
  /// Empty until the phone has said what it is.
  pub name: String,
  pub is_new: bool,
}

pub struct NamePhone(Arc<Inner>);

struct Inner {
  desk: Desk,
  opened: Opened,
  device: String,
  before: String,
  is_new: bool,
  name: Signal<String>,
  naming: Errand,
}

impl Component for NamePhone {
  type Props = NamePhoneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let props = ctx.props::<NamePhoneProps>().clone();
    let name = match props.name.is_empty() {
      true => Words::of(ctx).t("devices.phone.iphone").to_string(),
      false => props.name.clone(),
    };
    Self(Arc::new(Inner {
      desk: Desk::of(ctx),
      opened: props.opened,
      device: props.device,
      before: props.name,
      is_new: props.is_new,
      name: Signal::new(name),
      naming: Errand::default(),
    }))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self(inner) = self;
    let (words, is_busy) = (Words::of(ctx), inner.naming.is_busy());
    let label = words.t("devices.phone.name");
    let typed = {
      let naming = inner.naming.clone();
      let typed = input(&label, &inner.name).read_only(is_busy);
      typed.on_input(move |_| naming.forget()).id("phone-name")
    };
    let name = match inner.naming.refused() {
      Some(why) => field(&label, typed).error(&words.told(&why.told)),
      None => field(&label, typed).description(&words.t("devices.phone.name_note")),
    };
    on_enter(&inner.opened, inner, Inner::names);
    let done = {
      let own = inner.clone();
      let names = inner.desk.keys.presses().once("name-phone-done", move || own.names());
      main(&words.t("devices.add.done"))
        .id("name-phone-done")
        .loading(is_busy)
        .on_click(names)
    };
    let title = words.t(match inner.is_new {
      true => "devices.phone.connected",
      false => "devices.phone.rename",
    });
    let can = inner.is_new.then(|| says(&words.t("devices.phone.can")));
    let body = come_and_go("body")
      .gap(Space::Lg)
      .row("name", grows("field", name))
      .row_if("can", can);
    dialog(ctx, &inner.opened, &title)
      .id("name-phone")
      .width(NARROW)
      .child(body)
      .footer(buttons([done]))
  }
}

impl Inner {
  fn names(self: &Arc<Self>) {
    let name = self.name.with_untracked(|name| name.trim().to_owned());
    if name.is_empty() || name == self.before {
      self.desk.dialogs.close(&self.opened);
      return;
    }
    let ask = Ask::Rename {
      device: self.device.clone(),
      name,
    };
    let (devices, own) = (devices_of(&self.desk), self.clone());
    let named = async move { devices.ask(ask).await };
    self.naming.run(&self.desk, named, move |_| {
      own.desk.dialogs.close(&own.opened);
    });
  }
}

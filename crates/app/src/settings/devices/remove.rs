use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::devices::Ask;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::rows::{Entry, badge, card, row};
use simpleharness_ui::theme::Space;

use super::{devices_of, name_of, with_origin};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;
use crate::settings::choice::refused;

#[derive(Clone, PartialEq)]
pub struct RemoveDeviceProps {
  pub opened: Opened,
  pub device: String,
  pub name: String,
}

pub struct RemoveDevice {
  desk: Desk,
  removes: Errand,
}

impl Component for RemoveDevice {
  type Props = RemoveDeviceProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      removes: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RemoveDeviceProps { opened, device, name } = ctx.props::<RemoveDeviceProps>().clone();
    let words = Words::of(ctx);
    // Whoever was in could have let others in, under any name.
    let stands = devices_of(&self.desk).stands().get();
    let others = stands.iter().flat_map(|stands| &stands.devices);
    let others = others.filter(|other| other.id != device && other.is_known);
    let named = |other| {
      let keys = ["devices.remove.one", "devices.remove.one_by"];
      with_origin(&words, &self.desk.clock, keys, Some(&name_of(&words, other)), other)
    };
    let names: Vec<_> = others.map(named).collect();
    let stays = (!names.is_empty()).then(|| words.t_args("devices.remove.stays", [("names", names.join(", "))]));
    let question = Question {
      id: "remove-device",
      title: &words.t_args("devices.remove.title", [("name", &name)]),
      shown: row(&name).leading(badge(&name)),
      says: &words.t("devices.remove.says"),
      says_also: stays.as_deref(),
      does: &words.t("common.remove"),
      ask: Ask::Remove(device),
    };
    question.drawn(ctx, &self.desk, &self.removes, &opened)
  }
}

#[derive(Clone, PartialEq)]
pub struct OfRelay {
  pub opened: Opened,
  pub relay: String,
  /// Of this computer.
  pub name: String,
}

pub struct DisconnectRelay {
  desk: Desk,
  disconnects: Errand,
}

impl Component for DisconnectRelay {
  type Props = OfRelay;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      disconnects: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OfRelay { opened, relay, name } = ctx.props::<OfRelay>().clone();
    let (words, name) = (Words::of(ctx), written_out(&name).into_owned());
    let question = Question {
      id: "disconnect",
      title: &words.t("devices.disconnect.title"),
      shown: row(&name).leading(badge(&name)).detail(written_out(&relay)),
      says: &words.t("devices.disconnect.says"),
      says_also: None,
      does: &words.t("devices.disconnect.button"),
      ask: Ask::Disconnect,
    };
    question.drawn(ctx, &self.desk, &self.disconnects, &opened)
  }
}

struct Question<'w> {
  id: &'static str,
  title: &'w str,
  shown: Entry,
  says: &'w str,
  says_also: Option<&'w str>,
  does: &'w str,
  ask: Ask,
}

impl Question<'_> {
  fn drawn(self, ctx: &mut Ctx, desk: &Desk, errand: &Errand, opened: &Opened) -> Element {
    let (words, presses, is_busy) = (Words::of(ctx), desk.keys.presses(), errand.is_busy());
    let does = {
      let (desk, errand, opened, ask) = (desk.clone(), errand.clone(), opened.clone(), self.ask);
      let id = format!("{}-yes", self.id);
      let does = presses.once(&id, move || {
        let (devices, ask) = (devices_of(&desk), ask.clone());
        let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
        let done = async move { devices.ask(ask).await };
        errand.run(&desk, done, move |_| dialogs.close(&opened));
      });
      quiet(self.does).id(&*id).loading(is_busy).on_click(does)
    };
    let cancel = {
      let (dialogs, opened, id) = (desk.dialogs.clone(), opened.clone(), format!("{}-cancel", self.id));
      let closes = presses.once(&id, move || dialogs.close(&opened));
      main(&words.t("common.cancel"))
        .id(&*id)
        .disabled(is_busy)
        .on_click(closes)
    };
    let body = come_and_go("body")
      .gap(Space::Lg)
      .row("shown", card().child(self.shown))
      .row("says", says(self.says))
      .row_if("also", self.says_also.map(says))
      .row_if("refused", refused(&words, errand.refused()));
    question(ctx, opened, self.title)
      .id(self.id)
      .child(body)
      .footer(buttons([does, cancel]))
      .into()
  }
}

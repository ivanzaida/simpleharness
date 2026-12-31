use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::devices::Ask;
use simpleharness_ui::controls::{field, input, main, working};
use simpleharness_ui::dialog::{buttons, dialog, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{come_and_go, grows};
use simpleharness_ui::theme::Space;

use super::devices_of;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;
use crate::settings::accounts::{cancel, on_enter};

const WIDTH: f32 = 524.0;
const OF_THE_LINE: [&str; 3] = ["devices.no_line", "devices.not_reached", "devices.code_refused"];

#[derive(Clone, PartialEq)]
pub struct ConnectToRelayProps {
  pub opened: Opened,
  pub name: String,
}

pub struct ConnectToRelay(Arc<Inner>);

struct Inner {
  desk: Desk,
  opened: Opened,
  line: Signal<String>,
  name: Signal<String>,
  connecting: Errand,
}

impl Component for ConnectToRelay {
  type Props = ConnectToRelayProps;

  fn create(ctx: &mut Ctx) -> Self {
    let ConnectToRelayProps { opened, name } = ctx.props::<ConnectToRelayProps>().clone();
    Self(Arc::new(Inner {
      desk: Desk::of(ctx),
      opened,
      line: Signal::new(String::new()),
      name: Signal::new(name),
      connecting: Errand::default(),
    }))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self(inner) = self;
    let words = Words::of(ctx);
    let is_busy = inner.connecting.is_busy();
    let why = inner.connecting.refused().map(|refusal| refusal.told);
    let was_refused = why.is_some();
    let (at_line, below) = match why {
      Some(why) if OF_THE_LINE.contains(&&*why.key) => (Some(why), None),
      why => (None, why),
    };
    let label = words.t("devices.connect.relay");
    let line = input(&label, &inner.line).read_only(is_busy).on_input(inner.hears());
    let line = field(&label, line.id("relay-line"));
    let line = match &at_line {
      Some(why) => line.error(&words.told(why)),
      None => line.description(&words.t("devices.connect.relay_note")),
    };
    let label = words.t("devices.connect.name");
    let name = input(&label, &inner.name).read_only(is_busy).on_input(inner.hears());
    let name = field(&label, name.id("computer-name"));
    on_enter(&inner.opened, inner, Inner::connects);
    let button = match is_busy {
      true => working(main(&words.t("devices.connect.connecting"))),
      false if was_refused => main(&words.t("common.try_again")),
      false => main(&words.t("devices.connect.button")),
    };
    let button = {
      let (own, presses) = (inner.clone(), inner.desk.keys.presses());
      let connects = presses.once("relay-connect", move || own.connects());
      button.id("relay-connect").on_click(connects)
    };
    let below = below.map(|why| refused(&words.told(&why)).id("relay-refused"));
    let body = come_and_go("body")
      .gap(Space::Lg)
      .row("line", grows("field", line))
      .row("name", name)
      .row("says", says(&words.t("devices.connect.says")))
      .row_if("refused", below);
    dialog(ctx, &inner.opened, &words.t("devices.connect.title"))
      .id("connect-to-relay")
      .width(WIDTH)
      .child(body)
      .footer(buttons([
        cancel("relay-cancel", &words, &inner.desk, &inner.opened),
        button,
      ]))
  }
}

impl Inner {
  fn hears<E: ?Sized>(self: &Arc<Self>) -> impl Fn(&E) + Send + Sync + 'static {
    let connecting = self.connecting.clone();
    move |_| connecting.forget()
  }

  fn connects(self: &Arc<Self>) {
    let ask = Ask::Connect {
      line: self.line.with_untracked(|line| line.trim().to_owned()),
      name: self.name.get_untracked(),
    };
    let (devices, own) = (devices_of(&self.desk), self.clone());
    let connected = async move { devices.ask(ask).await };
    self.connecting.run(&self.desk, connected, move |_| {
      own.desk.dialogs.close(&own.opened);
    });
  }
}

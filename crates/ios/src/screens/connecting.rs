use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::connect::{Says, alone, goes_back, goes_instead};
use crate::parts::buttons::{prominent, quiet};
use crate::phone::{Connection, Refusal};

pub struct ConnectingScreen {
  connection: Connection,
  attempt: u64,
}

impl Component for ConnectingScreen {
  type Props = Connection;

  fn create(ctx: &mut Ctx) -> Self {
    let (connection, navigator) = (ctx.props::<Connection>().clone(), ctx.navigator());
    let of = connection.clone();
    ctx.on_effect(move || {
      if let (Some(_), Some(navigator)) = (of.refused.get(), &navigator) {
        match of.tries.with_untracked(|tries| tries.is_typed) {
          true => drop(navigator.back()),
          false => navigator.replace("/failed"),
        }
      }
    });
    let attempt = connection.attempt();
    Self { connection, attempt }
  }

  /// It may also have been swiped away.
  fn on_unmounted(&self) {
    let is_over = self.connection.phone.with_untracked(Option::is_some);
    if !is_over {
      self.connection.gives_up(self.attempt);
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let relay = self.connection.tries.with(|tries| tries.relay.clone());
    let says = Says {
      symbol: "loader",
      title: words.t("connect.connecting"),
      text: words.t_args("connect.over_relay", [("relay", &*relay)]),
    };
    let (connection, attempt, back) = (self.connection.clone(), self.attempt, goes_back(ctx));
    let cancel = quiet("cancel", &words.t("connect.cancel"), Shade::Text, move || {
      connection.gives_up(attempt);
      back();
    });
    alone(ctx, &says, vec![cancel])
  }
}

/// After a code was scanned.
pub struct Failed;

impl Component for Failed {
  type Props = Connection;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, connection) = (Words::of(ctx), ctx.props::<Connection>().clone());
    let says = match connection.refused.get() {
      None | Some(Refusal::Code | Refusal::NoLine) => {
        let says = Says {
          symbol: "qr-code",
          title: words.t("connect.code_is_over"),
          text: words.t("connect.code_is_over_text"),
        };
        let scan = prominent("scan-again", &words.t("connect.scan_again"), goes_instead(ctx, "/scan"));
        let buttons = vec![scan, by_hand(ctx, &words)];
        return alone(ctx, &says, buttons);
      }
      Some(Refusal::Relay(relay)) => Says {
        symbol: "server-off",
        title: words.t("connect.relay_is_silent"),
        text: words.t_args("connect.relay_is_silent_text", [("relay", &*relay)]),
      },
      Some(Refusal::Other(why)) => Says {
        symbol: "server-off",
        title: words.t("connect.not_connected"),
        text: words.told(&why),
      },
    };
    let tries = goes_instead(ctx, "/connecting");
    let buttons = vec![
      prominent("again", &words.t("connect.again"), move || {
        connection.takes_the_same_again();
        tries();
      }),
      quiet(
        "another-code",
        &words.t("connect.another_code"),
        Shade::Text,
        goes_instead(ctx, "/scan"),
      ),
    ];
    alone(ctx, &says, buttons)
  }
}

pub struct NoCamera;

impl Component for NoCamera {
  type Props = Connection;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let says = Says {
      symbol: "camera-off",
      title: words.t("connect.no_camera"),
      text: words.t("connect.no_camera_text"),
    };
    let system = ctx.props::<Connection>().around.system.clone();
    let settings = prominent("open-settings", &words.t("connect.open_settings"), move || {
      system.opens_its_settings();
    });
    let buttons = vec![settings, by_hand(ctx, &words)];
    alone(ctx, &says, buttons)
  }
}

fn by_hand(ctx: &mut Ctx, words: &Words) -> Element {
  quiet(
    "by-hand",
    &words.t("connect.by_hand"),
    Shade::Text,
    goes_instead(ctx, "/by-hand"),
  )
}

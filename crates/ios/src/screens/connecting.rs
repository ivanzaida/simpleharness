use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::connect::{Says, alone, goes_back, goes_instead};
use crate::made_up::USUAL;
use crate::parts::buttons::{prominent, quiet};
use crate::phone::{Connection, Refusal};
use crate::stubs::Stub;

const A_MOMENT: Duration = Duration::from_millis(1500);

pub struct ConnectingScreen {
  ends: Timeout,
}

impl Component for ConnectingScreen {
  type Props = Connection;

  fn create(ctx: &mut Ctx) -> Self {
    let (connection, navigator) = (ctx.props::<Connection>().clone(), ctx.navigator());
    let ends = ctx.create_timeout(A_MOMENT, move || {
      let (Err(refusal), Some(navigator)) = (connection.finishes(), &navigator) else {
        return;
      };
      if connection.tries.with_untracked(|tries| tries.is_typed) {
        connection.refused.set(Some(refusal));
        navigator.back();
        return;
      }
      navigator.replace(match refusal {
        Refusal::Code => "/failed/code",
        Refusal::Relay(_) => "/failed/relay",
      });
    });
    ends.restart();
    Self { ends }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let relay = ctx.props::<Connection>().tries.with(|tries| tries.relay.clone());
    let says = Says {
      symbol: "loader",
      title: words.t("connect.connecting"),
      text: words.t_args("connect.over_relay", [("relay", &*relay)]),
    };
    let (ends, back) = (self.ends.clone(), goes_back(ctx));
    let cancel = quiet("cancel", &words.t("connect.cancel"), Shade::Text, move || {
      ends.cancel();
      back();
    });
    alone(ctx, &says, vec![cancel])
  }
}

pub struct CodeFailed;

impl Component for CodeFailed {
  type Props = ();

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let says = Says {
      symbol: "qr-code",
      title: words.t("connect.code_is_over"),
      text: words.t("connect.code_is_over_text"),
    };
    let scan = prominent("scan-again", &words.t("connect.scan_again"), goes_instead(ctx, "/scan"));
    let buttons = vec![scan, by_hand(ctx, &words)];
    alone(ctx, &says, buttons)
  }
}

pub struct RelayFailed;

impl Component for RelayFailed {
  type Props = Connection;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, connection) = (Words::of(ctx), ctx.props::<Connection>().clone());
    let relay = connection.tries.with(|tries| tries.relay.clone());
    let says = Says {
      symbol: "server-off",
      title: words.t("connect.relay_is_silent"),
      text: words.t_args("connect.relay_is_silent_text", [("relay", &*relay)]),
    };
    let tries = goes_instead(ctx, "/connecting");
    let buttons = vec![
      prominent("again", &words.t("connect.again"), move || {
        connection.takes_scanned(USUAL);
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
  type Props = ();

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
    let settings = prominent("open-settings", &words.t("connect.open_settings"), || {
      Stub::OpenSettings.stands_in();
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

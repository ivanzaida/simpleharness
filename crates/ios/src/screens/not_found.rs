use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;

use super::connect::{Says, alone};
use crate::parts::buttons::{only_words, prominent};
use crate::phone::Phone;
use crate::stubs::Stub;

pub struct NotFound;

impl Component for NotFound {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let words = Words::of(ctx);
    let [found, leaves] = std::array::from_fn(|_| ctx.navigator());
    let says = Says {
      symbol: ("wifi-off", 56.0),
      title: words.t_args("connect.gone", [("computer", &*phone.world.computer)]),
      text: words.t("connect.gone_text"),
    };
    let buttons = [
      prominent("again", &words.t("connect.again"), move || {
        Stub::TryAgain.stands_in();
        if let Some(navigator) = &found {
          navigator.back();
        }
        phone.is_connected.set(true);
      }),
      only_words("another", &words.t("connect.another"), move || {
        if let Some(navigator) = &leaves {
          navigator.back();
        }
      }),
    ];
    alone(ctx, says, 200.0, buttons)
  }
}

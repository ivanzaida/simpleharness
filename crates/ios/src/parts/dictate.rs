use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Interval};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::buttons::round_plain;
use crate::stubs::Stub;

const A_WORD: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub struct Heard {
  pub text: Signal<String>,
  pub listens: Signal<bool>,
  pub hears: String,
}

impl PartialEq for Heard {
  fn eq(&self, other: &Self) -> bool {
    self.text.id() == other.text.id() && self.listens.id() == other.listens.id()
  }
}

pub struct Dictate {
  speaks: Interval,
  said: Signal<usize>,
}

impl Component for Dictate {
  type Props = Heard;

  fn create(ctx: &mut Ctx) -> Self {
    let Heard { text, listens, hears } = ctx.props::<Heard>().clone();
    let words: Vec<String> = hears.split(' ').map(str::to_owned).collect();
    let said = Signal::new(0);
    let next = said.clone();
    let speaks = ctx.create_interval(A_WORD, move || {
      let number = next.get_untracked();
      if let Some(word) = words.get(number).filter(|_| listens.get_untracked()) {
        text.update(|text| {
          if !text.is_empty() {
            text.push(' ');
          }
          text.push_str(word);
        });
        next.set(number + 1);
      }
    });
    Self { speaks, said }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let listens = ctx.props::<Heard>().listens.clone();
    let is_on = listens.get();
    let words = Words::of(ctx);
    let (name, shade) = match is_on {
      true => (words.t("talk.dictate_ends"), Shade::Link),
      false => (words.t("talk.dictate"), Shade::Text),
    };
    let (speaks, said) = (self.speaks.clone(), self.said.clone());
    round_plain("dictate", name, "mic", 20.0, shade, move || {
      Stub::Dictate.stands_in();
      listens.set(!is_on);
      match is_on {
        true => speaks.stop(),
        false => {
          said.set(0);
          speaks.restart();
        }
      }
    })
  }
}

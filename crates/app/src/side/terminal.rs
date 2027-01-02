mod of_window;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::terminal::{self, Runs, Shell, Types};
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::terminal::{Closing, Does, Terminal};

pub use self::of_window::{OfChat, Terminals};
use crate::desk::Desk;
use crate::side::panes::OnePaneProps;

const ALL: Dimension = Dimension::Pct(100.0);

pub struct TerminalOfChat {
  of: Arc<OfChat>,
  there: Memo<Option<Arc<terminal::Terminal>>>,
  led: Ref<u64>,
  on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

impl Component for TerminalOfChat {
  type Props = OnePaneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<OnePaneProps>().chat.clone());
    let of = desk.terminals.of(&chat);
    let there = {
      let (known, number) = (desk.known.clone(), chat.number.clone());
      ctx.memo(move || {
        let (number, all) = (number.get(), known.terminals().all().get());
        all.get(&number?).cloned()
      })
    };
    let on_press = {
      let of = of.clone();
      move |does| desk.terminals.does(&of, does)
    };
    Self {
      of,
      there,
      led: ctx.create_ref(0),
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<OnePaneProps>().chat.clone();
    let (there, refused, asked_about) = (self.there.get(), self.of.refused().get(), self.of.closing().get());
    // Kept while this is there: one that comes back to its chat is not to take the focus for what was asked before.
    if let Some(led) = self.of.is_led() {
      self.led.set(led);
    }
    let folder = match &there {
      Some(there) => there.folder.clone(),
      None => chat.works_in().unwrap_or_default(),
    };
    let shell = match (refused, &there) {
      (Some(why), _) => Shell::NotStarted(why),
      (None, Some(there)) => there.shell.clone(),
      (None, None) => Shell::Works(Runs::Nothing),
    };
    let asks_for_focus = self.led.get();
    let terminal = Terminal {
      folder: folder.into(),
      shell,
      types: there.as_ref().map_or_else(Types::default, |there| there.types.clone()),
      screen: self.of.screen().get(),
      asks_for_focus,
      closing: asked_about.map(|runs| Closing { runs, asks_for_focus }),
      is_a_mac: IS_A_MAC,
      on_press: self.on_press.clone(),
    };
    let [comes, goes] = [true, false].map(|is_in| {
      let of = self.of.clone();
      move || of.has_the_focus(is_in)
    });
    Column::new()
      .size(ALL, ALL)
      .on_focus(comes)
      .on_blur(goes)
      .child(Element::from(terminal))
  }

  fn on_unmounted(&self) {
    self.of.has_the_focus(false);
  }
}

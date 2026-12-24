use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::Ask;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, choice};
use simpleharness_ui::signals::set;
use simpleharness_ui::under_box::{Opens, mode_menu};
use simpleharness_ui::words::mode_symbol;

use crate::chat::after_choice::AfterChoice;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct ModeMenuProps {
  pub chat: OpenChat,
  pub handle: Handle,
  pub opens: Opens,
}

pub struct ModeMenu {
  desk: Desk,
  changes: Errand,
  after_choice: AfterChoice,
}

impl Component for ModeMenu {
  type Props = ModeMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ModeMenuProps { chat, handle, .. } = ctx.props::<ModeMenuProps>();
    Self {
      after_choice: AfterChoice::new(&desk, chat, handle),
      desk,
      changes: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ModeMenuProps { chat, handle, opens } = ctx.props::<ModeMenuProps>().clone();
    let menu = mode_menu(&handle, opens).id("mode-menu");
    if !handle.is_open() {
      return menu;
    }
    let (now, is_busy) = (chat.mode(), self.changes.is_busy());
    let modes = [
      ("read", Mode::Read),
      ("write", Mode::Write),
      ("autopilot", Mode::Autopilot),
    ];
    let words = Words::of(ctx);
    let lines = modes.map(|(id, mode)| {
      let (desk, changes, chat) = (self.desk.clone(), self.changes.clone(), chat.clone());
      let then = self.after_choice.chosen();
      choice(mode_symbol(mode), &words.mode(mode), &words.mode_says(mode))
        .id(format!("choose-mode-{id}"))
        .checked(mode == now)
        .disabled(is_busy)
        .on_select(move || {
          choose(&desk, &changes, &chat, mode);
          then();
        })
    });
    menu.items(lines)
  }
}

fn choose(desk: &Desk, changes: &Errand, chat: &OpenChat, mode: Mode) {
  let Some(number) = chat.number.get_untracked() else {
    set(&chat.chosen_mode, Some(mode));
    return;
  };
  let (known, refused) = (desk.known.clone(), chat.refused.clone());
  let ask = Ask::Mode { chat: number, mode };
  let asks = async move {
    if let Err(refusal) = known.ask(ask).await {
      refused.set(Some(refusal.into()));
    }
    Ok(())
  };
  changes.run(desk, asks, |()| {});
}

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Effect;
use lurq::node::Element;
use simpleharness_ui::agent_menu;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::under_box::Opens;

use crate::chat::after_choice::AfterChoice;
use crate::chat::agent_menu::{manage_accounts, open_at};
use crate::chat::models::instead::{AccountLine, account_line};
use crate::desk::Desk;
use crate::known::{Choosing, Known, OpenChat};
use crate::place::{Page, Place};

#[derive(Clone, PartialEq)]
pub struct AccountMenuProps {
  pub chat: OpenChat,
  pub handle: Handle,
}

pub struct AccountMenu {
  desk: Desk,
  after_choice: AfterChoice,
  _asks: Effect,
}

impl Component for AccountMenu {
  type Props = AccountMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let AccountMenuProps { chat, handle } = ctx.props::<AccountMenuProps>().clone();
    Self {
      after_choice: AfterChoice::new(&desk, &chat, &handle),
      _asks: desk.known.asks_for_usage({
        let known = desk.known.clone();
        move || match chat.goes_with() {
          Some(with) if handle.is_open() => known.accounts_of_the_same_agent(&with.account),
          _ => Vec::new(),
        }
      }),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AccountMenuProps { chat, handle } = ctx.props::<AccountMenuProps>().clone();
    let is_new = chat.number.get().is_none();
    let opens = if is_new { Opens::Below } else { Opens::Above };
    let menu = agent_menu::accounts(&handle, opens).id("account-menu");
    if !handle.is_open() {
      return menu;
    }
    let known = &self.desk.known;
    let Some(with) = chat.goes_with() else {
      return menu;
    };
    let is_now = |id: &str| with.account == id;
    let own = known
      .agents()
      .into_iter()
      .find(|agent| agent.accounts.iter().any(|account| is_now(&account.id)));
    let Some(agent) = own else {
      return menu;
    };
    let lines = agent.accounts.iter().map(|account| {
      let model = known.model_of(&known.with_account(&with, &account.id));
      let AccountLine { line, works } = account_line(ctx, &self.desk, account, model.as_deref());
      let (known, chat, id) = (known.clone(), chat.clone(), account.id.clone());
      let then = self.after_choice.chosen();
      line
        .id(format!("account-{id}"))
        .checked(is_now(&id))
        .on_select(move || match works {
          true => {
            choose(&known, &chat, &id);
            then();
          }
          false => open_at(&known, &chat, &id),
        })
    });
    let desk = self.desk.clone();
    let manage = manage_accounts(ctx).on_select(move || desk.places.go(Place::Settings(Page::Agents)));
    menu.lines(lines).separator().item(manage)
  }
}

fn choose(known: &Known, chat: &OpenChat, account: &str) {
  if let Some(with) = chat.goes_with()
    && with.account != account
  {
    chat.chosen.set(Some(known.with_account(&with, account)));
    chat.chose(Choosing::Agent, Ok(()));
  }
}

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Shown;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::rows::{ChatRow, Mark, button};

use super::filed::Files;
use super::here::Here;
use super::onward::Onward;
use crate::chats::menu::{ChatMenu, ChatMenuProps};
use crate::chats::rename::{NameField, NameFieldProps};
use crate::desk::Desk;
use crate::place::{NamedAt, Place, Renaming};

const ALL: Dimension = Dimension::Pct(100.0);
const MINUTE: u64 = 60_000;

pub struct ListedChat {
  chat: ChatId,
  desk: Desk,
  stands: Memo<Option<(Arc<Shown>, Option<Mark>)>>,
  is_open: Memo<bool>,
  is_renamed: Memo<bool>,
  here: Here,
  asked: Memo<u64>,
  scrolls_for: Ref<u64>,
  onward: Onward,
  leads: Memo<u64>,
  row: ElementRef,
  menu: Handle,
  was_menu_open: Ref<bool>,
  on_click: Arc<dyn Fn() + Send + Sync>,
  on_menu: Arc<dyn Fn((f32, f32)) + Send + Sync>,
}

impl Component for ListedChat {
  type Props = ChatId;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let chat = *ctx.props::<ChatId>();
    let files = ctx.use_context::<Files>().expect("the sidebar provides them");
    let stands = {
      let known = desk.known.clone();
      ctx.memo(move || {
        let shown = files.with(|files| files.chat(chat).cloned())?;
        let mark = known.mark(&shown);
        Some((shown, mark))
      })
    };
    let (now, renaming) = (desk.places.now().clone(), desk.places.renaming().clone());
    let renamed_here = Renaming {
      chat,
      at: NamedAt::Sidebar,
    };
    let here = ctx.use_context::<Here>().expect("the sidebar provides it");
    let onward = ctx.use_context::<Onward>().expect("the sidebar provides it");
    let (menu, row) = (Handle::new(ctx), ElementRef::new());
    onward.watches(ctx, chat, &row, &menu);
    let (opens, at_point) = (desk.clone(), menu.clone());
    Self {
      chat,
      desk,
      stands,
      is_open: ctx.memo(move || now.with(|now| *now == Place::Chat(chat))),
      is_renamed: ctx.memo(move || renaming.get() == Some(renamed_here)),
      asked: here.asked().last_for(ctx, chat),
      scrolls_for: ctx.create_ref(0),
      here,
      leads: onward.asked().last_for(ctx, chat),
      onward,
      row,
      menu,
      was_menu_open: ctx.create_ref(false),
      on_click: Arc::new(move || opens.places.go(Place::Chat(chat))),
      on_menu: Arc::new(move |point| at_point.open_at(point)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = self.chat;
    let whole = Column::new().width(ALL).ref_element(self.row.clone());
    let Some((shown, mark)) = self.stands.get() else {
      return whole;
    };
    let asked = self.asked.get();
    if self.here.is_news(asked) {
      ctx.scroll_into_view(&self.row);
      self.scrolls_for.set(asked);
    }
    let leads = self.leads.get();
    if self.onward.asked().is_news(leads) {
      ctx.focus(&self.row);
      self.onward.asked().answers(leads);
    }
    let (id, is_menu_open) = (format!("chat-{chat}"), self.menu.is_open());
    let words = Words::of(ctx);
    let more = button(ctx, "ellipsis", &words.t("sidebar.more")).id(format!("{id}-more"));
    // A row that renders within a minute would else say more than the others, which say what was so when it began.
    let now = self.desk.clock.by_the_minute();
    let now = now - now % MINUTE;
    let at = NamedAt::Sidebar;
    let row = ChatRow {
      id: id.into(),
      name: words.chat_name(&shown.chat).to_string(),
      mark,
      age: words.ago(shown.chat.changed, now).to_string(),
      is_selected: self.is_open.get(),
      menu: Some(self.menu.on(more).mount(ctx)),
      renaming: self
        .is_renamed
        .get()
        .then(|| ctx.mount_keyed::<NameField>("name", NameFieldProps { chat, at })),
      on_click: self.on_click.clone(),
      on_menu: self.on_menu.clone(),
    };
    self.was_menu_open.update(|was_open| *was_open |= is_menu_open);
    let menu = self.was_menu_open.get().then(|| {
      let handle = self.menu.clone();
      ctx.mount_keyed::<ChatMenu>("menu", ChatMenuProps { chat, handle, at })
    });
    whole.child(row.with_open_menu(is_menu_open)).with_children(menu)
  }

  /// The sidebar can lose its place in the pass in which the row is asked for. lurq then renders the row, but lays it out
  /// nowhere and scrolls to nothing.
  fn after_layout(&self) {
    self.here.asked().answers(self.scrolls_for.get());
  }

  fn on_unmounted(&self) {
    self.onward.leaves(self.chat);
  }
}

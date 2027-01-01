use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::rows::{ChatRow, Elsewhere, button};
use simpleharness_ui::words::Ago;

use super::filed::{FiledChat, Files};
use super::here::Here;
use super::onward::Onward;
use crate::chats::menu::{ChatMenu, ChatMenuProps};
use crate::chats::rename::{NameField, NameFieldProps};
use crate::computers::{ChatAt, Computers};
use crate::other_version::reached;
use crate::place::{NamedAt, Place, Renaming};
use crate::way::Computer;

const ALL: Dimension = Dimension::Pct(100.0);
const MINUTE: u64 = 60_000;

type Stands = (FiledChat, Ago, Option<Elsewhere>);

#[derive(Clone)]
pub struct WithFocusOrName(pub Signal<BTreeSet<ChatAt>>);

impl WithFocusOrName {
  fn has(&self, chat: ChatAt, has: bool) {
    if self.0.with_untracked(|chats| chats.contains(&chat)) != has {
      self.0.update(|chats| match has {
        true => chats.extend([chat]),
        false => chats.retain(|other| *other != chat),
      });
    }
  }
}

pub struct ListedChat {
  chat: ChatAt,
  stands: Memo<Option<Stands>>,
  is_open: Memo<bool>,
  is_renamed: Memo<bool>,
  here: Here,
  asked: Memo<u64>,
  scrolls_for: Ref<u64>,
  onward: Onward,
  leads: Memo<u64>,
  leads_for: Ref<u64>,
  row: ElementRef,
  menu: Handle,
  was_menu_open: Ref<bool>,
  on_click: Arc<dyn Fn() + Send + Sync>,
  on_menu: Arc<dyn Fn((f32, f32)) + Send + Sync>,
}

impl Component for ListedChat {
  type Props = ChatAt;

  fn create(ctx: &mut Ctx) -> Self {
    let chat = *ctx.props::<ChatAt>();
    let computers = Computers::of_window(ctx);
    let desk = computers.of_untracked(chat.on);
    // It is gone in a moment, and the row with it.
    let desk = desk.unwrap_or_else(|| computers.here().clone());
    ctx.provide(desk.clone());
    let files = ctx.use_context::<Files>().expect("the sidebar provides them");
    let stands = {
      let (known, clock) = (desk.known.clone(), desk.clock.clone());
      ctx.memo(move || {
        // Before the chat is looked for: a memo follows only what its first run has read.
        let now = clock.by_the_minute();
        // A row that changes within a minute would else be older than the others, which say what was so when it began.
        let now = now - now % MINUTE;
        let reached = reached(&known);
        let own = files.with(|files| files.chat(chat).cloned())?;
        let ago = Ago::of(own.shown.chat.changed, now);
        let computer = known.elsewhere().filter(|_| chat.on != Computer::THIS);
        let elsewhere = computer.map(|computer| Elsewhere {
          computer: computer.into(),
          reached,
        });
        Some((own, ago, elsewhere))
      })
    };
    let (stop, renaming) = (computers.way().stop().clone(), desk.places.renaming().clone());
    let renamed_here = Renaming {
      chat: chat.chat,
      at: NamedAt::Sidebar,
    };
    let here = ctx.use_context::<Here>().expect("the sidebar provides it");
    let onward = ctx.use_context::<Onward>().expect("the sidebar provides it");
    let is_renamed = ctx.memo(move || renaming.get() == Some(renamed_here));
    let (menu, row) = (Handle::new(ctx), ElementRef::new());
    onward.watches(ctx, chat, &row, &menu);
    let at_point = menu.clone();
    let with_focus_or_name = ctx.use_context::<WithFocusOrName>().expect("the project provides it");
    ctx.on_effect({
      let (is_renamed, row) = (is_renamed.clone(), row.clone());
      move || with_focus_or_name.has(chat, is_renamed.get() || row.focus_visible_within())
    });
    Self {
      chat,
      stands,
      is_open: ctx.memo(move || stop.with(|stop| *stop == chat.place())),
      is_renamed,
      asked: here.asked().last_for(ctx, chat),
      scrolls_for: ctx.create_ref(0),
      here,
      leads: onward.asked().last_for(ctx, chat),
      leads_for: ctx.create_ref(0),
      onward,
      row,
      menu,
      was_menu_open: ctx.create_ref(false),
      on_click: Arc::new(move || desk.places.go(Place::Chat(chat.chat))),
      on_menu: Arc::new(move |point| at_point.open_at(point)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = self.chat;
    let whole = Column::new().width(ALL).ref_element(self.row.clone());
    let Some((FiledChat { shown, mark }, ago, elsewhere)) = self.stands.get() else {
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
      self.leads_for.set(leads);
    }
    let (id, is_menu_open) = (format!("chat-{}", chat.id()), self.menu.is_open());
    let words = Words::of(ctx);
    let more = button(ctx, "ellipsis", &words.t("sidebar.more")).id(format!("{id}-more"));
    let at = NamedAt::Sidebar;
    let row = ChatRow {
      id: id.into(),
      name: words.chat_name(&shown.chat).to_string(),
      elsewhere,
      mark,
      agent: shown.chat.agent_at_work.as_deref().map(Arc::from),
      next_message: shown.chat.next_planned,
      age: words.ago(ago).to_string(),
      is_selected: self.is_open.get(),
      menu: Some(self.menu.on(more).mount(ctx)),
      renaming: self
        .is_renamed
        .get()
        .then(|| ctx.mount_keyed::<NameField>("name", NameFieldProps { chat: chat.chat, at })),
      on_click: self.on_click.clone(),
      on_menu: self.on_menu.clone(),
    };
    self.was_menu_open.update(|was_open| *was_open |= is_menu_open);
    let menu = self.was_menu_open.get().then(|| {
      let handle = self.menu.clone();
      let chat = chat.chat;
      ctx.mount_keyed::<ChatMenu>("menu", ChatMenuProps { chat, handle, at })
    });
    whole.child(row.with_open_menu(is_menu_open)).with_children(menu)
  }

  /// The sidebar can lose its place in the pass in which the row is asked for. lurq then renders the row, but lays it out
  /// nowhere and scrolls to nothing.
  fn after_layout(&self) {
    self.here.asked().answers(self.scrolls_for.get());
    self.onward.asked().answers(self.leads_for.get());
    self.onward.after_layout_of_row(self.chat, &self.row, &self.menu);
  }

  fn on_unmounted(&self) {
    self.onward.unmounts(self.chat);
  }
}

mod adds;
mod following;
mod works;

use std::collections::HashSet;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{Choices, PaneTabs, Press, Tab, framed};
use simpleharness_ui::words::split_path;

use self::adds::CanOpen;
pub use self::following::{Following, Got};
use self::works::Works;
use crate::desk::Desk;
use crate::frame::room::focus::way_in;
use crate::frame::room::{Layout, Part};
use crate::known::OpenChat;
use crate::place::{OpenTabs, Pane};
use crate::side::browser::Browser;
use crate::side::changes::{Changes, Proposed, title_of};
use crate::side::file::File;

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
pub struct PanesProps {
  pub chat: OpenChat,
}

pub struct Panes {
  desk: Desk,
  layout: Option<Layout>,
  focus: FocusHandle,
  way_in: ElementRef,
  stood: Ref<Option<Standing>>,
  kept: Ref<HashSet<String>>,
  can_open: Memo<CanOpen>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  adds: Arc<dyn Fn(Arc<str>) + Send + Sync>,
}

#[derive(Clone)]
struct Standing {
  pane: Option<Pane>,
  place: ElementRef,
}

impl Standing {
  /// Another helper is chosen within the pane, while each change to be allowed has one of its own.
  fn is_still(&self, pane: Option<&Pane>) -> bool {
    match (&self.pane, pane) {
      (Some(before), Some(now @ Pane::Proposed { .. })) => before == now,
      (Some(before), Some(now)) => before.is_like(now),
      (before, now) => before.is_none() && now.is_none(),
    }
  }
}

impl Component for Panes {
  type Props = PanesProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<PanesProps>().chat.clone());
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (desk, chat) = (desk.clone(), chat.clone());
      Arc::new(move |press| does(&desk, &chat, press))
    };
    Self {
      layout: ctx.use_context::<Layout>(),
      focus: ctx.focus_handle(),
      way_in: ElementRef::new(),
      stood: Ref::new(None),
      kept: Ref::new(HashSet::new()),
      can_open: ctx.memo(move || CanOpen::now(&chat)),
      adds: {
        let on_press = on_press.clone();
        Arc::new(move |key| on_press(Press::Add(key)))
      },
      on_press,
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<PanesProps>().chat.clone();
    let (side, words) = (&self.desk.side, Words::of(ctx));
    let (opened, is_large, is_led) = (side.opened().get(), side.large().get(), side.led().get().is_some());
    let front = opened.front().cloned();
    let (place, focus_goes_elsewhere) = self.stands(ctx, front.as_ref());
    let adds = self.can_open.get().choices(&words);
    let holds = self.mounts(ctx, &chat, &opened).unwrap_or_else(|| {
      Element::from(Choices {
        choices: adds.clone(),
        on_press: self.adds.clone(),
      })
    });
    let tabs = PaneTabs {
      id: "panes".into(),
      tabs: opened.tabs.iter().map(|pane| tab(&words, &chat, pane)).collect(),
      front: front.as_ref().map(Pane::key),
      adds,
      is_large,
      focus_goes_elsewhere,
      on_press: self.on_press.clone(),
    };
    let holds = Column::new().size(ALL, ALL).ref_element(place).child(holds);
    // In a row it takes only its share, and leaves the rest to the chat.
    Column::new()
      .size(ALL, ALL)
      .flex(1.0)
      .min_width(0.0)
      .with_children(is_led.then(|| way_in(side.way_in(), &self.focus).key("led-in")))
      .child(way_in(&self.way_in, &self.focus).key("way-in"))
      .child(framed(tabs, holds))
  }
}

impl Panes {
  /// One that was in front is kept offstage until its tab is closed: how far it was scrolled and what was chosen in it is as it
  /// was once it is back. The browser keeps its pages by itself, and none goes on where nobody sees it.
  fn mounts(&self, ctx: &mut Ctx, chat: &OpenChat, opened: &OpenTabs) -> Option<Element> {
    let (before, mut kept, mut shown) = (self.kept.get(), HashSet::new(), None);
    for pane in opened.tabs.iter() {
      let (key, is_front) = (key_of(chat, pane), opened.front() == Some(pane));
      if !is_front && (*pane == Pane::Browser || !before.contains(&key)) {
        continue;
      }
      let props = OnePaneProps {
        chat: chat.clone(),
        pane: pane.clone(),
      };
      let mounted = mount(ctx, &key, props, is_front);
      shown = is_front.then_some(mounted).or(shown);
      kept.insert(key);
    }
    self.kept.set(kept);
    shown
  }

  /// What takes the place of something with the focus takes that over, at its tab, unless the focus is on its way elsewhere.
  fn stands(&self, ctx: &Ctx, front: Option<&Pane>) -> (ElementRef, bool) {
    let stood = self.stood.get();
    if let Some(before) = stood.as_ref().filter(|before| before.is_still(front)) {
      return (before.place.clone(), false);
    }
    let had_focus = stood.is_some_and(|before| before.place.focus_visible_within_signal().get_untracked());
    let is_leaving = |layout: &Layout| {
      let focus = layout.focus();
      focus.takes_that_it_was_led_back() || focus.is_leaving_for_the_message_box(Part::Panes)
    };
    let is_leaving = self.layout.as_ref().is_some_and(is_leaving);
    if had_focus && !is_leaving {
      ctx.focus(&self.way_in);
    }
    let place = ElementRef::new();
    self.stood.set(Some(Standing {
      pane: front.cloned(),
      place: place.clone(),
    }));
    (place, is_leaving)
  }
}

fn key_of(chat: &OpenChat, pane: &Pane) -> String {
  match pane {
    // Questions of two chats can have the same number.
    Pane::Proposed { question } => format!("proposed-{}-{question}", chat.identity),
    Pane::File { path } => format!("file-{path}-of-{}", chat.works_in().unwrap_or_default()),
    _ => pane.key().to_string(),
  }
}

fn mount(ctx: &mut Ctx, key: &str, props: OnePaneProps, is_front: bool) -> Element {
  match &props.pane {
    Pane::Changes { .. } => ctx.mount_keyed_offstage::<Changes>(key, props, is_front),
    Pane::Proposed { .. } => ctx.mount_keyed_offstage::<Proposed>(key, props, is_front),
    Pane::File { .. } => ctx.mount_keyed_offstage::<File>(key, props, is_front),
    Pane::Helpers { .. } | Pane::Tasks { .. } => ctx.mount_keyed_offstage::<Works>(key, props, is_front),
    Pane::Browser => ctx.mount_keyed::<Browser>(key, props),
  }
}

fn tab(words: &Words, chat: &OpenChat, pane: &Pane) -> Tab {
  let (symbol, name, whole) = match pane {
    Pane::Changes { .. } => ("file-diff", words.t("panes.changes"), None),
    Pane::Proposed { question } => ("pencil", words.t(title_of(chat, *question)), None),
    Pane::File { path } => {
      let name = written_out(split_path(path).0);
      ("file-code", name.into(), Some(written_out(path).into()))
    }
    Pane::Helpers { .. } => ("bot", words.t("panes.helpers"), None),
    Pane::Tasks { .. } => ("square-terminal", words.t("panes.background_tasks"), None),
    Pane::Browser => ("globe", words.t("browser.title"), None),
  };
  Tab {
    key: pane.key(),
    symbol,
    name,
    whole,
  }
}

fn does(desk: &Desk, chat: &OpenChat, press: Press) {
  let side = &desk.side;
  let opened = side.opened().get_untracked();
  let of = |key: &Arc<str>| opened.tabs.iter().find(|pane| pane.key() == *key).cloned();
  match press {
    Press::Front(key) => {
      if let Some(pane) = of(&key) {
        side.goes_to(pane);
      }
    }
    Press::Add(key) => match of(&key).or_else(|| adds::pane_of(&key)) {
      Some(Pane::Browser) if opened.shown() == Some(&Pane::Browser) => desk.pages.add(chat),
      Some(pane) => side.open(pane),
      None => {}
    },
    Press::CloseTab(key) => {
      let Some(pane) = of(&key) else { return };
      if pane == Pane::Browser && !desk.pages.may_put_away(chat) {
        // It asks in its own pane.
        side.open(pane);
        return;
      }
      side.close(&pane);
      if !side.opened().get_untracked().is_open {
        desk.places.to_message_box();
      }
    }
    Press::Enlarge => side.enlarge(!side.large().get_untracked()),
    Press::Close => {
      side.put_away();
      // The focus was on the cross, which is gone.
      desk.places.to_message_box();
    }
  }
}

#[derive(Clone, PartialEq)]
pub struct OnePaneProps {
  pub chat: OpenChat,
  pub pane: Pane,
}

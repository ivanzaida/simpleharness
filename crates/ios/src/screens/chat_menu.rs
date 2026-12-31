use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::app::theme::ShadowStyle;
use lurq::components::{Button, Column, ReturnKey, Row, Stack, TextInputController};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use super::chat::Shown;
use crate::look::{BAR, BUBBLE, GROUP, MARGIN, PRESSED, Size, TOUCH, line, symbol, wrapped};
use crate::parts::bar::{over, with_title};
use crate::parts::buttons::{round_glass, round_strong};
use crate::parts::{ALL, divider, field};
use crate::phone::Now;
use crate::stubs::Stub;

const WIDTH: f32 = 250.0;
const WITH_A_REASON: f32 = 56.0;
const UNDER_THE_BUTTON: f32 = 3.0;
const BESIDE: f32 = 12.0;

/// What the three dots of a chat lead to. Only one of the three is ever true.
#[derive(Clone)]
pub struct Menu {
  pub shown: Shown,
  pub is_open: Signal<bool>,
  pub renames: Signal<bool>,
  pub deletes: Signal<bool>,
}

impl Menu {
  pub fn new(shown: &Shown) -> Self {
    let [is_open, renames, deletes] = std::array::from_fn(|_| Signal::new(false));
    Self {
      shown: shown.clone(),
      is_open,
      renames,
      deletes,
    }
  }
}

impl PartialEq for Menu {
  fn eq(&self, other: &Self) -> bool {
    self.shown == other.shown && self.is_open.id() == other.is_open.id()
  }
}

pub struct Bar;

impl Component for Bar {
  type Props = Menu;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Menu {
      shown,
      is_open,
      renames,
      ..
    } = ctx.props::<Menu>().clone();
    if renames.get() {
      return Element::new();
    }
    let more = Words::of(ctx).t("talk.more");
    let more = round_glass(ctx, "more", more, "ellipsis", move || is_open.set(true));
    let title = shown.phone.live(&shown.id).title.get();
    with_title(ctx, Shade::Panel, &title, Some(&shown.chat().0.name), Some(more))
  }
}

pub struct OverTheChat;

impl Component for OverTheChat {
  type Props = Menu;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let menu = ctx.props::<Menu>().clone();
    if menu.renames.get() {
      return ctx.mount_keyed::<Rename>("rename", menu);
    }
    match menu.is_open.get() {
      true => opened(ctx, &menu),
      false => Element::new(),
    }
  }
}

/// It takes every touch beside what is open.
fn beside(id: &str, name: Arc<str>, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  Button::empty()
    .id(id)
    .name(name)
    .size(ALL, ALL)
    .on_click(move |_| on_click())
    .into()
}

fn below_the_bar(ctx: &mut Ctx, sides: f32, inside: impl Into<Element>) -> Element {
  Column::new()
    .size(ALL, ALL)
    .padding_top(ctx.safe_area().top + BAR + UNDER_THE_BUTTON)
    .padding_horizontal(sides)
    .align_items(Alignment::End)
    .overflow_visible()
    .hit_test(HitTestBehavior::ContentOnly)
    .child(inside)
    .into()
}

fn opened(ctx: &mut Ctx, menu: &Menu) -> Element {
  let words = Words::of(ctx);
  let live = menu.shown.phone.live(&menu.shown.id);
  let is_archived = live.is_archived.get();
  let keeps = match menu.shown.phone.now(menu.shown.chat().1) {
    Now::AtWork => Some(words.t("talk.menu.still_working")),
    now if now.needs_the_person() => Some(words.t("talk.menu.waits_for_you")),
    _ => None,
  };
  let does = |stub: Stub, then: &Signal<bool>| {
    let (is_open, then) = (menu.is_open.clone(), then.clone());
    move || {
      stub.stands_in();
      is_open.set(false);
      then.set(true);
    }
  };
  let rename = menu_row(
    "menu-rename",
    "pencil",
    &words.t("talk.menu.rename"),
    Shade::Text,
    does(Stub::RenameChat, &menu.renames),
  );
  let archive = match keeps {
    _ if is_archived => {
      let (is_open, archived) = (menu.is_open.clone(), live.is_archived.clone());
      let bring_back = words.t("talk.menu.bring_back");
      menu_row(
        "menu-bring-back",
        "archive-restore",
        &bring_back,
        Shade::Text,
        move || {
          Stub::ArchiveChat.stands_in();
          is_open.set(false);
          archived.set(false);
        },
      )
    }
    Some(why) => cannot("menu-archive", "archive", &words.t("talk.menu.archive"), &why),
    None => {
      let archives = does(Stub::ArchiveChat, &live.is_archived);
      let navigator = ctx.navigator();
      menu_row(
        "menu-archive",
        "archive",
        &words.t("talk.menu.archive"),
        Shade::Text,
        move || {
          archives();
          if let Some(navigator) = &navigator {
            navigator.back();
          }
        },
      )
    }
  };
  let (is_open, deletes) = (menu.is_open.clone(), menu.deletes.clone());
  let delete = menu_row(
    "menu-delete",
    "trash-2",
    &words.t("talk.menu.delete"),
    Shade::Removed,
    move || {
      is_open.set(false);
      deletes.set(true);
    },
  );
  let line = Column::new()
    .width(ALL)
    .padding_vertical(4.0)
    .child(divider(Shade::Edge, MARGIN, MARGIN));
  let items = Column::new()
    .id("menu")
    .width(WIDTH)
    .padding_vertical(8.0)
    .rounded(GROUP)
    .background(Shade::Raised)
    .border_inside(1.0, Shade::Line)
    .box_shadow(ShadowStyle::Md)
    .child(rename)
    .child(archive)
    .child(line)
    .child(delete);
  let is_open = menu.is_open.clone();
  Stack::new()
    .size(ALL, ALL)
    .child(beside("menu-beside", words.t("talk.menu.close"), move || {
      is_open.set(false)
    }))
    .child(below_the_bar(ctx, MARGIN, items))
    .into()
}

fn menu_row(
  id: &str,
  of: &'static str,
  says: &str,
  shade: Shade,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  Button::empty()
    .id(id)
    .width(ALL)
    .height(TOUCH)
    .padding_horizontal(MARGIN)
    .spacing(BESIDE)
    .align_items(Alignment::Center)
    .justify(Justify::Start)
    .active(|style| style.opacity(PRESSED))
    .child(symbol(of).size(20.0).color(Shade::Soft))
    .child(line(says, Size::Body, shade).max_lines(1))
    .on_click(move |_| on_click())
    .into()
}

fn cannot(id: &str, of: &'static str, says: &str, why: &str) -> Element {
  let both = Column::new()
    .child(line(says, Size::Body, Shade::Soft).max_lines(1))
    .child(line(why, Size::Footnote, Shade::Soft).max_lines(1));
  Row::new()
    .id(id)
    .width(ALL)
    .min_height(WITH_A_REASON)
    .padding_horizontal(MARGIN)
    .spacing(BESIDE)
    .align_items(Alignment::Center)
    .child(symbol(of).size(20.0).color(Shade::Soft))
    .child(both)
    .into()
}

struct Rename {
  field: TextInputController,
  names: Names,
}

#[derive(Clone)]
struct Names {
  shown: Shown,
  text: Signal<String>,
  refused: Signal<Option<String>>,
  renames: Signal<bool>,
}

impl Names {
  fn save(&self) {
    let name = self.text.get_untracked();
    match self.shown.phone.rename(&self.shown.id, &name) {
      Ok(()) => self.renames.set(false),
      Err(why) => self.refused.set(Some(why)),
    }
  }

  fn saves(&self) -> impl Fn() + Send + Sync + 'static {
    let own = self.clone();
    move || own.save()
  }
}

impl Component for Rename {
  type Props = Menu;

  fn create(ctx: &mut Ctx) -> Self {
    let Menu { shown, renames, .. } = ctx.props::<Menu>().clone();
    let title = shown.phone.live(&shown.id).title.get_untracked();
    let field = TextInputController::new();
    field.focus(ctx);
    Self {
      field,
      names: Names {
        shown,
        text: Signal::new(title),
        refused: ctx.signal(None),
        renames,
      },
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let refused = self.names.refused.get();
    let renames = self.names.renames.clone();
    let cancel = round_glass(ctx, "rename-cancel", words.t("talk.rename.cancel"), "x", move || {
      renames.set(false);
    });
    let submits = self.names.clone();
    let name = words.t("talk.rename.name");
    let field = field(ctx, "rename-field", self.names.text.clone(), &name, Size::Body)
      .controller(self.field.clone())
      .single_line()
      .return_key(ReturnKey::Done)
      .flex(1.0)
      .min_width(0.0)
      .on_key_down(move |event: KeyboardEvent| {
        if event.key == "Enter" && !event.composing {
          event.prevent_default();
          submits.save();
        }
      });
    let edge = if refused.is_some() {
      Shade::Attention
    } else {
      Shade::Focus
    };
    let pill = Row::new()
      .flex(1.0)
      .min_width(0.0)
      .height(TOUCH)
      .padding_horizontal(MARGIN)
      .align_items(Alignment::Center)
      .rounded(Radius::Full)
      .background(Shade::Frame)
      .border_inside(1.0, edge)
      .child(field);
    let save = words.t("talk.rename.save");
    let row = Row::new()
      .width(ALL)
      .spacing(BESIDE)
      .align_items(Alignment::Center)
      .overflow_visible()
      .child(cancel)
      .child(pill)
      .child(round_strong(
        "rename-save",
        save.clone(),
        "check",
        TOUCH,
        self.names.saves(),
      ));
    let why = refused.map(|why| {
      let why = Column::new()
        .id("rename-refused")
        .width(ALL)
        .padding_horizontal(MARGIN)
        .padding_vertical(12.0)
        .rounded(BUBBLE)
        .background(Shade::Raised)
        .border_inside(1.0, Shade::Line)
        .box_shadow(ShadowStyle::Md)
        .child(wrapped(&why, Size::Subhead, Shade::Attention).width(ALL));
      below_the_bar(ctx, MARGIN + TOUCH + BESIDE, why)
    });
    Stack::new()
      .size(ALL, ALL)
      .child(beside("rename-beside", save, self.names.saves()))
      .child(over(ctx, Shade::Panel, row))
      .with_children(why)
  }
}

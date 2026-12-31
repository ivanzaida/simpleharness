use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::app::theme::ShadowStyle;
use lurq::components::{Button, Column, ReturnKey, Row, Stack, TextInputController};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use super::chat::{Opened, Shown};
use crate::look::{BAR, BUBBLE, MARGIN, Size, TOUCH, wrapped};
use crate::parts::bar::{over, with_title};
use crate::parts::buttons::{round_glass, round_strong};
use crate::parts::menu::{Does, WIDTH, line_between, panel};
use crate::parts::{ALL, field};
use crate::phone::Now;
use crate::stubs::Stub;

const UNDER_THE_BUTTON: f32 = 3.0;
const BESIDE: f32 = 12.0;

pub struct Bar;

impl Component for Bar {
  type Props = Opened;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opened {
      shown, menu, renames, ..
    } = ctx.props::<Opened>().clone();
    if renames.get() {
      return Element::new();
    }
    let more = Words::of(ctx).t("talk.more");
    let more = round_glass(ctx, "more", more, "ellipsis", move || menu.set(true));
    let title = shown.phone.live(&shown.id).title.get();
    let (project, chat) = shown.chat();
    let below = match shown.phone.world.computers.len() {
      1 => project.name.clone(),
      _ => format!("{} · {}", project.name, chat.computer),
    };
    with_title(ctx, Shade::Panel, &title, Some(&below), Some(more))
  }
}

pub struct OverTheChat;

impl Component for OverTheChat {
  type Props = Opened;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<Opened>().clone();
    if of.renames.get() {
      return ctx.mount_keyed::<Rename>("rename", of);
    }
    match of.menu.get() {
      true => opened(ctx, &of),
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

fn row<'a>(id: &'a str, symbol: &'static str, says: &'a str, note: Option<&'a str>, shade: Shade) -> Does<'a> {
  Does {
    id,
    symbol,
    says,
    note,
    shade,
  }
}

fn opened(ctx: &mut Ctx, of: &Opened) -> Element {
  let words = Words::of(ctx);
  let live = of.shown.phone.live(&of.shown.id);
  let is_archived = live.is_archived.get();
  let keeps = match of.shown.phone.now(of.shown.chat().1) {
    Now::AtWork => Some(words.t("talk.menu.still_working")),
    now if now.needs_the_person() => Some(words.t("talk.menu.waits_for_you")),
    _ => None,
  };
  let does = |stub: Stub, then: &Signal<bool>| {
    let (menu, then) = (of.menu.clone(), then.clone());
    move || {
      stub.stands_in();
      menu.set(false);
      then.set(true);
    }
  };
  let says = words.t("talk.menu.rename");
  let rename = row("menu-rename", "pencil", &says, None, Shade::Text).does(does(Stub::RenameChat, &of.renames));
  let says = words.t("talk.menu.archive");
  let archive = match keeps {
    _ if is_archived => {
      let (menu, archived) = (of.menu.clone(), live.is_archived.clone());
      let says = words.t("talk.menu.bring_back");
      row("menu-bring-back", "archive-restore", &says, None, Shade::Text).does(move || {
        Stub::ArchiveChat.stands_in();
        menu.set(false);
        archived.set(false);
      })
    }
    Some(why) => row("menu-archive", "archive", &says, Some(&why), Shade::Text).cannot(),
    None => {
      let archives = does(Stub::ArchiveChat, &live.is_archived);
      let navigator = ctx.navigator();
      row("menu-archive", "archive", &says, None, Shade::Text).does(move || {
        archives();
        if let Some(navigator) = &navigator {
          navigator.back();
        }
      })
    }
  };
  let (menu, deletes) = (of.menu.clone(), of.deletes.clone());
  let says = words.t("talk.menu.delete");
  let delete = row("menu-delete", "trash-2", &says, None, Shade::Removed).does(move || {
    menu.set(false);
    deletes.set(true);
  });
  let items = panel("menu", WIDTH, [rename, archive, line_between(), delete]);
  let menu = of.menu.clone();
  Stack::new()
    .size(ALL, ALL)
    .child(beside("menu-beside", words.t("talk.menu.close"), move || {
      menu.set(false)
    }))
    .child(below_the_bar(ctx, MARGIN, items))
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
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let Opened { shown, renames, .. } = ctx.props::<Opened>().clone();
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

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::app::theme::ShadowStyle;
use lurq::components::{Button, Column, ReturnKey, Row, Stack, TextInputController};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_link::phone::Ask;
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Radius, Shade};

use super::chat::Opened;
use crate::live::{Here, needs_the_person, works};
use crate::look::{BAR, BUBBLE, MARGIN, Size, TOUCH, wrapped};
use crate::parts::bar::{over, with_title};
use crate::parts::buttons::{round_glass, round_strong};
use crate::parts::menu::{Does, WIDTH, line_between, panel};
use crate::parts::{ALL, field};
use crate::says;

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
      here, menu, renames, ..
    } = ctx.props::<Opened>().clone();
    if renames.get() {
      return Element::new();
    }
    let words = Words::of(ctx);
    let chat = here.live.chat.get();
    let more = chat
      .as_ref()
      .map(|_| round_glass(ctx, "more", words.t("talk.more"), "ellipsis", move || menu.set(true)));
    let title = chat.as_ref().map(|chat| says::title(&words, chat)).unwrap_or_default();
    let project = chat.and_then(|chat| here.computer.project(&chat.project));
    let project = project.map(|project| project.name).unwrap_or_default();
    let below = match here.phone.computers.with(|all| all.len()) {
      1 => project,
      _ => format!("{project} · {}", here.computer.name.get()),
    };
    with_title(ctx, Shade::Panel, &title, Some(&below), more)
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
  let here = &of.here;
  let chat = here.live.chat.get();
  let (is_put_away, commands) = chat.map_or((false, 0), |chat| (chat.put_away, chat.commands));
  let now = here.live.now();
  let keeps = if needs_the_person(now) {
    Some(words.t("talk.menu.waits_for_you"))
  } else if works(now) || commands > 0 {
    Some(words.t("talk.menu.still_working"))
  } else {
    None
  };
  let (menu, renames) = (of.menu.clone(), of.renames.clone());
  let says = words.t("talk.menu.rename");
  let rename = row("menu-rename", "pencil", &says, None, Shade::Text).does(move || {
    menu.set(false);
    renames.set(true);
  });
  let navigator = ctx.navigator();
  let puts = |away: bool| {
    let (menu, here, navigator) = (of.menu.clone(), here.clone(), navigator.clone());
    move || {
      menu.set(false);
      let ask = Ask::PutAway {
        chat: here.live.id,
        away,
      };
      let (own, navigator) = (here.clone(), navigator.clone());
      here.does_then(ask, move |is_done| {
        if let Some(navigator) = navigator.filter(|_| away && is_done && own.is_open()) {
          navigator.back();
        }
      });
    }
  };
  let says = words.t("talk.menu.archive");
  let archive = match keeps {
    _ if is_put_away => {
      let says = words.t("talk.menu.bring_back");
      row("menu-bring-back", "archive-restore", &says, None, Shade::Text).does(puts(false))
    }
    Some(why) => row("menu-archive", "archive", &says, Some(&why), Shade::Text).cannot(),
    None => row("menu-archive", "archive", &says, None, Shade::Text).does(puts(true)),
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
  here: Here,
  before: Arc<str>,
  text: Signal<String>,
  refused: Signal<Option<Told>>,
  renames: Signal<bool>,
}

impl Names {
  fn save(&self) {
    let title = self.text.with_untracked(|text| text.trim().to_owned());
    if title.is_empty() || title == *self.before {
      self.renames.set(false);
      return;
    }
    set(&self.refused, None);
    let (renames, refused) = (self.renames.clone(), self.refused.clone());
    let ask = Ask::Rename {
      chat: self.here.live.id,
      title,
    };
    self.here.asks_then(ask, move |asked| match asked {
      Ok(_) => renames.set(false),
      Err(why) => refused.set(Some(why)),
    });
  }

  fn saves(&self) -> impl Fn() + Send + Sync + 'static {
    let own = self.clone();
    move || own.save()
  }
}

impl Component for Rename {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let Opened { here, renames, .. } = ctx.props::<Opened>().clone();
    let chat = here.live.chat.get_untracked();
    let title = chat.map(|chat| chat.title.clone()).unwrap_or_default();
    let field = TextInputController::new();
    field.focus(ctx);
    Self {
      field,
      names: Names {
        here,
        before: title.as_str().into(),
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
        .child(wrapped(&words.told(&why), Size::Subhead, Shade::Attention).width(ALL));
      below_the_bar(ctx, MARGIN + TOUCH + BESIDE, why)
    });
    Stack::new()
      .size(ALL, ALL)
      .child(beside("rename-beside", save, self.names.saves()))
      .child(over(ctx, Shade::Panel, row))
      .with_children(why)
  }
}

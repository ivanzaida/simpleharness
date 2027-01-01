use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, Stack};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Radius, Shade};

use super::buttons::{round_plain, round_strong, stop};
use super::{ALL, agent_mark, field, made_up_picture, on_glass};
use crate::look::{GROUP, MARGIN, PRESSED, Size, TOUCH, line, symbol};
use crate::phone::Sent;
use crate::screens::chat::Shown;
use crate::screens::chat_menu::Menu;
use crate::stubs::Stub;

pub const AT_REST: f32 = 52.0;
pub const UNDER: f32 = 6.0;
const OVER_THE_KEYBOARD: f32 = 10.0;
const ROWS: usize = 6;
const SMALL: f32 = 64.0;

pub struct MessageBox {
  text: Signal<String>,
  has_picture: Signal<bool>,
  is_focused: Signal<bool>,
}

impl Component for MessageBox {
  type Props = Menu;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      text: ctx.signal(String::new()),
      has_picture: ctx.signal(false),
      is_focused: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Menu { shown, renames, .. } = ctx.props::<Menu>().clone();
    let safe = ctx.safe_area();
    if renames.get() {
      return Column::new().width(ALL).height(safe.bottom);
    }
    let words = Words::of(ctx);
    let works = shown.phone.live(&shown.id).works.get();
    let has_picture = self.has_picture.get();
    let has_text = self.text.with(|text| !text.trim().is_empty());
    let is_writing = self.is_focused.get() || has_text || has_picture;

    let plus = || {
      let has_picture = self.has_picture.clone();
      round_plain("attach", words.t("talk.attach"), "plus", 22.0, move || {
        Stub::Attach.stands_in();
        has_picture.set(true);
      })
    };
    let ends = || {
      let dictate = round_plain("dictate", words.t("talk.dictate"), "mic", 20.0, || {
        Stub::Dictate.stands_in();
      });
      [dictate, self.send(&shown, &words, works && !has_text && !has_picture)]
    };
    let hint = words.t(if is_writing { "talk.message" } else { "talk.hint" });
    let (over, beside) = if is_writing { (10.0, 12.0) } else { (0.0, 0.0) };
    let (focused, left) = (self.is_focused.clone(), self.is_focused.clone());
    let field = field(ctx, "message", self.text.clone(), &hint, Size::Body.wrapped())
      .multiline()
      .rows(1, ROWS)
      .width(ALL)
      .on_focus(move || focused.set(true))
      .on_blur(move || left.set(false));
    let field = Column::new()
      .key("field")
      .flex(1.0)
      .min_width(0.0)
      .padding_vertical(over)
      .padding_horizontal(beside)
      .child(field);
    let first = Row::new()
      .key("first")
      .width(ALL)
      .align_items(Alignment::Center)
      .with_children((!is_writing).then(plus))
      .child(field)
      .with_children((!is_writing).then(ends).into_iter().flatten());
    let tools = is_writing.then(|| {
      Row::new()
        .key("tools")
        .width(ALL)
        .align_items(Alignment::Center)
        .child(plus())
        .child(agent_choice(ctx, &shown, &words))
        .child(Row::new().flex(1.0))
        .with_children(ends())
    });
    let whole = Column::new()
      .width(ALL)
      .min_height(AT_REST)
      .padding(4.0)
      .rounded(GROUP)
      .with_children(has_picture.then(|| self.picture(&words)))
      .child(first)
      .with_children(tools);
    let whole = on_glass(ctx, whole);
    let under = if safe.keyboard > 0.0 { OVER_THE_KEYBOARD } else { UNDER };
    Column::new()
      .width(ALL)
      .padding_horizontal(MARGIN)
      .padding_bottom(safe.bottom + under)
      .overflow_visible()
      .child(whole)
  }
}

impl MessageBox {
  fn send(&self, shown: &Shown, words: &Words, only_stops: bool) -> Element {
    let shown = shown.clone();
    if only_stops {
      return stop("stop", words.t("talk.stop"), move || {
        Stub::Stop.stands_in();
        shown.phone.live(&shown.id).works.set(false);
      });
    }
    let (text, has_picture) = (self.text.clone(), self.has_picture.clone());
    round_strong("send", words.t("talk.send"), "arrow-up", TOUCH, move || {
      let sent = Sent {
        text: text.get_untracked().trim().to_owned(),
        has_picture: has_picture.get_untracked(),
      };
      if sent == Sent::default() {
        return;
      }
      Stub::Send.stands_in();
      let live = shown.phone.live(&shown.id);
      live.sent.update(|all| all.push(sent));
      live.works.set(true);
      live.is_archived.set(false);
      text.set(String::new());
      has_picture.set(false);
    })
  }

  fn picture(&self, words: &Words) -> Element {
    let has_picture = self.has_picture.clone();
    let away = Button::empty()
      .id("picture-away")
      .name(words.t("talk.picture"))
      .absolute_position(SMALL - 22.0, 4.0)
      .size(18.0, 18.0)
      .rounded(Radius::Full)
      .background(Shade::Panel)
      .align_items(Alignment::Center)
      .justify(lurq::layout::layout_kind::Justify::Center)
      .child(symbol("x").size(12.0).color(Shade::Text))
      .on_click(move |_| has_picture.set(false));
    let picture = made_up_picture(SMALL);
    let both = Stack::new().size(SMALL, SMALL).child(picture).child(away);
    Row::new()
      .key("pictures")
      .padding_top(8.0)
      .padding_horizontal(8.0)
      .child(both)
      .into()
  }
}

fn agent_choice(ctx: &Ctx, shown: &Shown, words: &Words) -> Element {
  let (_, chat) = shown.chat();
  Button::empty()
    .id("agent-choice")
    .name(words.t("talk.agent"))
    .height(TOUCH)
    .padding_horizontal(8.0)
    .spacing(6.0)
    .align_items(Alignment::Center)
    .active(|style| style.opacity(PRESSED))
    .child(agent_mark(ctx, &chat.agent.id, 18.0))
    .child(line(&chat.agent.model, Size::Subhead, Shade::Text))
    .child(symbol("chevron-down").size(14.0).color(Shade::Soft))
    .on_click(|_| Stub::AgentChoice.stands_in())
    .into()
}

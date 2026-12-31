use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::attach::{Attach, To, attached};
use super::buttons::{round_plain, round_strong, stop};
use super::dictate::{Dictate, Heard};
use super::{ALL, agent_mark, field, on_glass};
use crate::look::{GROUP, NOT_NOW, PRESSED, Size, TOUCH, line, symbol, wrapped};
use crate::phone::Changes;
use crate::screens::chat::{Opened, Shown};

pub const AT_REST: f32 = 52.0;
const ROWS: usize = 6;

pub struct MessageBox {
  is_focused: Signal<bool>,
  listens: Signal<bool>,
}

impl Component for MessageBox {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_focused: ctx.signal(false),
      listens: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opened { shown, agents, .. } = ctx.props::<Opened>().clone();
    let words = Words::of(ctx);
    let (_, chat) = shown.chat();
    let live = shown.phone.live(&shown.id);
    let draft = live.draft.clone();
    let is_offline = shown.phone.offline_since(&chat.computer).is_some();
    let works = live.works.get();
    let has_text = draft.text.with(|text| !text.trim().is_empty());
    let has_pictures = draft.pictures.with(|pictures| !pictures.is_empty());
    let changes = draft.changes.get();
    let (is_focused, listens) = (self.is_focused.get(), self.listens.get());
    let has_more = has_pictures || listens || changes.is_some();
    let is_writing = is_focused || has_more || (has_text && !is_offline);

    let attach = ctx.mount_keyed::<Attach>(
      "attach",
      To {
        pictures: draft.pictures.clone(),
        can_be_sent: !is_offline,
      },
    );
    let dictate = ctx.mount_keyed::<Dictate>(
      "dictate",
      Heard {
        text: draft.text.clone(),
        listens: self.listens.clone(),
        hears: shown.phone.world.dictated.clone(),
      },
    );
    let nothing_to_send = !has_text && !has_pictures;
    let stops = |is_strong| {
      let shown = shown.clone();
      stop(words.t("talk.stop"), is_strong, move || {
        shown.phone.stops(shown.chat().1);
      })
    };
    let mut ends = vec![dictate];
    if works && !is_offline {
      ends.push(stops(nothing_to_send));
    }
    if !works || is_offline || !nothing_to_send {
      ends.push(self.send(&shown, &words, is_offline));
    }

    let needs_you = shown.phone.now(chat).needs_the_person();
    let agent = &*shown.phone.world.agent(&chat.agent).name;
    let hint = match (is_writing, needs_you) {
      (true, _) => words.t("talk.message"),
      (false, true) => words.t_args("talk.waits_for_your_answer", [("agent", agent)]),
      (false, false) => words.t("talk.hint"),
    };
    let (over, beside) = if is_writing { (10.0, 12.0) } else { (0.0, 0.0) };
    let (focused, left) = (self.is_focused.clone(), self.is_focused.clone());
    let field = field(ctx, "message", draft.text.clone(), &hint, Size::Body.wrapped())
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
    let (first, tools) = if is_writing {
      let middle = match listens {
        true => listening(&words),
        false => agent_choice(ctx, &shown, &words, &agents),
      };
      let tools = Row::new()
        .key("tools")
        .width(ALL)
        .align_items(Alignment::Center)
        .child(attach)
        .child(middle)
        .child(Row::new().flex(1.0))
        .child(Row::new().spacing(2.0).with_children(ends));
      (Row::new().child(field), Some(tools))
    } else {
      (Row::new().child(attach).child(field).with_children(ends), None)
    };
    let first = first.key("first").width(ALL).align_items(Alignment::Center);
    let whole = Column::new()
      .width(ALL)
      .min_height(AT_REST)
      .padding(4.0)
      .rounded(GROUP)
      .with_children(changes.map(|changes| note(&shown, &words, changes)))
      .with_children(attached(&words, &draft.pictures))
      .child(first)
      .with_children(tools);
    on_glass(ctx, whole)
  }
}

impl MessageBox {
  fn send(&self, shown: &Shown, words: &Words, is_offline: bool) -> Element {
    let (shown, listens) = (shown.clone(), self.listens.clone());
    let send = round_strong("send", words.t("talk.send"), "arrow-up", TOUCH, move || {
      if !is_offline {
        listens.set(false);
        shown.phone.live(&shown.id).sends();
      }
    });
    Row::new()
      .key("send")
      .opacity(if is_offline { NOT_NOW } else { 1.0 })
      .child(send)
      .into()
  }
}

fn note(shown: &Shown, words: &Words, changes: Changes) -> Element {
  let says = match changes {
    Changes::Read(_) => words.t("talk.all_after_goes"),
    Changes::Waiting(_) | Changes::Unread(_) => words.t("talk.takes_its_place"),
  };
  let shown = shown.clone();
  let away = round_plain(
    "change-away",
    words.t("talk.keep_it"),
    "x",
    18.0,
    Shade::Soft,
    move || shown.phone.live(&shown.id).stops_changing(),
  );
  Row::new()
    .key("note")
    .width(ALL)
    .padding_left(12.0)
    .spacing(8.0)
    .align_items(Alignment::Center)
    .child(symbol("pencil").size(16.0).color(Shade::Soft))
    .child(wrapped(&says, Size::Footnote, Shade::Soft).flex(1.0).min_width(0.0))
    .child(away)
    .into()
}

fn listening(words: &Words) -> Element {
  Row::new()
    .id("listening")
    .height(TOUCH)
    .padding_horizontal(8.0)
    .spacing(6.0)
    .align_items(Alignment::Center)
    .child(symbol("audio-lines").size(18.0).color(Shade::Link))
    .child(line(&words.t("talk.listening"), Size::Subhead, Shade::Link))
    .into()
}

fn agent_choice(ctx: &Ctx, shown: &Shown, words: &Words, agents: &Signal<bool>) -> Element {
  let choice = shown.phone.live(&shown.id).choice.get();
  let opens = agents.clone();
  Button::empty()
    .id("agent-choice")
    .name(words.t("talk.agent"))
    .height(TOUCH)
    .min_width(0.0)
    .padding_horizontal(8.0)
    .spacing(6.0)
    .align_items(Alignment::Center)
    .active(|style| style.opacity(PRESSED))
    .child(agent_mark(ctx, &choice.agent, 18.0))
    .child(line(&choice.model, Size::Subhead, Shade::Text).max_lines(1))
    .child(symbol("chevron-down").size(14.0).color(Shade::Soft))
    .on_click(move |_| opens.set(true))
    .into()
}

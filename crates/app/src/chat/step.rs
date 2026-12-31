mod groups;
mod helper;
pub mod in_page;
pub mod output;
pub mod thought;

use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::code::{File, Stands};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::mail;
use simpleharness_ui::motion::unfolds;
use simpleharness_ui::output::in_place_of_output;
use simpleharness_ui::picture::Whose;
use simpleharness_ui::sent::{came_back, command, script, sent};
use simpleharness_ui::step::{self as drawn, State, Word, step};
use simpleharness_ui::theme::Space;

pub(crate) use self::groups::{has_any, keep_open};
use self::helper::{HelperIsAt, HelperIsAtProps};
use self::in_page::{InPage, is_beside};
use self::output::{AnsweredProps, Printing, PrintingProps, forget};
use crate::chat::picture::{AtEnd, AtEndProps, small};
use crate::chat::title::TitleNow;
use crate::chat::transcript::reading::Reading;
use crate::desk::Desk;
use crate::known::{Fold, OpenChat};
use crate::place::{Pane, Place, Side};
use crate::story::{Line, Message, Opens, Says, Step, Unread};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
pub struct StepLineProps {
  pub chat: OpenChat,
  pub helper: Option<u32>,
  pub line: Arc<Line>,
  pub nested: bool,
  /// The line at work says of its only step what its own row would.
  pub is_said_above: bool,
}

impl StepLineProps {
  fn is_open(&self) -> bool {
    self.chat.fold(self.line.key).get() == Fold::Open
  }
}

pub fn follows_link(desk: &Desk, chat: &OpenChat, helper: Option<u32>, step: &Step) {
  if let Some(opens) = step.did.link() {
    desk.side.open(chat.pane_of(&desk.known, helper, opens));
  } else if let Some(chat) = step.did.chat() {
    desk.places.go(Place::Chat(chat));
  }
}

/// A memo sees no props, so for another pane it is another one.
#[derive(Default)]
struct Shown(Mutex<Option<(Pane, Memo<bool>)>>);

impl Shown {
  fn get(&self, side: &Side, pane: &Pane) -> bool {
    let mut own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    if own.as_ref().is_none_or(|(of, _)| of != pane) {
      let (side, of) = (side.clone(), pane.clone());
      *own = Some((pane.clone(), Memo::new(move || side.shows(&of))));
    }
    own.as_ref().is_some_and(|(_, is_shown)| is_shown.get())
  }
}

pub struct StepLine {
  desk: Desk,
  line: Arc<Mutex<Arc<Line>>>,
  pane: Shown,
  link: Shown,
  title: TitleNow,
  element: ElementRef,
  on_press: Arc<dyn Fn() + Send + Sync>,
  on_link: Arc<dyn Fn(usize) + Send + Sync>,
}

impl Component for StepLine {
  type Props = StepLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let StepLineProps {
      chat,
      helper,
      line,
      nested,
      ..
    } = ctx.props::<StepLineProps>().clone();
    let line = Arc::new(Mutex::new(line));
    let (element, of_link) = (ElementRef::new(), chat.clone());
    let (reading, look) = (ctx.use_context::<Reading>(), ctx.app_ref().theme().clone());
    let on_press = {
      let (desk, line, element) = (desk.clone(), line.clone(), element.clone());
      Arc::new(move || {
        let line = now(&line);
        if let Says::Thought(thought) = &line.says {
          let how = (nested, !look.reduced_motion());
          thought::toggle(&chat, thought, reading.as_ref(), &element, how);
          if nested {
            thought::goes_inside(&chat, &[line]);
          }
          return;
        }
        let Says::Step(step) = &line.says else { return };
        if let Opens::Pane(pane) = &step.opens {
          desk.side.open(chat.pane_of(&desk.known, helper, pane));
          return;
        }
        if let Some(used) = is_beside(&desk, &chat, helper, step) {
          desk.pages.bring_to_front(&chat, used.tab);
          desk.side.open(Pane::Browser);
          return;
        }
        let fold = chat.fold(line.key);
        let was_open = fold.get_untracked() == Fold::Open;
        if was_open {
          forget(&chat, line.key);
        } else if let Some(reading) = &reading {
          reading.opens(&element);
        }
        fold.set(if was_open { Fold::Folded } else { Fold::Open });
        thought::goes_inside(&chat, &[line]);
      })
    };
    let on_link = {
      let (desk, line, chat) = (desk.clone(), line.clone(), of_link);
      Arc::new(move |_| {
        let line = now(&line);
        let Says::Step(step) = &line.says else { return };
        follows_link(&desk, &chat, helper, step);
      })
    };
    Self {
      desk,
      line,
      pane: Shown::default(),
      link: Shown::default(),
      title: TitleNow::default(),
      element,
      on_press,
      on_link,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let StepLineProps {
      chat,
      helper,
      line,
      nested,
      is_said_above,
    } = ctx.props::<StepLineProps>().clone();
    let before = {
      let mut own = self.line.lock().unwrap_or_else(PoisonError::into_inner);
      std::mem::replace(&mut *own, line.clone())
    };
    // The line has another id once a second step stands in it, and the focus goes with the old one.
    if before.key != line.key && self.element.focus_visible_within_signal().get_untracked() {
      ctx.focus_visible(&self.element);
    }
    if let Says::Thought(thought) = &line.says {
      let (line, folding) = thought::draw(ctx, &chat, thought, nested, self.on_press.clone());
      return Column::new()
        .width(ALL)
        .overflow_visible()
        .ref_element(self.element.clone())
        .child(line)
        .with_children(folding);
    }
    let Says::Step(said) = &line.says else {
      return Column::new();
    };
    let id = format!("step-{}", line.key);
    let is_open = ctx.props::<StepLineProps>().is_open() || is_said_above;
    let shown_as = |pane: &Pane| chat.pane_of(&self.desk.known, helper, pane);
    let opens = match &said.opens {
      Opens::Nothing => drawn::Opens::Nothing,
      Opens::Pane(pane) => match (pane, self.pane.get(&self.desk.side, &shown_as(pane))) {
        // The name of the file leads there.
        (Pane::File { .. }, false) => drawn::Opens::Nothing,
        (_, is_open) => drawn::Opens::Pane { is_open },
      },
      _ => drawn::Opens::Below { is_open },
    };
    let link_in_pane = said
      .did
      .link()
      .is_some_and(|pane| self.link.get(&self.desk.side, &shown_as(pane)));
    let words = Words::of(ctx);
    let in_page = InPage::of(&self.desk, &chat, helper, said);
    if let Some(in_page) = in_page {
      return Column::new()
        .width(ALL)
        .overflow_visible()
        .ref_element(self.element.clone())
        .child(in_page.step(&id, said, &words, &self.desk.clock, self.on_press.clone()));
    }
    let did = match said.did.chat() {
      Some(chat) => &said.did.with_chat(self.title.get(&self.desk.known, chat)),
      None => &said.did,
    };
    let (did, about) = did.says(&words, &self.desk.clock);
    let named = name(&about);
    let mut shown = step(&*id, said.state, &did)
      .about(about)
      .lines(said.lines)
      .result(said.result(&words))
      .opens(opens, self.on_press.clone())
      .link_in_pane(link_in_pane)
      .on_link(self.on_link.clone());
    let below = match &said.opens {
      Opens::Message(message) => self.message(ctx, message, (&id, &named), is_open, shown_as),
      _ if is_open => below(ctx, (&chat, helper), &line, said, (&id, &named)),
      _ => None,
    };
    if is_said_above {
      return Column::new()
        .width(ALL)
        .overflow_visible()
        .ref_element(self.element.clone())
        .with_children(below);
    }
    if let Some(below) = below {
      shown = shown.below(below);
    }
    if !said.pictures.is_empty() && opens != (drawn::Opens::Below { is_open: true }) {
      let props = AtEndProps {
        chat: chat.clone(),
        id: id.as_str().into(),
        pictures: said.pictures.clone(),
      };
      let at_end = ctx.mount_keyed::<AtEnd>("at-end", props);
      shown = shown.at_end(ctx, at_end);
      // Only what others join has to stay as high as it was. Two others can stand right below each other.
      if said.is_joined && !nested {
        shown = shown.keeps_its_height();
      }
    }
    let helped = match (&said.opens, said.state) {
      (Opens::Pane(Pane::Helpers { helper: Some(helper) }), State::Running { .. }) => {
        let props = HelperIsAtProps {
          chat,
          helper: *helper,
          id: format!("{id}-helper").into(),
        };
        Some(ctx.mount_keyed::<HelperIsAt>(&helper.to_string(), props))
      }
      _ => None,
    };
    Column::new()
      .width(ALL)
      .overflow_visible()
      .ref_element(self.element.clone())
      .child(shown)
      .with_children(helped)
  }
}

impl StepLine {
  fn message(
    &self,
    ctx: &mut Ctx,
    message: &Message,
    (id, name): (&str, &str),
    is_open: bool,
    shown_as: impl Fn(&Pane) -> Pane,
  ) -> Option<Element> {
    let words = Words::of(ctx);
    let text = is_open.then(|| mail::message(&format!("{id}-message"), name, &message.text));
    let why = message.unread.as_ref().filter(|_| is_open).map(|why| {
      let why = match why {
        Unread::Said(why) => why.clone(),
        Unread::Told(why) => words.told(why),
      };
      in_place_of_output(&format!("{id}-why"), &why)
    });
    let waits: Option<Element> = message.waits.as_ref().map(|waits| {
      let is_open = waits
        .opens
        .as_ref()
        .is_some_and(|pane| self.pane.get(&self.desk.side, &shown_as(pane)));
      let (did, about) = waits.did.says(&words, &self.desk.clock);
      let line = step(format!("{id}-waits"), State::Running { since: waits.since }, &did);
      line
        .about(about)
        .link_in_pane(is_open)
        .on_link(self.on_link.clone())
        .into()
    });
    let read = [text, why].into_iter().flatten().collect::<Vec<Element>>();
    let read = (!read.is_empty()).then(|| {
      let read = Column::new()
        .width(ALL)
        .overflow_visible()
        .spacing(Space::Sm)
        .with_children(read);
      Element::from(read)
    });
    let Some(waits) = waits else { return read };
    // It is there also while the message is folded, and moves with it.
    let read = read.map(|read| {
      Column::new()
        .width(ALL)
        .overflow_visible()
        .padding_bottom(Space::Sm)
        .child(read)
        .into()
    });
    let all = Column::new().width(ALL).overflow_visible();
    Some(all.child(unfolds("read", read)).child(waits).into())
  }
}

fn now(line: &Mutex<Arc<Line>>) -> Arc<Line> {
  line.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn name(about: &[Word]) -> String {
  let words = about.iter().map(|word| match word {
    Word::Said(explained) => Word::Command(explained.clone()).in_one_line(),
    word => word.in_one_line(),
  });
  words.collect::<Vec<_>>().join(" ")
}

fn with_command(id: &str, ran: Option<&str>, printed: Element) -> Element {
  let Some(ran) = ran else { return printed };
  let both = Column::new()
    .width(ALL)
    .overflow_visible()
    .spacing(Space::Sm)
    .child(command(&format!("{id}-command"), ran))
    .child(printed);
  both.into()
}

pub fn below(
  ctx: &mut Ctx,
  (chat, helper): (&OpenChat, Option<u32>),
  line: &Line,
  step: &Step,
  (id, name): (&str, &str),
) -> Option<Element> {
  match &step.opens {
    Opens::Nothing | Opens::Pane(_) | Opens::Message(_) => None,
    Opens::Output {
      task,
      answer,
      command: ran,
    } => {
      let answered = AnsweredProps {
        id: format!("{id}-output").into(),
        label: Words::of(ctx).t_args("transcript.printed", [("command", name)]),
        answer: answer.clone(),
      };
      let printed = match task {
        0 => answered.mount(ctx),
        task => {
          let props = PrintingProps {
            chat: chat.clone(),
            key: line.key,
            task: *task,
            answered,
          };
          ctx.mount_keyed::<Printing>(&task.to_string(), props)
        }
      };
      Some(with_command(id, ran.as_deref(), printed))
    }
    Opens::NotKept { command: ran } => {
      let says = Words::of(ctx).t("transcript.no_longer_runs");
      let says = in_place_of_output(&format!("{id}-output"), &says);
      Some(with_command(id, ran.as_deref(), says))
    }
    Opens::NotRun { command: wanted } => Some(command(&format!("{id}-command"), wanted)),
    Opens::Pictures(pictures) => Some(small(chat, id, pictures, Whose::Tool)),
    Opens::Used {
      script: code,
      back,
      pictures,
      ..
    } => {
      let pictures = (!pictures.is_empty()).then(|| small(chat, id, pictures, Whose::Tool));
      let back = back.as_ref().map(|back| came_back(&format!("{id}-back"), back));
      let used = Column::new()
        .width(ALL)
        .overflow_visible()
        .spacing(Space::Sm)
        .child(script(&format!("{id}-script"), code))
        .with_children(pictures)
        .with_children(back);
      Some(used.into())
    }
    Opens::Sent(of) => {
      let sent = sent(&format!("{id}-sent"), of.clone());
      if step.pictures.is_empty() {
        return Some(sent);
      }
      let pictures = step.pictures.iter().map(|brought| brought.picture.clone()).collect();
      let sent = Column::new()
        .width(ALL)
        .overflow_visible()
        .spacing(Space::Sm)
        .child(sent)
        .child(small(chat, id, &pictures, Whose::Tool));
      Some(sent.into())
    }
    Opens::Steps(lines) | Opens::Command { steps: lines, .. } => {
      let lines = lines.iter().map(|line| {
        let props = StepLineProps {
          chat: chat.clone(),
          helper,
          line: line.clone(),
          nested: true,
          is_said_above: false,
        };
        ctx.mount_keyed::<StepLine>(&line.key.to_string(), props)
      });
      let lines = lines.collect::<Vec<_>>();
      let lines = Column::new()
        .width(ALL)
        .padding_left(Space::Lg)
        .overflow_visible()
        .spacing(Space::Sm)
        .with_children(lines);
      let lines = match &step.opens {
        Opens::Command { sent: of, pictures, .. } => {
          let images = (!pictures.is_empty()).then(|| small(chat, id, pictures, Whose::Tool));
          lines
            .child(sent(&format!("{id}-sent"), of.clone()))
            .with_children(images)
        }
        _ => lines,
      };
      Some(lines.into())
    }
    Opens::Reason(says) => Some(in_place_of_output(&format!("{id}-reason"), says)),
    Opens::Written(text) => {
      let file = File {
        id: format!("{id}-file").into(),
        label: name.into(),
        text: text.clone(),
        missing: 0,
        stands: Stands::InChat,
      };
      Some(file.into())
    }
  }
}

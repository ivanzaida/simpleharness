mod groups;
mod helper;
mod in_page;
pub mod output;
pub mod thought;

use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::code::{File, Stands};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::mail;
use simpleharness_ui::output::in_place_of_output;
use simpleharness_ui::picture::Whose;
use simpleharness_ui::sent::{came_back, script, sent};
use simpleharness_ui::step::{self as drawn, State, Word, step};
use simpleharness_ui::theme::Space;

pub(crate) use self::groups::keep_open;
use self::helper::{HelperIsAt, HelperIsAtProps};
use self::in_page::{InPage, is_beside};
use self::output::{AnsweredProps, Printing, PrintingProps, forget};
use crate::chat::picture::small;
use crate::chat::title::TitleNow;
use crate::chat::transcript::reading::Reading;
use crate::desk::Desk;
use crate::known::{Fold, OpenChat};
use crate::place::{Pane, Place, Side};
use crate::story::{Key, Line, Message, Opens, Says, Step, Unread};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
pub struct StepLineProps {
  pub chat: OpenChat,
  pub helper: Option<u32>,
  pub line: Arc<Line>,
  pub nested: bool,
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
  fold: Signal<Fold>,
  pane: Shown,
  link: Shown,
  title: TitleNow,
  element: ElementRef,
  placed: Option<(Reading, Key, u64)>,
  on_press: Arc<dyn Fn() + Send + Sync>,
  on_link: Arc<dyn Fn(usize) + Send + Sync>,
}

fn is_open(fold: Fold, step: &Step, nested: bool) -> bool {
  match fold {
    Fold::Open => true,
    Fold::Folded => false,
    Fold::AsItBegins if matches!(&step.opens, Opens::Command { pictures, .. } if !pictures.is_empty()) => true,
    Fold::AsItBegins if nested || step.is_check() || matches!(step.opens, Opens::Steps(_)) => false,
    Fold::AsItBegins if let Opens::Message(message) = &step.opens => {
      matches!(step.state, State::Failed { .. }) || (message.is_question && message.waits.is_some())
    }
    Fold::AsItBegins => match (step.state, &step.opens) {
      (State::Failed { .. }, _) | (_, Opens::Pictures(_)) | (State::Running { .. }, Opens::Written(_)) => true,
      (
        _,
        Opens::Used {
          pictures,
          is_computer: true,
          ..
        },
      ) => !pictures.is_empty(),
      _ => false,
    },
  }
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
    } = ctx.props::<StepLineProps>().clone();
    let (key, fold) = (line.key, chat.fold(line.key));
    let line = Arc::new(Mutex::new(line));
    let (element, of_link) = (ElementRef::new(), chat.clone());
    let reading = ctx.use_context::<Reading>();
    let placed = reading.clone().map(|reading| {
      let number = reading.step(key, &element, nested, fold.get_untracked() == Fold::Open);
      (reading, key, number)
    });
    let on_press = {
      let (desk, line, fold, element) = (desk.clone(), line.clone(), fold.clone(), element.clone());
      Arc::new(move || {
        let line = now(&line);
        if let Says::Thought(thought) = &line.says {
          thought::toggle(&chat, thought, reading.as_ref(), &element, nested);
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
        let was_open = is_open(fold.get_untracked(), step, nested);
        if was_open {
          forget(&chat, key);
        } else if let Some(reading) = &reading {
          reading.opens(&element);
        }
        fold.set(if was_open { Fold::Folded } else { Fold::Open });
      })
    };
    let on_link = {
      let (desk, line, chat) = (desk.clone(), line.clone(), of_link);
      Arc::new(move |_| {
        let line = now(&line);
        let Says::Step(step) = &line.says else { return };
        if let Some(opens) = step.did.link() {
          desk.side.open(chat.pane_of(&desk.known, helper, opens));
        } else if let Some(chat) = step.did.chat() {
          desk.places.go(Place::Chat(chat));
        }
      })
    };
    Self {
      desk,
      line,
      fold,
      pane: Shown::default(),
      link: Shown::default(),
      title: TitleNow::default(),
      element,
      placed,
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
    } = ctx.props::<StepLineProps>().clone();
    *self.line.lock().unwrap_or_else(PoisonError::into_inner) = line.clone();
    if let Says::Thought(thought) = &line.says {
      return Column::new()
        .width(ALL)
        .overflow_visible()
        .ref_element(self.element.clone())
        .child(thought::draw(ctx, &chat, thought, true, nested, self.on_press.clone()));
    }
    let Says::Step(said) = &line.says else {
      return Column::new();
    };
    let id = format!("step-{}", line.key);
    let is_open = is_open(self.fold.get(), said, nested);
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
      Opens::Used { .. } => used(&chat, said, &id, is_open),
      Opens::Message(message) => self.message(ctx, message, (&id, &named), is_open, shown_as),
      _ if is_open => below(ctx, (&chat, helper), &line, said, (&id, &named)),
      _ => None,
    };
    if let Some(below) = below {
      shown = shown.below(below);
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

  fn on_unmounted(&self) {
    if let Some((reading, key, number)) = &self.placed {
      reading.leaves(*key, *number);
    }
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
    let waits = message.waits.as_ref().map(|waits| {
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
    let all = [text, why, waits].into_iter().flatten().collect::<Vec<Element>>();
    (!all.is_empty()).then(|| {
      let all = Column::new()
        .width(ALL)
        .overflow_visible()
        .spacing(Space::Sm)
        .with_children(all);
      all.into()
    })
  }
}

fn now(line: &Mutex<Arc<Line>>) -> Arc<Line> {
  line.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn name(about: &[Word]) -> String {
  about.iter().map(Word::in_one_line).collect::<Vec<_>>().join(" ")
}

fn used(chat: &OpenChat, step: &Step, id: &str, is_open: bool) -> Option<Element> {
  let Opens::Used {
    script: code,
    back,
    pictures,
    ..
  } = &step.opens
  else {
    return None;
  };
  let pictures = (!pictures.is_empty()).then(|| small(chat, id, pictures, Whose::Tool));
  let back = back.as_ref().filter(|_| is_open);
  (is_open || pictures.is_some()).then(|| {
    let used = Column::new()
      .width(ALL)
      .overflow_visible()
      .spacing(Space::Sm)
      .with_children(is_open.then(|| script(&format!("{id}-script"), code)))
      .with_children(pictures)
      .with_children(back.map(|back| came_back(&format!("{id}-back"), back)));
    used.into()
  })
}

fn below(
  ctx: &mut Ctx,
  (chat, helper): (&OpenChat, Option<u32>),
  line: &Line,
  step: &Step,
  (id, name): (&str, &str),
) -> Option<Element> {
  match &step.opens {
    Opens::Nothing | Opens::Pane(_) | Opens::Used { .. } | Opens::Message(_) => None,
    Opens::Output { task, answer } => {
      let answered = AnsweredProps {
        id: format!("{id}-output").into(),
        label: Words::of(ctx).t_args("transcript.printed", [("command", name)]),
        answer: answer.clone(),
      };
      Some(match task {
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
      })
    }
    Opens::NotKept => {
      let says = Words::of(ctx).t("transcript.no_longer_runs");
      Some(in_place_of_output(&format!("{id}-output"), &says))
    }
    Opens::Pictures(pictures) => Some(small(chat, id, pictures, Whose::Tool)),
    Opens::Sent(of) => Some(sent(&format!("{id}-sent"), of.clone())),
    Opens::Steps(lines) | Opens::Command { steps: lines, .. } => {
      let lines = lines.iter().map(|line| {
        let props = StepLineProps {
          chat: chat.clone(),
          helper,
          line: line.clone(),
          nested: true,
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

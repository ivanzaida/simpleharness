mod pace;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::at_work::{self as drawn, Does};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{FOLDS, FoldingNow, FoldsWithin, OPENS};
use simpleharness_ui::signals::set;
use simpleharness_ui::step::Opens as Marks;
use simpleharness_ui::theme::Space;
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;

use self::pace::{Now, Pace, Told};
use crate::chat::step::in_page::{InPage, is_beside};
use crate::chat::step::output::forget;
use crate::chat::step::{StepLine, StepLineProps, thought};
use crate::chat::title::TitleNow;
use crate::chat::transcript::TranscriptProps;
use crate::chat::transcript::reading::{Reading, WorkShown};
use crate::desk::Desk;
use crate::known::{Fold, OpenChat, lock};
use crate::place::Pane;
use crate::story::{AtWork, Key, Line, Opens, Says, Step, Unanswered};

const ALL: Dimension = Dimension::Pct(100.0);

/// The entry behind which its steps were opened. Behind the next text they are others, and folded again.
#[derive(Clone, Copy, Default, PartialEq)]
struct Unfolded(Option<u64>);

fn unfolded(chat: &OpenChat, helper: Option<u32>) -> Signal<Unfolded> {
  chat.own(helper.map_or(Key::Entry(0), |helper| Key::Several(helper.into())))
}

pub fn is_unfolded(chat: &OpenChat, helper: Option<u32>, work: &AtWork) -> bool {
  unfolded(chat, helper).get_untracked() == Unfolded(Some(work.behind))
}

pub fn unfolds(chat: &OpenChat, helper: Option<u32>, work: &AtWork, is_open: bool) {
  set(&unfolded(chat, helper), Unfolded(is_open.then_some(work.behind)));
}

fn step_of(line: &Line) -> Option<&Step> {
  match &line.says {
    Says::Step(step) => Some(step),
    _ => None,
  }
}

#[derive(Clone, Default)]
pub struct OpenSteps {
  pub lines: Arc<[Arc<Line>]>,
  pub is_said_above: bool,
}

#[derive(Default)]
struct Shown {
  work: Option<Arc<AtWork>>,
  first: Option<Arc<Line>>,
  steps: Vec<Arc<Line>>,
  leads_to: Option<Arc<Line>>,
}

pub struct AtWorkLine {
  desk: Desk,
  work: Memo<Option<Arc<AtWork>>>,
  pace: Mutex<Pace>,
  shown: Arc<Mutex<Shown>>,
  asks_again_at: watch::Sender<Option<u64>>,
  asks_again: Signal<u64>,
  _asks: AbortOnDropHandle<()>,
  title: TitleNow,
  is_of_the_chat: bool,
  reading: Option<Reading>,
  pressed: Ref<Option<bool>>,
  opened_last: Mutex<OpenSteps>,
  folding: FoldingNow,
  element: ElementRef,
  on_press: Arc<dyn Fn() + Send + Sync>,
  on_link: Arc<dyn Fn(usize) + Send + Sync>,
}

impl Component for AtWorkLine {
  type Props = TranscriptProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, of) = (Desk::of(ctx), ctx.props::<TranscriptProps>().clone());
    let (element, reading) = (ElementRef::new(), ctx.use_context::<Reading>());
    let shown = Arc::<Mutex<Shown>>::default();
    let work = {
      let of = of.clone();
      ctx.memo(move || of.work())
    };
    let (pressed, look) = (Ref::new(None), ctx.app_ref().theme().clone());
    let on_press = {
      let (desk, of, shown, element) = (desk.clone(), of.clone(), shown.clone(), element.clone());
      let (reading, pressed) = (reading.clone(), pressed.clone());
      Arc::new(move || {
        let (work, steps, leads_to) = {
          let shown = lock(&shown);
          (shown.work.clone(), shown.steps.clone(), shown.leads_to.clone())
        };
        if let Some(step) = leads_to.as_deref().and_then(step_of) {
          if let Opens::Pane(pane) = &step.opens {
            desk.side.open(of.chat.pane_of(&desk.known, of.helper, pane));
          } else if let Some(used) = is_beside(&desk, &of.chat, of.helper, step) {
            desk.pages.bring_to_front(&of.chat, used.tab);
            desk.side.open(Pane::Browser);
          }
          return;
        }
        if steps.is_empty() {
          if let Some(thought) = of.chat.thinking.get_untracked().filter(|_| of.helper.is_none()) {
            pressed.set(Some(!thought::is_open(&of.chat, &thought)));
            thought::toggle_live(&of.chat, &thought, reading.as_ref(), &element, !look.reduced_motion());
          }
          return;
        }
        let Some(work) = work else { return };
        let was_open = is_unfolded(&of.chat, of.helper, &work);
        pressed.set(Some(!was_open));
        if let Some(reading) = reading.as_ref().filter(|_| !was_open) {
          reading.opens(&element);
        }
        if let [only] = &*steps
          && step_of(only).is_none_or(|step| step.opens.is_below())
        {
          if was_open {
            forget(&of.chat, only.key);
          }
          of.chat.fold(only.key).set(match was_open {
            true => Fold::AsItBegins,
            false => Fold::Open,
          });
        }
        unfolds(&of.chat, of.helper, &work, !was_open);
        thought::goes_inside(&of.chat, &steps);
      })
    };
    let on_link = {
      let (desk, of, shown) = (desk.clone(), of.clone(), shown.clone());
      Arc::new(move |_| {
        let first = lock(&shown).first.clone();
        if let Some(step) = first.as_deref().and_then(step_of) {
          crate::chat::step::follows_link(&desk, &of.chat, of.helper, step);
        }
      })
    };
    let (asks_again_at, next) = watch::channel(None);
    let asks_again = ctx.signal(0);
    let asks = desk
      .runtime()
      .spawn(asks_at(next, desk.clock.clone(), asks_again.clone()));
    Self {
      desk,
      work,
      pace: Mutex::default(),
      shown,
      asks_again_at,
      asks_again,
      _asks: AbortOnDropHandle::new(asks),
      title: TitleNow::default(),
      is_of_the_chat: of.helper.is_none(),
      reading,
      pressed,
      opened_last: Mutex::default(),
      folding: FoldingNow::default(),
      element,
      on_press,
      on_link,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<TranscriptProps>().clone();
    let Some(work) = self.work.get() else {
      // It can be drawn once more before it goes, and without an element that has the focus.
      self.hands_the_focus_on();
      return Column::new();
    };
    self.asks_again.get();
    let (words, now) = (Words::of(ctx), self.desk.clock.now());
    let (told, next) = lock(&self.pace).at(now, &work);
    let first = match &told.now {
      Now::Runs(steps) => steps.first().cloned(),
      _ => None,
    };
    let first_step = first.as_deref().and_then(step_of);
    let in_page = |step| InPage::of(&self.desk, &of.chat, of.helper, step);
    let first_in_page = first_step.and_then(in_page);
    let does = self.does(&told, first_in_page.as_ref(), &words);
    self
      .asks_again_at
      .send_if_modified(|at| std::mem::replace(at, next) != next);
    let steps: Vec<_> = work.made.lines.iter().chain(told.running.iter()).cloned().collect();
    let is_open = unfolded(&of.chat, of.helper).get() == Unfolded(Some(work.behind));
    let only_running = match &*told.running {
      [only] if steps.len() == 1 => step_of(only).map(|step| (&step.opens, in_page(step))),
      _ => None,
    };
    let is_said_above = first.is_some() && matches!(&only_running, Some((_, None)));
    let opens = match only_running {
      _ if steps.is_empty() => self.opens_the_thought(&of, first.is_some()),
      Some((_, Some(in_page))) => in_page.opens(),
      Some((Opens::Nothing, _)) => Marks::Nothing,
      Some((Opens::Pane(_), _)) => Marks::Pane { is_open: false },
      _ => Marks::Below { is_open },
    };
    let shown_below: Vec<_> = steps
      .iter()
      .filter(|_| is_open && opens == Marks::Below { is_open })
      .cloned()
      .collect();
    let below = (!shown_below.is_empty()).then(|| {
      let lines = shown_below
        .iter()
        .map(|line| ctx.mount_keyed::<StepLine>(&line.key.to_string(), nested(&of, line, is_said_above)));
      column_of_steps(is_said_above, lines.collect())
    });
    if !shown_below.is_empty() {
      *lock(&self.opened_last) = OpenSteps {
        lines: shown_below.into(),
        is_said_above,
      };
    } else if self.folding.get().left.is_zero() {
      *lock(&self.opened_last) = OpenSteps::default();
    }
    *lock(&self.shown) = Shown {
      work: Some(work.clone()),
      leads_to: match opens {
        Marks::Pane { .. } => steps.first().cloned(),
        _ => None,
      },
      first,
      steps,
    };
    let agent = work.agent.clone().or_else(|| {
      let with = of.chat.goes_with()?;
      let settings = self.desk.known.settings().get();
      Some(settings.account(&with.account)?.agent.name().into())
    });
    let is_away = |reading: &Reading| reading.is_away().get_untracked();
    let is_away = self.reading.as_ref().is_some_and(is_away);
    let was_pressed = self.pressed.get() == Some(opens.is_open());
    let line = drawn::AtWork {
      id: match of.helper {
        None => "at-work".into(),
        Some(helper) => format!("at-work-{helper}").into(),
      },
      agent,
      does,
      steps: told.steps,
      since: told.since,
      counts: told.counts && first_in_page.as_ref().is_none_or(InPage::counts),
      opens,
      link_in_pane: false,
      on_press: self.on_press.clone(),
      on_link: self.on_link.clone(),
      below,
      moves: was_pressed || !is_away,
      words_pass_over: !is_away,
      folds: Some(FoldsWithin {
        lasts: if was_pressed { FOLDS } else { OPENS },
        now: self.folding.clone(),
      }),
    };
    if let Some(reading) = &self.reading {
      reading.work_is(WorkShown {
        line: drawn::AtWork {
          // This is kept with the chat, and would keep the chat itself.
          on_press: Arc::new(|| {}),
          on_link: Arc::new(|_| {}),
          below: None,
          folds: None,
          ..line.clone()
        },
        steps: lock(&self.opened_last).clone(),
        folding: self.folding.clone(),
      });
    }
    Column::new()
      .width(ALL)
      .overflow_visible()
      .ref_element(self.element.clone())
      .child(drawn::at_work(&words, line))
  }

  fn on_unmounted(&self) {
    if self.work.with(Option::is_none) {
      self.hands_the_focus_on();
    }
  }
}

fn nested(of: &TranscriptProps, line: &Arc<Line>, is_said_above: bool) -> StepLineProps {
  StepLineProps {
    chat: of.chat.clone(),
    helper: of.helper,
    line: line.clone(),
    nested: true,
    is_said_above,
  }
}

fn column_of_steps(is_said_above: bool, lines: Vec<Element>) -> Element {
  Column::new()
    .width(ALL)
    .padding_left(if is_said_above { 0.0 } else { Space::Xl.px() })
    .overflow_visible()
    .spacing(Space::Sm)
    .with_children(lines)
    .into()
}

pub fn line_that_goes(words: &Words, work: &WorkShown) -> Element {
  let line = drawn::AtWork {
    id: format!("{}-goes", work.line.id).into(),
    words_pass_over: false,
    ..work.line.clone()
  };
  Column::new()
    .width(ALL)
    .describe("a11y_hidden", "true")
    .child(drawn::at_work(words, line))
    .into()
}

pub fn steps_that_go(of: &TranscriptProps, work: &WorkShown) -> Element {
  let lines = work.steps.lines.iter().map(|line| {
    let props = nested(of, line, work.steps.is_said_above);
    Element::component_keyed::<StepLine>(line.key.to_string(), props)
  });
  Column::new()
    .width(ALL)
    .padding_top(Space::Sm)
    .describe("a11y_hidden", "true")
    .child(column_of_steps(work.steps.is_said_above, lines.collect()))
    .into()
}

async fn asks_at(mut next: watch::Receiver<Option<u64>>, clock: Clock, asks_again: Signal<u64>) {
  loop {
    let at = *next.borrow_and_update();
    let changed = match at {
      None => next.changed().await,
      Some(at) => {
        let left = Duration::from_millis(at.saturating_sub(clock.now()));
        tokio::select! {
          changed = next.changed() => changed,
          () = clock.after(left) => {
            asks_again.set(at);
            next.changed().await
          }
        }
      }
    };
    if changed.is_err() {
      return;
    }
  }
}

impl AtWorkLine {
  fn hands_the_focus_on(&self) {
    let has_focus = self.element.focus_visible_within_signal().get_untracked();
    if has_focus && self.is_of_the_chat {
      self.desk.places.to_message_box();
    }
  }

  fn does(&self, told: &Told, in_page: Option<&InPage>, words: &Words) -> Does {
    let steps = match &told.now {
      Now::Thinks => return Does::Thinks,
      Now::Writes => return Does::Writes,
      Now::Waits => return Does::Waits,
      Now::Unanswered(Unanswered { attempt, of, at }) => {
        return Does::Unanswered {
          again: *at,
          attempt: (*attempt, *of),
        };
      }
      Now::SumsUp => return Does::SumsUp,
      Now::Runs(steps) => steps,
    };
    let Some(step) = steps.first().and_then(|line| step_of(line)) else {
      return Does::Waits;
    };
    if let Some(in_page) = in_page {
      let (did, about, result) = in_page.says(step, words, &self.desk.clock);
      return Does::Runs {
        did,
        about: about.into(),
        result,
      };
    }
    let did = match step.did.chat() {
      Some(chat) => &step.did.with_chat(self.title.get(&self.desk.known, chat)),
      None => &step.did,
    };
    let (did, about) = did.says(words, &self.desk.clock);
    Does::Runs {
      did,
      about: about.into(),
      result: step.result(words),
    }
  }

  fn opens_the_thought(&self, of: &TranscriptProps, names_a_step: bool) -> Marks {
    // A step that is over stands there for a moment still, and has nothing below it.
    if of.helper.is_some() || names_a_step {
      return Marks::Nothing;
    }
    let Some(is_open) = of.chat.thinking.with(|thought| {
      let thought = thought.as_ref()?;
      Some(thought::is_open(&of.chat, thought))
    }) else {
      return Marks::Nothing;
    };
    Marks::Below { is_open }
  }
}

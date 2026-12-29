mod pace;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::at_work::{self as drawn, Does};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::Opens as Marks;
use simpleharness_ui::theme::Space;
use tokio::sync::watch;
use tokio_util::task::AbortOnDropHandle;

use self::pace::{Now, Pace, Told};
use crate::chat::step::in_page::{InPage, is_beside};
use crate::chat::step::output::forget;
use crate::chat::step::{StepLine, StepLineProps, below, name, thought};
use crate::chat::title::TitleNow;
use crate::chat::transcript::TranscriptProps;
use crate::chat::transcript::reading::Reading;
use crate::desk::Desk;
use crate::known::{Fold, OpenChat, lock};
use crate::place::Pane;
use crate::story::{AtWork, Key, Line, Opens, Says, Step};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, Copy, Default, PartialEq)]
struct Unfolded(bool);

/// Those that were open. They stay there until the last of them is over, and are opened nowhere else until then.
#[derive(Default)]
struct Opened(Mutex<Vec<Key>>);

fn whose(helper: Option<u32>) -> Key {
  helper.map_or(Key::Entry(0), |helper| Key::Several(helper.into()))
}

pub fn nothing_runs(chat: &OpenChat, helper: Option<u32>) {
  let unfolded = chat.own::<Unfolded>(whose(helper));
  if unfolded.get_untracked().0 {
    unfolded.set(Unfolded(false));
  }
  forget_opened(chat, helper);
}

fn opened(chat: &OpenChat, helper: Option<u32>) -> Vec<Key> {
  let opened = chat.own::<Opened>(whose(helper));
  opened.with_untracked(|Opened(opened)| lock(opened).clone())
}

fn forget_opened(chat: &OpenChat, helper: Option<u32>) {
  let opened = chat.own::<Opened>(whose(helper));
  opened.with_untracked(|Opened(opened)| lock(opened).clear());
}

fn listed(key: Key) -> Key {
  match key {
    Key::Entry(number) => Key::Listed(number),
    key => key,
  }
}

pub fn holds(of: &TranscriptProps, key: Key) -> bool {
  let whose = whose(of.helper);
  let Unfolded(is_open) = of.chat.own(whose).get();
  let works = is_open && of.work().is_some_and(|work| !work.running.is_empty());
  works
    && of
      .chat
      .own::<Opened>(whose)
      .with_untracked(|Opened(opened)| lock(opened).contains(&key))
}

fn in_the_list(line: &Arc<Line>) -> Arc<Line> {
  Arc::new(Line {
    key: listed(line.key),
    says: line.says.clone(),
  })
}

fn step_in(line: &Arc<Line>, key: Key) -> Option<&Arc<Line>> {
  if line.key == key {
    return Some(line);
  }
  match &line.says {
    Says::Step(Step {
      opens: Opens::Steps(inside),
      ..
    }) => inside.iter().find_map(|line| step_in(line, key)),
    _ => None,
  }
}

fn is_open(chat: &OpenChat, helper: Option<u32>, steps: &[Arc<Line>]) -> bool {
  let Unfolded(all) = chat.own(whose(helper)).get();
  // Each is read, for a memo or a render hears only of those.
  let own = steps
    .iter()
    .filter(|line| chat.fold(line.key).get() == Fold::Open)
    .count();
  all || own > 0
}

fn step_of(line: &Line) -> Option<&Step> {
  match &line.says {
    Says::Step(step) => Some(step),
    _ => None,
  }
}

pub struct AtWorkLine {
  desk: Desk,
  work: Memo<Option<Arc<AtWork>>>,
  pace: Mutex<Pace>,
  shown: Arc<Mutex<Now>>,
  leads_to: Arc<Mutex<Option<Arc<Line>>>>,
  asks_again_at: watch::Sender<Option<u64>>,
  asks_again: Signal<u64>,
  _asks: AbortOnDropHandle<()>,
  title: TitleNow,
  is_of_the_chat: bool,
  element: ElementRef,
  on_press: Arc<dyn Fn() + Send + Sync>,
  on_link: Arc<dyn Fn(usize) + Send + Sync>,
}

impl Component for AtWorkLine {
  type Props = TranscriptProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, of) = (Desk::of(ctx), ctx.props::<TranscriptProps>().clone());
    let (element, reading) = (ElementRef::new(), ctx.use_context::<Reading>());
    let shown = Arc::new(Mutex::new(Now::Thinks));
    let leads_to = Arc::<Mutex<Option<Arc<Line>>>>::default();
    let on_press = {
      let (desk, of, shown, element) = (desk.clone(), of.clone(), shown.clone(), element.clone());
      let leads_to = leads_to.clone();
      Arc::new(move || {
        let leads_to = lock(&leads_to).clone();
        if let Some(step) = leads_to.as_deref().and_then(step_of) {
          if let Opens::Pane(pane) = &step.opens {
            desk.side.open(of.chat.pane_of(&desk.known, of.helper, pane));
          } else if let Some(used) = is_beside(&desk, &of.chat, of.helper, step) {
            desk.pages.bring_to_front(&of.chat, used.tab);
            desk.side.open(Pane::Browser);
          }
          return;
        }
        let steps = match &*lock(&shown) {
          Now::Runs(steps) => steps.clone(),
          _ => Arc::default(),
        };
        if steps.is_empty() && !is_open(&of.chat, of.helper, &steps) {
          if let Some(thought) = of.chat.thinking.get_untracked().filter(|_| of.helper.is_none()) {
            thought::toggle_live(&of.chat, &thought, reading.as_ref(), &element);
          }
          return;
        }
        let was_open = is_open(&of.chat, of.helper, &steps);
        if let Some(reading) = reading.as_ref().filter(|_| !was_open) {
          reading.opens(&element);
        }
        for line in steps.iter() {
          let fold = of.chat.fold(line.key);
          if was_open {
            forget(&of.chat, line.key);
          }
          fold.set(match was_open {
            false if steps.len() == 1 => Fold::Open,
            _ => Fold::AsItBegins,
          });
        }
        if was_open {
          for key in opened(&of.chat, of.helper).into_iter().map(listed) {
            forget(&of.chat, key);
            of.chat.fold(key).set(Fold::AsItBegins);
          }
          forget_opened(&of.chat, of.helper);
        }
        of.chat.own(whose(of.helper)).set(Unfolded(!was_open));
      })
    };
    let on_link = {
      let (desk, of, shown) = (desk.clone(), of.clone(), shown.clone());
      Arc::new(move |_| {
        let first = match &*lock(&shown) {
          Now::Runs(steps) => steps.first().cloned(),
          _ => None,
        };
        if let Some(step) = first.as_deref().and_then(step_of) {
          crate::chat::step::follows_link(&desk, &of.chat, of.helper, step);
        }
      })
    };
    let work = {
      let of = of.clone();
      ctx.memo(move || of.work())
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
      leads_to,
      asks_again_at,
      asks_again,
      _asks: AbortOnDropHandle::new(asks),
      title: TitleNow::default(),
      is_of_the_chat: of.helper.is_none(),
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
    lock(&self.shown).clone_from(&told.now);
    let steps = match &told.now {
      Now::Runs(steps) => steps.clone(),
      _ => Arc::default(),
    };
    let first = steps.first().and_then(|line| step_of(line));
    let in_page = |step| InPage::of(&self.desk, &of.chat, of.helper, step);
    let first_in_page = first.and_then(in_page);
    let does = self.does(&told, first_in_page.as_ref(), &words);
    self
      .asks_again_at
      .send_if_modified(|at| std::mem::replace(at, next) != next);
    let still_run: Vec<_> = steps
      .iter()
      .filter(|line| work.running.iter().any(|running| running.key == line.key))
      .cloned()
      .collect();
    let listed = self.with_those_opened(&of, &work, still_run);
    let opens = match &*listed {
      [] => self.opens_the_thought(&of, &steps),
      [only] => match step_of(only).map(|step| (&step.opens, in_page(step))) {
        Some((_, Some(in_page))) => in_page.opens(),
        None | Some((Opens::Nothing, _)) => Marks::Nothing,
        Some((Opens::Pane(_), _)) => Marks::Pane { is_open: false },
        Some(_) => Marks::Below {
          is_open: is_open(&of.chat, of.helper, &listed),
        },
      },
      _ => Marks::Below {
        is_open: is_open(&of.chat, of.helper, &listed),
      },
    };
    *lock(&self.leads_to) = match (opens, &*listed) {
      (Marks::Pane { .. }, [only]) => Some(only.clone()),
      _ => None,
    };
    let below = match (opens, &*listed) {
      (Marks::Below { is_open: true }, [only]) => {
        let only = match steps.contains(only) {
          true => only.clone(),
          false => in_the_list(only),
        };
        step_of(&only).and_then(|step| {
          let (_, about) = step.did.says(&words, &self.desk.clock);
          let id = format!("step-{}", only.key);
          below(ctx, (&of.chat, of.helper), &only, step, (&id, &name(&about)))
        })
      }
      (Marks::Below { is_open: true }, [_, ..]) => {
        let lines: Vec<_> = listed
          .iter()
          .map(|line| {
            let props = StepLineProps {
              chat: of.chat.clone(),
              helper: of.helper,
              line: in_the_list(line),
              nested: true,
              begins_open: true,
            };
            ctx.mount_keyed::<StepLine>(&line.key.to_string(), props)
          })
          .collect();
        let lines = Column::new()
          .width(ALL)
          .padding_left(Space::Lg)
          .overflow_visible()
          .spacing(Space::Sm)
          .with_children(lines);
        Some(lines.into())
      }
      _ => None,
    };
    let line = drawn::AtWork {
      id: match of.helper {
        None => "at-work".into(),
        Some(helper) => format!("at-work-{helper}").into(),
      },
      does,
      since: told.since,
      counts: told.counts && first_in_page.as_ref().is_none_or(InPage::counts),
      opens,
      link_in_pane: false,
      on_press: self.on_press.clone(),
      on_link: self.on_link.clone(),
      below,
    };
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
      Now::Runs(steps) => steps,
    };
    let Some(step) = steps.first().and_then(|line| step_of(line)) else {
      return Does::Waits;
    };
    let more = steps.len() - 1;
    if let Some(in_page) = in_page {
      let (did, about, result) = in_page.says(step, words, &self.desk.clock);
      return Does::Runs {
        did,
        about: about.into(),
        result,
        more,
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
      more,
    }
  }

  fn opens_the_thought(&self, of: &TranscriptProps, told: &[Arc<Line>]) -> Marks {
    // A step that is over stands there for a moment still, and has nothing below it.
    if of.helper.is_some() || !told.is_empty() {
      return Marks::Nothing;
    }
    let Some(first) = of.chat.thinking.with(|thought| {
      let thought = thought.as_ref()?;
      Some(thought::is_open(&of.chat, thought))
    }) else {
      return Marks::Nothing;
    };
    Marks::Below { is_open: first }
  }

  fn with_those_opened(&self, of: &TranscriptProps, work: &AtWork, still_run: Vec<Arc<Line>>) -> Vec<Arc<Line>> {
    // Another can run already of which nothing is told yet.
    if work.running.is_empty() || !is_open(&of.chat, of.helper, &still_run) {
      return still_run;
    }
    let keys = of
      .chat
      .own::<Opened>(whose(of.helper))
      .with_untracked(|Opened(opened)| {
        let mut opened = lock(opened);
        for line in &still_run {
          if !opened.contains(&line.key) {
            opened.push(line.key);
          }
        }
        opened.clone()
      });
    if keys.len() == still_run.len() {
      return still_run;
    }
    let lines = of.lines_untracked();
    let found = keys.into_iter().filter_map(|key| {
      let runs = still_run.iter().find(|line| line.key == key);
      let runs = runs.or_else(|| lines.iter().rev().find_map(|line| step_in(line, key)));
      runs.cloned()
    });
    found.collect()
  }
}

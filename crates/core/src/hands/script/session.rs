use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use simpleharness_link::on_screen;

use super::answer::{Displayed, Failure, Shown, Taken, title};
use super::heard::Heard;
use super::known::{Framed, Kept, Known, Last};
use super::words::{Awaited, Spot, Step, View, refused};
use crate::hands::look::Tree;
use crate::hands::look::text::{even_if_out_of_sight, numbered, usual_lines, with_its_card};
use crate::hands::{
  Act, Action, Allowed, Call, CameOut, Control, Done, Handle, Largest, Look, Mark, Seen, Stands, Target, Tells,
  Trouble, Wanted, Why, Window, World, has,
};
use crate::question::Who;

const PAUSE: Duration = Duration::from_millis(150);
/// What a slow app did not tell in time does not count as a change once it does.
const LOOKS_AGAIN: Duration = Duration::from_secs(1);
const STARTING: Duration = Duration::from_secs(30);
const MOST_LOOKS: usize = 20;

pub struct Session {
  pub kept: Kept,
  pub call: Call,
  pub sees: Option<Largest>,
  pub shown: Shown,
  pub counts_in: &'static str,
  pub past: Vec<Past>,
  pub came_out: Vec<(Option<u32>, CameOut)>,
  pub stopped: Option<Why>,
  pub broken: Option<Box<dyn Any + Send>>,
  /// To ask them again would only take as long again.
  pub hang: Vec<String>,
  pub apps: Vec<Used>,
  pub windows: Vec<Opened>,
  pub acted_in_last: Option<usize>,
  pub(super) outcome: Option<Outcome>,
  world: Rc<dyn World>,
  heard: Rc<Heard>,
  act: Option<Box<dyn Act>>,
  who: Who,
  last_number: u32,
}

pub(super) enum Outcome {
  Written {
    field: u32,
    text: String,
    replaces_all: bool,
  },
  State(u32),
}

pub struct Past {
  pub at: Option<u32>,
  pub what: String,
  pub done: Option<Done>,
}

pub struct Used {
  pub app: Allowed,
  pub windows_before: Vec<Handle>,
}

pub struct Opened {
  pub window: Window,
  pub app: usize,
  pub is_used: bool,
  /// If no answer has told of the window yet, it is as it was first read in this call.
  pub before: Option<Last>,
  pub(super) reported: bool,
  text_only: bool,
  looks: Vec<Looked>,
  cards: Vec<String>,
  done_when_acted_in: Option<usize>,
}

struct Looked {
  text: String,
  full: bool,
  tree: Rc<Tree>,
  is_of_all: bool,
  needs_picture: bool,
  done_before: usize,
}

pub enum Gave {
  Nothing,
  Number(u32),
  Look {
    text: String,
    picture_in_shown: Option<usize>,
  },
}

impl Opened {
  pub(super) fn needs_picture(&self, shown: &Shown) -> bool {
    !self.text_only
      && self
        .looks
        .iter()
        .rfind(|look| shown.has(&look.text))
        .is_some_and(|look| look.needs_picture)
  }

  /// `false` as well if a look in the answer shows already what came of it.
  pub fn is_act_untold(&self, shown: &Shown) -> bool {
    let is_shown = |look: &&Looked| look.is_of_all && shown.has(&look.text);
    let last = self.looks.iter().rfind(is_shown);
    self.done_when_acted_in > last.map(|look| look.done_before)
  }

  /// One that is there only in part says nothing: what is missing can be what stands near a control.
  fn texts_in_the_answer(&self, shown: &Shown, failure: Option<&Failure>) -> Vec<&str> {
    let is_the_failure = |text: &str| failure.is_some_and(|failure| failure.why.contains(text));
    let texts = self.looks.iter().map(|look| &look.text).chain(&self.cards);
    texts
      .map(String::as_str)
      .filter(|text| shown.has(text) || is_the_failure(text))
      .collect()
  }

  pub fn lines_in_the_answer(&self, shown: &Shown, failure: Option<&Failure>) -> HashMap<u32, String> {
    let mut lines = HashMap::new();
    for text in self.texts_in_the_answer(shown, failure) {
      match self.looks.iter().find(|look| look.text == text) {
        Some(look) => lines.extend(usual_lines(&look.tree, text)),
        None => lines.extend(numbered(text).map(|(number, line)| (number, even_if_out_of_sight(line).to_owned()))),
      }
    }
    lines
  }
}

impl Session {
  pub fn new(
    world: Rc<dyn World>,
    kept: Kept,
    last_number: u32,
    who: Who,
    sees: Option<Largest>,
    counts_in: &'static str,
    call: Call,
  ) -> Self {
    let (call, heard) = Heard::through(call);
    Self {
      kept,
      call,
      sees,
      shown: Shown::default(),
      counts_in,
      past: Vec::new(),
      came_out: Vec::new(),
      stopped: None,
      broken: None,
      hang: Vec::new(),
      apps: Vec::new(),
      windows: Vec::new(),
      acted_in_last: None,
      outcome: None,
      world,
      heard,
      act: None,
      who,
      last_number,
    }
  }

  pub fn heed(&mut self, trouble: &Trouble) {
    match trouble {
      Trouble::Stopped(why) => self.stopped = Some(*why),
      Trouble::Hangs { app } | Trouble::HangsWhileTyping { app, .. } => self.hang.push(app.clone()),
      _ => {}
    }
  }

  /// With this the keys are lifted, and the window and the pointer of the person are where they were.
  pub fn let_go(&mut self) {
    self.act = None;
  }

  pub fn look(&mut self) -> Result<&mut dyn Look, Trouble> {
    self.call.waits_to_be_seen()?;
    self.call.stop.check()?;
    let held = self.marks_to_go_by();
    let look = match &mut self.kept.look {
      Some(look) => look,
      none => {
        let look = none.insert(self.world.look()?);
        look.go_on_after(self.last_number);
        look
      }
    };
    look.works_for(&self.who, &self.call.stop, self.sees.is_some());
    look.hold(held);
    Ok(&mut **look)
  }

  fn marks_to_go_by(&self) -> HashSet<Mark> {
    let of_windows = self
      .windows
      .iter()
      .filter_map(|opened| Some(opened.before.as_ref()?.mark));
    self.kept.marks().chain(self.shown.marks()).chain(of_windows).collect()
  }

  fn hand(&mut self) -> Result<(&mut dyn Look, &mut dyn Act), Trouble> {
    self.look()?;
    let act = match &mut self.act {
      Some(act) => act,
      none => none.insert(self.world.act(&self.call)?),
    };
    let look = self.kept.look.as_mut().expect("it was made above");
    Ok((&mut **look, &mut **act))
  }

  /// What went out, also of an action that failed after that.
  fn hear(&mut self, at: Option<u32>) -> &[Past] {
    let before = self.past.len();
    self.past.extend(self.heard.take().into_iter().map(|did| Past {
      at,
      what: match did.done {
        Some(_) => did.what,
        None => format!("{} {}", did.what, did.app),
      },
      done: did.done,
    }));
    &self.past[before..]
  }

  pub fn known(&mut self, window: Handle) -> &mut Known {
    self.kept.known(&self.who, window)
  }

  pub fn running(&mut self) -> Result<Vec<String>, Trouble> {
    let mut names: Vec<String> = Vec::new();
    for app in self.look()?.apps()? {
      if !names.contains(&app.name) {
        names.push(app.name);
      }
    }
    Ok(names)
  }

  pub fn open(&mut self, at: Option<u32>, name: &str) -> Result<usize, Trouble> {
    let app = self.look()?.app(name)?;
    let known = self.apps.iter().position(|used| *used.app == app);
    let app = match known {
      Some(at) => self.apps[at].app.clone(),
      None => {
        // Asking gives the mouse to another chat. Restore the pointer and join the Esc listener first.
        self.let_go();
        self.call.app(app)?
      }
    };
    let mut windows = self.look()?.windows(&app)?;
    if windows.is_empty() {
      if self.kept.starts_since(&app).is_none() {
        let (look, act) = self.hand()?;
        let went = act.start(look, &app);
        if !self.hear(at).is_empty() {
          self.kept.has_started(&app);
        }
        went?;
      }
      windows = self.first_windows(&app)?;
    }
    self.kept.has_shown_a_window(&app);
    if let Some(at) = known {
      return Ok(at);
    }
    self.apps.push(Used {
      app,
      windows_before: windows.iter().map(|window| window.handle).collect(),
    });
    Ok(self.apps.len() - 1)
  }

  fn first_windows(&mut self, app: &Allowed) -> Result<Vec<Window>, Trouble> {
    let ends = Instant::now() + STARTING;
    loop {
      if let Some(front) = self.look()?.windows(app)?.first() {
        let (look, act) = self.hand()?;
        match act.settle(look, front) {
          // What an app shows while it starts can be gone again.
          Ok(()) | Err(Trouble::Closed) => {}
          Err(other) => return Err(other),
        }
        let windows = self.look()?.windows(app)?;
        if !windows.is_empty() {
          return Ok(windows);
        }
      }
      if Instant::now() >= ends {
        let since = self.kept.starts_since(app).unwrap_or(STARTING);
        return Err(refused(format!(
          "{} was started {} seconds ago and has shown no window yet. Open it again to go on waiting, or ask the user to look.",
          app.name,
          since.as_secs()
        )));
      }
      self.call.stop.wait(PAUSE)?;
    }
  }

  pub fn windows(&mut self, app: usize) -> Result<Vec<usize>, Trouble> {
    let allowed = self.apps[app].app.clone();
    let windows = self.look()?.windows(&allowed)?;
    Ok(windows.into_iter().map(|window| self.opened(app, window)).collect())
  }

  fn opened(&mut self, app: usize, window: Window) -> usize {
    let handle = window.handle;
    if let Some(at) = self.windows.iter().position(|opened| opened.window.handle == handle) {
      self.windows[at].window = window;
      return at;
    }
    let before = self.known(handle).last.clone();
    self.windows.push(Opened {
      window,
      app,
      is_used: false,
      before,
      reported: false,
      text_only: false,
      looks: Vec::new(),
      cards: Vec::new(),
      done_when_acted_in: None,
    });
    self.windows.len() - 1
  }

  pub fn window(&mut self, app: usize, title: Option<&str>) -> Result<usize, Trouble> {
    let windows = self.windows(app)?;
    let fits = |at: &&usize| title.is_none_or(|title| has(&self.windows[**at].window.title, title));
    let Some(&at) = windows.iter().find(fits) else {
      let name = &self.apps[app].app.name;
      return Err(refused(match title {
        None => format!("{name} has no window any more. Open it again."),
        Some(title) => format!("{name} has no window with {title:?} in its title."),
      }));
    };
    self.uses(at);
    Ok(at)
  }

  fn uses(&mut self, at: usize) {
    let opened = &mut self.windows[at];
    opened.is_used = true;
    self.call.does(&on_screen::Act::Uses {
      window: opened.window.handle.0 as i64,
      app: opened.window.app.name.clone(),
    });
  }

  pub fn does(&mut self, at: Option<u32>, window: usize, step: Step) -> Result<Gave, Trouble> {
    self.call.stop.check()?;
    self.uses(window);
    match step {
      Step::Look { inside, picture, full } => self.looks(at, window, inside, picture, full),
      Step::WaitFor { what, limit } => self.waits(at, window, &what, limit),
      step => {
        self.acts(at, window, step)?;
        Ok(Gave::Nothing)
      }
    }
  }

  /// Of a minimized one there is hardly anything to be seen.
  fn in_sight(&mut self, at: Option<u32>, of: usize) -> Result<Window, Trouble> {
    let mut window = self.now(of)?;
    if window.minimized {
      let (look, act) = self.hand()?;
      let went = act.restore(&window).and_then(|()| act.settle(look, &window));
      self.hear(at);
      went?;
      window = self.now(of)?;
    }
    Ok(window)
  }

  fn now(&mut self, of: usize) -> Result<Window, Trouble> {
    let handle = self.windows[of].window.handle;
    let app = self.apps[self.windows[of].app].app.clone();
    let window = self.look()?.window(&app, handle)?.ok_or(Trouble::Closed)?;
    self.windows[of].window = window.clone();
    Ok(window)
  }

  fn looks(
    &mut self,
    at: Option<u32>,
    to: usize,
    inside: Option<u32>,
    picture: View,
    full: bool,
  ) -> Result<Gave, Trouble> {
    if matches!(picture, View::Overview | View::Detail(_)) {
      self.shown.has_room()?;
    }
    let detail = if let View::Detail(area) = picture {
      let handle = self.windows[to].window.handle;
      let framed = self.known(handle).picture.ok_or_else(|| {
        refused("Show a picture of this window first, then ask for a detail in the next call.".into())
      })?;
      if area.x as u32 + area.width as u32 > framed.width || area.y as u32 + area.height as u32 > framed.height {
        return Err(refused(format!(
          "The detail must fit in the last picture of {} x {} pixels.",
          framed.width, framed.height
        )));
      }
      Some((framed.mark, area))
    } else {
      None
    };
    let window = self.in_sight(at, to)?;
    let wanted = Wanted {
      picture: match picture {
        View::Auto | View::Text => None,
        View::Overview => self.overview(),
        View::Detail(_) => self.sees,
      },
      detail,
      inside,
      ..Wanted::default()
    };
    let seen = self.look()?.look(&window, &wanted)?;
    let text = seen.text.trim_end().to_owned();
    let done_before = self.past.len();
    let opened = &mut self.windows[to];
    opened.text_only |= picture == View::Text;
    opened.before.get_or_insert_with(|| Last::of(&seen));
    if opened.looks.len() == MOST_LOOKS {
      let is_shown = |look: &Looked| self.shown.has(&look.text);
      let oldest = opened.looks.iter().position(|look| !is_shown(look));
      opened.looks.remove(oldest.unwrap_or(0));
    }
    opened.looks.push(Looked {
      text: text.clone(),
      full,
      tree: seen.tree,
      is_of_all: inside.is_none(),
      needs_picture: picture == View::Auto && inside.is_none() && seen.tells != Tells::All,
      done_before,
    });
    let picture_in_shown = seen.picture.map(|picture| {
      self.shown.take(Taken {
        picture,
        window: seen.window.clone(),
        mark: seen.mark,
        done_before,
      })
    });
    self.windows[to].window = seen.window;
    Ok(Gave::Look { text, picture_in_shown })
  }

  pub fn show(&mut self, text: String, picture: Option<usize>) {
    // A text-only look is a plain JS string. Only fold it when it identifies one window unambiguously.
    let done = self.past.len();
    let mut matching = self.windows.iter().enumerate().filter(|(_, opened)| {
      opened
        .looks
        .last()
        .is_some_and(|look| look.done_before == done && look.text == text)
    });
    let window = match (matching.next(), matching.next()) {
      (Some((at, _)), None) => Some(at),
      _ => None,
    };
    self.show_in(window, text, picture);
  }

  pub(super) fn show_in(&mut self, window: Option<usize>, text: String, picture: Option<usize>) {
    let look = window.map(|at| {
      let opened = &self.windows[at];
      let last = opened.looks.last().expect("showing a look");
      let full = opened.looks.iter().any(|look| look.full && look.text == text);
      Displayed {
        window: opened.window.handle,
        tree: last.is_of_all.then(|| Rc::downgrade(&last.tree)),
        full,
      }
    });
    self.shown.show(look, self.past.len(), text, picture);
  }

  pub(super) fn overview(&self) -> Option<Largest> {
    self.sees.map(|limits| Largest {
      side: limits.side.min(768),
      ..limits
    })
  }

  fn waits(&mut self, at: Option<u32>, to: usize, what: &Awaited, limit: Duration) -> Result<Gave, Trouble> {
    let ends = Instant::now() + limit;
    let mut was_in_the_title = false;
    let wanted = Wanted {
      sought: match what {
        Awaited::Text(text) | Awaited::Gone(text) => Some(text.clone()),
        Awaited::Control(_) => None,
      },
      ..Wanted::default()
    };
    loop {
      let seen = match self.sees_the_window(at, to, &wanted) {
        // With the window all is gone that was in it.
        Err(Trouble::Closed) if matches!(what, Awaited::Gone(_)) => return Ok(Gave::Nothing),
        seen => seen?,
      };
      let is_in_the_title = |text: &str| has(&seen.window.title, text);
      let gave = match what {
        Awaited::Text(text) => {
          // The end of a long log counts as out of sight, also while the window shows it.
          let is_in_the_window = matches!(seen.sought, Some(Stands::InSight | Stands::OutOfSight));
          (is_in_the_title(text) || is_in_the_window).then_some(Gave::Nothing)
        }
        Awaited::Gone(text) => {
          let is_in_the_title = is_in_the_title(text);
          was_in_the_title |= is_in_the_title;
          let is_told = seen.tells != Tells::Nothing || was_in_the_title;
          let is_gone = is_told && !is_in_the_title && seen.sought == Some(Stands::Nowhere);
          is_gone.then_some(Gave::Nothing)
        }
        Awaited::Control(name) => {
          let is_it = |control: &&Control| control.name.trim().to_lowercase() == name.trim().to_lowercase();
          let found = seen.controls.iter().find(is_it);
          found.map(|control| Gave::Number(control.number))
        }
      };
      if let Some(gave) = gave {
        self.windows[to].before.get_or_insert_with(|| Last::of(&seen));
        if let Gave::Number(number) = &gave {
          self.shows_what_stands_near(to, &seen, *number)?;
        }
        return Ok(gave);
      }
      let looked = Instant::now();
      loop {
        let left = ends.saturating_duration_since(Instant::now());
        if left.is_zero() {
          let seconds = limit.as_secs_f64();
          let told = match (seen.tells, seen.sought) {
            (Tells::Nothing, _) => " The app tells nothing of what is in this window but its title.",
            (Tells::Part, _) | (_, Some(Stands::NotKnown)) => {
              " The window could not be read to its end: the app has too many controls, or tells of them too slowly."
            }
            (Tells::All, _) => "",
          };
          let still = |text: &str| format!("{text:?} was still in the window after {seconds} seconds");
          let why = match (what, seen.sought) {
            (Awaited::Text(text), Some(Stands::Nowhere)) if seen.tells != Tells::Nothing => {
              format!("There was no {text:?} in the window within {seconds} seconds.")
            }
            (Awaited::Text(text), _) => {
              format!("Nobody can tell after {seconds} seconds whether {text:?} is in the window.{told}")
            }
            (Awaited::Control(name), _) => {
              format!("There was no control named {name:?} in sight within {seconds} seconds.{told}")
            }
            (Awaited::Gone(text), Some(Stands::InSight)) => format!("{}.", still(text)),
            (Awaited::Gone(text), _) if is_in_the_title(text) => format!("{}.", still(text)),
            (Awaited::Gone(text), Some(Stands::OutOfSight)) => {
              format!("{}, out of sight or far down in a long text.", still(text))
            }
            (Awaited::Gone(text), _) => {
              format!("Nobody can tell after {seconds} seconds whether {text:?} is gone.{told}")
            }
          };
          return Err(refused(format!("{why} Look at it.")));
        }
        self.call.stop.wait(PAUSE.min(left))?;
        match self.look()?.has_changed(&seen.window, seen.mark) {
          Ok(false) if looked.elapsed() < LOOKS_AGAIN => {}
          Ok(false) => break,
          Ok(true) | Err(Trouble::Closed) => break,
          Err(other) => return Err(other),
        }
      }
    }
  }

  /// A script gets the number alone, and what it returns of it says nothing of what stands near the control.
  fn shows_what_stands_near(&mut self, window: usize, seen: &Seen, number: u32) -> Result<(), Trouble> {
    let opened = &mut self.windows[window];
    if opened.lines_in_the_answer(&self.shown, None).contains_key(&number) {
      return Ok(());
    }
    let card = seen
      .tree
      .find(number)
      .and_then(|at| with_its_card(&seen.tree, at, usize::MAX));
    let card = card.expect("it was found in this tree, and takes all the room that it needs");
    let card = format!("What was waited for in {}:\n{}", title(&seen.window), card.trim_end());
    if !self.shown.takes_all_or_none(&card) {
      return Err(refused(
        "It is there, but this answer has no room left for what stands near it, and without that you get no number. Wait for \
         it in your next call."
          .into(),
      ));
    }
    opened.cards.push(card);
    Ok(())
  }

  fn sees_the_window(&mut self, at: Option<u32>, of: usize, wanted: &Wanted) -> Result<Seen, Trouble> {
    let window = self.in_sight(at, of)?;
    self.look()?.look(&window, wanted)
  }

  fn acts(&mut self, at: Option<u32>, to: usize, step: Step) -> Result<(), Trouble> {
    let window = self.windows[to].window.clone();
    let action = self.action(to, step)?;
    if self.windows[to].before.is_none() {
      let since = self.look()?.since(&window, None)?;
      self.windows[to].before = Some(Last::from(since));
    }
    let writes = match &action {
      Action::Set { target, value } => Some((*target, value, true)),
      Action::Type(text) => Some((Target::Focus, text, false)),
      _ => None,
    };
    let (look, act) = self.hand()?;
    let field = writes.and_then(|(target, ..)| look.will_write(&window, target).ok().flatten());
    let went = act.act(look, &window, &action);
    let came_out = act.came_out_differently();
    if let (Ok(_), Some(field), Some((_, text, replaces_all))) = (&went, field, writes) {
      // Without it the numbers near the field are only new ones.
      let _ = look.has_written(&window, field, text, replaces_all);
    }
    self.came_out.extend(came_out.into_iter().map(|text| (at, text)));
    if self.hear(at).iter().any(|past| past.done.is_some()) {
      self.windows[to].done_when_acted_in = Some(self.past.len());
      let earlier = self.acted_in_last.replace(to);
      self.outcome = match action {
        _ if earlier.is_some() || went.is_err() => None,
        Action::Set { value, .. } => field.map(|field| Outcome::Written {
          field,
          text: value,
          replaces_all: true,
        }),
        Action::Type(text) => field.map(|field| Outcome::Written {
          field,
          text,
          replaces_all: false,
        }),
        Action::Press(Target::Control(number))
        | Action::Click {
          target: Target::Control(number),
          ..
        } => Some(Outcome::State(number)),
        _ => None,
      };
    }
    if let Err(Trouble::Renumbered(why) | Trouble::LooksDifferent(why)) = &went {
      let cards = &mut self.windows[to].cards;
      if !cards.contains(why) {
        cards.push(why.clone());
      }
    }
    went.map(drop)
  }

  fn action(&mut self, window: usize, step: Step) -> Result<Action, Trouble> {
    Ok(match step {
      Step::Press(number) => Action::Press(self.target(window, Spot::Control(number))?),
      Step::Set(number, value) => Action::Set {
        target: self.target(window, Spot::Control(number))?,
        value,
      },
      Step::Click {
        at,
        button,
        times,
        keys,
      } => Action::Click {
        target: self.target(window, at)?,
        button,
        times,
        keys,
      },
      Step::Type(text) => Action::Type(text),
      Step::Key(key) => Action::Key(key),
      Step::Scroll { at, down, right } => Action::Scroll {
        target: self.target(window, at)?,
        down,
        right,
      },
      Step::Drag { from, to } => Action::Drag {
        from: self.target(window, from)?,
        to: self.target(window, to)?,
      },
      Step::Look { .. } | Step::WaitFor { .. } => unreachable!("they do nothing to a window"),
    })
  }

  fn target(&mut self, window: usize, spot: Spot) -> Result<Target, Trouble> {
    match spot {
      Spot::Control(number) => {
        let window = self.windows[window].window.clone();
        self.look()?.knows(&window, number)?;
        Ok(Target::Control(number))
      }
      Spot::Point(at) => {
        let handle = self.windows[window].window.handle;
        let Some(Framed { mark, width, height }) = self.known(handle).picture else {
          return Err(refused(
            "You have seen no picture of this window yet, so there is nothing to count a point in. Show a look with a \
             picture, and use the point in your next call."
              .into(),
          ));
        };
        let is_in = |at: i32, side: u32| u32::try_from(at).is_ok_and(|at| at < side);
        if !is_in(at.x, width) || !is_in(at.y, height) {
          return Err(refused(format!(
            "The point [{}, {}] is outside the picture that you have seen last, which has {width} x {height} pixels.",
            at.x, at.y
          )));
        }
        Ok(Target::Point { at, seen: mark })
      }
    }
  }
}

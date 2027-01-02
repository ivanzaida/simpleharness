use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
#[cfg(windows)]
use std::ptr;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use std::{iter, mem};

use simpleharness_core::hands::look::cards::Numbers;
use simpleharness_core::hands::look::{Node, Tree, text};
use simpleharness_core::hands::{
  Act, Action, Aim, Allowed, App, Area, Call, CameOut, Control, Did, Done, Handle, Largest, Look, Mark, Offer, Picture,
  Point, Program, Runner, Seen, Since, Stands, Stop, Target, Tells, Trouble, Wanted, Way, Window, Wish, World,
};
use simpleharness_core::question::Who;
use simpleharness_core::tools::Image;
use simpleharness_link::on_screen;
#[cfg(windows)]
use windows::Win32::Foundation::HANDLE;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, SetPropW};
#[cfg(windows)]
use windows::core::HSTRING;

/// They are never started, but whoever is asked for one goes by its file.
pub const TERMINAL: &str = if cfg!(windows) {
  r"C:\Windows\System32\cmd.exe"
} else {
  "/System/Applications/Utilities/Terminal.app"
};
pub const EXPLORER: &str = if cfg!(windows) {
  r"C:\Windows\explorer.exe"
} else {
  "/System/Library/CoreServices/Finder.app"
};

pub const HEIGHT: i32 = 20;
pub const WIDTH: i32 = 100;
const KINDS: [&str; 6] = ["button", "checkbox", "custom", "field", "list item", "text"];
pub const LONGEST_VALUE: usize = 64 * 1024;
const MOST_MARKS: usize = 128;

#[derive(Clone)]
pub struct MadeUp(Rc<RefCell<Scene>>);

type Happens = Rc<dyn Fn(&MadeUp)>;

#[derive(Default)]
struct Scene {
  apps: Vec<App>,
  windows: Vec<Made>,
  counted: u32,
  marks: VecDeque<(Mark, Moment)>,
  most_marks: usize,
  held: HashSet<Mark>,
  last_rest: Option<(Handle, Option<String>, Option<String>)>,
  reads: Cell<u32>,
  last_aim: Option<(Handle, Mark)>,
  sees: bool,
  who: Option<Who>,
  numbers: Numbers,
  aims: HashMap<u32, Aim>,
  has_the_focus: Option<Aim>,
  hang: Vec<App>,
  need_input: Vec<App>,
  when_started: HashMap<String, Happens>,
  when_pressed: HashMap<String, Happens>,
  when_typed: Option<Happens>,
  once_looked_at: Option<Happens>,
  when_given_back: Option<Happens>,
  fail_once_sent: HashMap<String, Trouble>,
  done: Vec<Action>,
  came_out: Vec<CameOut>,
  hands_given_back: u32,
}

struct Made {
  window: Window,
  controls: Vec<Control>,
  out_of_sight: HashSet<u32>,
  focus: Option<u32>,
  watched: Option<Rc<dyn Fn() -> String>>,
  drawn: Option<Rc<dyn Fn() -> String>>,
  is_out_of_reach_of_the_mouse: bool,
  tells_late: bool,
  is_not_told_once: Option<String>,
  is_kept_from_pictures: bool,
}

#[derive(Clone, PartialEq)]
struct Moment {
  window: Handle,
  controls: Vec<Control>,
  watched: Option<String>,
  drawn: Option<String>,
}

pub fn button(name: &str) -> Control {
  control("button", name, None, Offer::Press)
}

pub fn field(name: &str, value: &str) -> Control {
  control("field", name, Some(value), Offer::Set)
}

pub fn password(name: &str) -> Control {
  Control {
    is_password: true,
    ..control("field", name, None, Offer::Set)
  }
}

/// Its number and its place come with the window.
pub fn control(kind: &str, name: &str, value: Option<&str>, offer: Offer) -> Control {
  Control {
    number: 0,
    kind: kind.into(),
    name: name.into(),
    value: value.map(str::to_owned),
    place: Area::default(),
    offers: vec![offer],
    is_password: false,
  }
}

impl MadeUp {
  pub fn new() -> Self {
    Self(Rc::new(RefCell::new(Scene {
      most_marks: MOST_MARKS,
      sees: true,
      ..Scene::default()
    })))
  }

  /// Of those that nobody holds. A wait has to last for half a minute until it has made as many as the real one keeps.
  pub fn keeps_only_so_many_marks(&self, count: usize) {
    self.0.borrow_mut().most_marks = count;
  }

  pub fn app(&self, name: &str) -> App {
    let app = App {
      name: name.into(),
      program: Program::File(format!(r"C:\Program Files\{name}\{name}.exe")),
      signer: Some("Contoso".into()),
    };
    self.has_app(app.clone());
    app
  }

  pub fn has_app(&self, app: App) {
    self.0.borrow_mut().apps.push(app);
  }

  /// In front of those that are there. The first control has the focus.
  pub fn window(&self, app: &App, title: &str, controls: impl IntoIterator<Item = Control>) -> Window {
    let handle = Handle(self.0.borrow_mut().count() as isize);
    let window = Window {
      handle,
      app: app.clone(),
      title: title.into(),
      place: Area {
        x: 500,
        y: 300,
        width: 400,
        height: 300,
      },
      scale: 1.0,
      minimized: false,
    };
    self.has_window(window.clone(), controls);
    window
  }

  pub fn has_window(&self, window: Window, controls: impl IntoIterator<Item = Control>) {
    let mut scene = self.0.borrow_mut();
    let controls = controls.into_iter().map(|control| Control {
      number: scene.count(),
      ..control
    });
    let controls: Vec<_> = controls.collect();
    let mut made = Made {
      window,
      focus: controls.first().map(|control| control.number),
      controls,
      out_of_sight: HashSet::new(),
      watched: None,
      drawn: None,
      is_out_of_reach_of_the_mouse: false,
      tells_late: false,
      is_not_told_once: None,
      is_kept_from_pictures: false,
    };
    made.stand_below_each_other();
    scene.windows.insert(0, made);
  }

  /// Whatever this says is a part of the window: for one that is real and changes by itself.
  pub fn watch(&self, window: &Window, says: impl Fn() -> String + 'static) {
    self.change(window, |made| made.watched = Some(Rc::new(says)));
  }

  pub fn is_drawn(&self, window: &Window, like: impl Fn() -> String + 'static) {
    self.change(window, |made| made.drawn = Some(Rc::new(like)));
  }

  pub fn aims(&self, number: u32, aim: Aim) {
    self.0.borrow_mut().aims.insert(number, aim);
  }

  pub fn focuses(&self, aim: Aim) {
    self.0.borrow_mut().has_the_focus = Some(aim);
  }

  pub fn types_otherwise(&self, texts: impl IntoIterator<Item = CameOut>) {
    self.0.borrow_mut().came_out.extend(texts);
  }

  pub fn number(&self, name: &str) -> u32 {
    let which = self.which(name);
    let holds_it = |made: &&Made| made.controls.iter().any(|control| control.number == which);
    let window = self.0.borrow().windows.iter().find(holds_it).unwrap().window.clone();
    let tree = self.numbered(&window, self.flat_tree(&window, true));
    tree.nodes[tree.find_control(which).unwrap()].number
  }

  fn numbered(&self, window: &Window, mut tree: Tree) -> Rc<Tree> {
    self.numbers(|numbers, who| numbers.give(who, window.handle, &mut tree, None));
    Rc::new(tree)
  }

  fn which(&self, name: &str) -> u32 {
    let scene = self.0.borrow();
    let mut controls = scene.windows.iter().flat_map(|made| &made.controls);
    controls.find(|control| control.name == name).unwrap().number
  }

  fn numbers<T>(&self, ask: impl FnOnce(&mut Numbers, &Who) -> T) -> T {
    let scene = &mut *self.0.borrow_mut();
    let nobody = Who {
      agent: "tester".into(),
      helper_of: None,
      helper: None,
      script: None,
    };
    ask(&mut scene.numbers, scene.who.as_ref().unwrap_or(&nobody))
  }

  pub fn value(&self, name: &str) -> Option<String> {
    let scene = self.0.borrow();
    let mut controls = scene.windows.iter().flat_map(|made| &made.controls);
    controls.find(|control| control.name == name).unwrap().value.clone()
  }

  pub fn sets(&self, window: &Window, name: &str, value: &str) {
    self.change(window, |made| {
      let mut controls = made.controls.iter_mut();
      controls.find(|control| control.name == name).unwrap().value = Some(value.into());
    });
  }

  /// As a list does that uses the same controls again for other rows.
  pub fn renames(&self, window: &Window, name: &str, new: &str) {
    self.change(window, |made| {
      let mut controls = made.controls.iter_mut();
      controls.find(|control| control.name == name).unwrap().name = new.into();
    });
  }

  /// Those below move up.
  pub fn removes(&self, window: &Window, name: &str) {
    self.change(window, |made| {
      made.controls.retain(|control| control.name != name);
      made.stand_below_each_other();
    });
  }

  pub fn comes_above(&self, window: &Window, control: Control) {
    let number = self.0.borrow_mut().count();
    self.change(window, |made| {
      made.controls.insert(0, Control { number, ..control });
      made.stand_below_each_other();
    });
  }

  pub fn comes_below(&self, window: &Window, control: Control) {
    let number = self.0.borrow_mut().count();
    self.change(window, |made| {
      made.controls.push(Control { number, ..control });
      made.stand_below_each_other();
    });
  }

  pub fn comes_over_all(&self, window: &Window, control: Control) {
    let number = self.0.borrow_mut().count();
    self.change(window, |made| {
      let place = Area {
        x: 0,
        y: 0,
        ..made.window.place
      };
      made.controls.insert(
        0,
        Control {
          number,
          place,
          ..control
        },
      );
    });
  }

  /// As the key tab does: the next one has the focus.
  pub fn leads_on(&self, window: &Window) {
    self.change(window, |made| {
      let mut controls = made.controls.iter().map(|control| control.number);
      controls.find(|control| Some(*control) == made.focus);
      made.focus = controls.next();
    });
  }

  pub fn is_out_of_sight(&self, window: &Window, name: &str) {
    let which = self.which(name);
    self.change(window, |made| {
      made.out_of_sight.insert(which);
    });
  }

  pub fn minimizes(&self, window: &Window) {
    self.change(window, |made| made.window.minimized = true);
  }

  /// What comes too late in one look, and in time in the next one, is no change.
  pub fn tells_late(&self, window: &Window) {
    self.change(window, |made| made.tells_late = true);
  }

  pub fn tells_the_next_look_nothing_of(&self, window: &Window, name: &str) {
    self.change(window, |made| made.is_not_told_once = Some(name.into()));
  }

  pub fn is_kept_from_pictures(&self, window: &Window) {
    self.change(window, |made| made.is_kept_from_pictures = true);
  }

  pub fn is_called(&self, window: &Window, title: &str) {
    self.change(window, |made| made.window.title = title.into());
  }

  pub fn is_out_of_reach_of_the_mouse(&self, window: &Window) {
    self.change(window, |made| made.is_out_of_reach_of_the_mouse = true);
  }

  pub fn closes(&self, window: &Window) {
    let mut scene = self.0.borrow_mut();
    scene.windows.retain(|made| made.window.handle != window.handle);
  }

  pub fn hangs(&self, app: &App) {
    self.0.borrow_mut().hang.push(app.clone());
  }

  /// Nothing but the mouse and keyboard gets through to it.
  pub fn needs_input(&self, app: &App) {
    self.0.borrow_mut().need_input.push(app.clone());
  }

  pub fn when_started(&self, app: &App, happens: impl Fn(&Self) + 'static) {
    let mut scene = self.0.borrow_mut();
    scene.when_started.insert(app.name.clone(), Rc::new(happens));
  }

  pub fn when_pressed(&self, name: &str, happens: impl Fn(&Self) + 'static) {
    let mut scene = self.0.borrow_mut();
    scene.when_pressed.insert(name.into(), Rc::new(happens));
  }

  pub fn when_typed(&self, happens: impl Fn(&Self) + 'static) {
    self.0.borrow_mut().when_typed = Some(Rc::new(happens));
  }

  /// Right after the next look, and only after that one.
  pub fn once_looked_at(&self, happens: impl Fn(&Self) + 'static) {
    self.0.borrow_mut().once_looked_at = Some(Rc::new(happens));
  }

  pub fn when_given_back(&self, happens: impl Fn(&Self) + 'static) {
    self.0.borrow_mut().when_given_back = Some(Rc::new(happens));
  }

  pub fn fails_once_sent(&self, name: &str, why: Trouble) {
    self.0.borrow_mut().fail_once_sent.insert(name.into(), why);
  }

  pub fn done(&self) -> Vec<Action> {
    self.0.borrow().done.clone()
  }

  pub fn hands_given_back(&self) -> u32 {
    self.0.borrow().hands_given_back
  }

  pub fn reads(&self) -> u32 {
    self.0.borrow().reads.get()
  }

  pub fn forget_reads(&self) {
    self.0.borrow().reads.set(0);
  }

  fn change(&self, window: &Window, change: impl FnOnce(&mut Made)) {
    let mut scene = self.0.borrow_mut();
    let mut windows = scene.windows.iter_mut();
    change(windows.find(|made| made.window.handle == window.handle).unwrap());
  }

  fn now(&self, window: &Window) -> Result<(Window, Moment), Trouble> {
    self.answers(&window.app)?;
    let scene = self.0.borrow();
    scene.reads.set(scene.reads.get() + 1);
    let mut windows = scene.windows.iter();
    let made = windows.find(|made| made.window.handle == window.handle);
    let made = made.ok_or(Trouble::Closed)?;
    let moment = Moment {
      window: window.handle,
      controls: made.controls.clone(),
      watched: made.watched.as_ref().map(|says| says()),
      drawn: made.drawn.as_ref().map(|like| like()),
    };
    Ok((made.window.clone(), moment))
  }

  fn answers(&self, app: &App) -> Result<(), Trouble> {
    match self.0.borrow().hang.contains(app) {
      true => Err(Trouble::Hangs { app: app.name.clone() }),
      false => Ok(()),
    }
  }

  fn keep(&self, moment: Moment) -> Mark {
    let mut scene = self.0.borrow_mut();
    let mark = Mark(scene.count().into());
    scene.marks.push_back((mark, moment));
    let Scene {
      marks,
      held,
      most_marks,
      ..
    } = &mut *scene;
    let of_nobody = |(mark, _): &(Mark, Moment)| !held.contains(mark);
    if marks.iter().filter(|mark| of_nobody(mark)).count() > *most_marks {
      let oldest = marks.iter().position(of_nobody).unwrap();
      marks.remove(oldest);
    }
    mark
  }

  fn flat_tree(&self, window: &Window, is_all: bool) -> Tree {
    let (mut controls, mut out_of_sight) = (Vec::new(), HashSet::new());
    self.change(window, |made| {
      let told = made
        .controls
        .iter()
        .filter(|control| is_all || !made.is_untold(control));
      controls = told.map(cut).collect();
      out_of_sight = made.out_of_sight.clone();
    });
    let end = controls.len() + 1;
    let root = Node {
      control: window.handle.0 as u32,
      kind: "window",
      name: window.title.clone(),
      seen: Some(window.place),
      lacks_some_inside: !is_all,
      end,
      ..Node::default()
    };
    let nodes = controls.iter().zip(1..).map(|(control, at)| Node {
      control: control.number,
      kind: KINDS.into_iter().find(|kind| *kind == control.kind).unwrap(),
      name: control.name.clone(),
      value: control.value.as_deref().map(Rc::from),
      place: control.place,
      seen: Some(control.place).filter(|_| !out_of_sight.contains(&control.number)),
      offers: control.offers.clone(),
      is_password: control.is_password,
      parent: Some(0),
      end: at + 1,
      ..Node::default()
    });
    Tree {
      nodes: iter::once(root).chain(nodes).collect(),
      is_silent: controls.is_empty(),
      ..Tree::default()
    }
  }

  fn then(&self, seen: Mark, window: &Window) -> Result<Moment, Trouble> {
    let scene = self.0.borrow();
    let mut marks = scene.marks.iter();
    let then = marks.find(|(mark, then)| *mark == seen && then.window == window.handle);
    then.map(|(_, then)| then.clone()).ok_or(Trouble::Changed)
  }

  fn is_late(&self, window: &Window) -> bool {
    let scene = self.0.borrow();
    let mut windows = scene.windows.iter();
    windows.any(|made| made.window.handle == window.handle && made.tells_late)
  }
}

impl Made {
  fn is_untold(&self, control: &Control) -> bool {
    self.is_not_told_once.as_ref() == Some(&control.name)
  }

  fn stand_below_each_other(&mut self) {
    for (control, row) in self.controls.iter_mut().zip(0..) {
      control.place = Area {
        x: 0,
        y: row * HEIGHT,
        width: WIDTH,
        height: HEIGHT,
      };
    }
  }
}

impl Scene {
  fn count(&mut self) -> u32 {
    self.counted += 1;
    self.counted
  }
}

impl World for MadeUp {
  fn look(&self) -> Result<Box<dyn Look>, Trouble> {
    Ok(Box::new(self.clone()))
  }

  fn act(&self, call: &Call) -> Result<Box<dyn Act>, Trouble> {
    Ok(Box::new(Hand {
      world: self.clone(),
      call: call.clone(),
    }))
  }
}

impl Look for MadeUp {
  fn works_for(&mut self, who: &Who, _: &Stop, sees: bool) {
    let mut scene = self.0.borrow_mut();
    (scene.who, scene.sees) = (Some(who.clone()), sees);
  }

  fn go_on_after(&mut self, last: u32) {
    self.0.borrow_mut().numbers.go_on_after(last);
  }

  fn hold(&mut self, marks: HashSet<Mark>) {
    self.0.borrow_mut().held = marks;
  }

  fn apps(&mut self) -> Result<Vec<App>, Trouble> {
    let mut apps: Vec<App> = Vec::new();
    for made in &self.0.borrow().windows {
      if !apps.contains(&made.window.app) {
        apps.push(made.window.app.clone());
      }
    }
    Ok(apps)
  }

  fn app(&mut self, name: &str) -> Result<App, Trouble> {
    let scene = self.0.borrow();
    let mut fit = scene.apps.iter().filter(|app| app.name.eq_ignore_ascii_case(name));
    match (fit.next(), fit.next()) {
      (Some(app), None) => Ok(app.clone()),
      (None, _) => Err(Trouble::Refused(format!("There is no app `{name}`."))),
      _ => Err(Trouble::Refused(format!("There are several apps `{name}`."))),
    }
  }

  fn windows(&mut self, app: &Allowed) -> Result<Vec<Window>, Trouble> {
    self.answers(app)?;
    let scene = self.0.borrow();
    let windows = scene.windows.iter().map(|made| &made.window);
    Ok(windows.filter(|window| window.app == **app).cloned().collect())
  }

  fn is_of(&mut self, app: &App, window: Handle) -> Result<bool, Trouble> {
    // SAFETY: a handle that is made up, or of a window that is gone, gives none.
    #[cfg(windows)]
    let around = Handle::from(unsafe { GetAncestor(window.into(), GA_ROOT) });
    #[cfg(not(windows))]
    let around = window;
    let scene = self.0.borrow();
    let mut windows = scene.windows.iter().map(|made| &made.window);
    Ok(windows.any(|made| made.app == *app && [window, around].contains(&made.handle)))
  }

  fn look(&mut self, window: &Window, wanted: &Wanted) -> Result<Seen, Trouble> {
    let (window, moment) = self.now(window)?;
    let known = |number| self.numbers(|numbers, who| numbers.find(who, window.handle, number).cloned());
    let known = wanted.inside.map(known).transpose()?;
    let (mut is_untold, mut is_kept) = (false, false);
    self.change(&window, |made| {
      is_untold = made.is_not_told_once.is_some();
      is_kept = made.is_kept_from_pictures;
    });
    let tree = self.flat_tree(&window, !is_untold);
    self.change(&window, |made| made.is_not_told_once = None);
    let tree = self.numbered(&window, tree);
    let inside = known.map(|known| known.find_in(&tree).ok_or_else(|| no_control(wanted.inside)));
    let inside = inside.transpose()?;
    let tells = tree.tells(None);
    let sought = wanted.sought.as_ref().map(|text| {
      let text = text.to_lowercase();
      let has = |said: &str| said.to_lowercase().contains(&text);
      let says = |node: &&Node| has(&node.name) || node.value.as_deref().is_some_and(has);
      let said = |control: &Control| has(&control.name) || control.value.as_deref().is_some_and(has);
      if tree.nodes[1..]
        .iter()
        .filter(|node| node.seen.is_some())
        .any(|node| says(&node))
      {
        Stands::InSight
      } else if moment
        .controls
        .iter()
        .filter(|control| tree.find_control(control.number).is_some())
        .any(said)
      {
        Stands::OutOfSight
      } else if tells == Tells::Part {
        Stands::NotKnown
      } else {
        Stands::Nowhere
      }
    });
    let shown = text::shown(&tree, inside);
    let mut said = text::look(&tree, inside, &shown, self.0.borrow().sees);
    if is_kept && wanted.picture.is_some() {
      said.insert_str(0, "There is no picture: the app does not let its window be captured.\n");
    }
    let picture = wanted
      .picture
      .filter(|_| !window.minimized && !is_kept)
      .map(|largest| picture(&window, largest, wanted.detail.map(|(_, area)| area)));
    let nodes = tree.nodes.iter().zip(&shown).filter(|(_, is_shown)| **is_shown);
    let controls = nodes.map(|(node, _)| node.as_control()).collect();
    let mark = self.keep(moment);
    let happens = self.0.borrow_mut().once_looked_at.take();
    if let Some(happens) = happens {
      happens(self);
    }
    Ok(Seen {
      window,
      mark,
      tree,
      text: said,
      controls,
      tells,
      picture,
      sought,
    })
  }

  fn same_view(&self, before: Mark, now: Mark) -> bool {
    let scene = self.0.borrow();
    let at = |mark| scene.marks.iter().find(|(key, _)| *key == mark).map(|(_, view)| view);
    at(before).zip(at(now)).is_some_and(|(a, b)| a == b)
  }

  fn knows(&self, window: &Window, number: u32) -> Result<(), Trouble> {
    self.numbers(|numbers, who| numbers.find(who, window.handle, number).map(drop))
  }

  fn since(&mut self, window: &Window, seen: Option<Mark>) -> Result<Since, Trouble> {
    let (window, now) = self.now(window)?;
    let then = seen.and_then(|seen| self.then(seen, &window).ok());
    let tree = self.flat_tree(&window, true);
    Ok(Since {
      tree: self.numbered(&window, tree),
      looks_different: then.is_some_and(|then| then.drawn != now.drawn),
      mark: self.keep(now),
    })
  }

  fn mark(&mut self, window: &Window) -> Result<Mark, Trouble> {
    let (_, now) = self.now(window)?;
    Ok(self.keep(now))
  }

  fn has_changed(&mut self, window: &Window, since: Mark) -> Result<bool, Trouble> {
    let has_changed = self.now(window)?.1 != self.then(since, window)?;
    Ok(has_changed && !self.is_late(window))
  }

  fn has_moved(&mut self, window: &Window) -> Result<bool, Trouble> {
    self.answers(&window.app)?;
    let now = {
      let scene = self.0.borrow();
      let made = scene.windows.iter().find(|made| made.window.handle == window.handle);
      let made = made.ok_or(Trouble::Closed)?;
      (
        made.window.handle,
        made.watched.as_ref().map(|says| says()),
        made.drawn.as_ref().map(|like| like()),
      )
    };
    let then = self.0.borrow_mut().last_rest.replace(now.clone());
    Ok(then.is_some_and(|then| then.0 == now.0 && then != now) && !self.is_late(window))
  }

  fn will_write(&mut self, window: &Window, target: Target) -> Result<Option<u32>, Trouble> {
    let which = match target {
      Target::Control(number) => {
        let known = self.numbers(|numbers, who| numbers.find(who, window.handle, number).cloned());
        Some(known?.control)
      }
      target => self.aim(window, target)?.which,
    };
    let tree = self.flat_tree(window, true);
    self.numbers(|numbers, who| numbers.will_write(who, &tree, which));
    Ok(which)
  }

  fn has_written(&mut self, window: &Window, _: u32, text: &str, replaces_all: bool) -> Result<(), Trouble> {
    self.answers(&window.app)?;
    if !self
      .0
      .borrow()
      .windows
      .iter()
      .any(|made| made.window.handle == window.handle)
    {
      return Err(Trouble::Closed);
    }
    let tree = self.flat_tree(window, true);
    self.numbers(|numbers, who| numbers.has_written(who, window.handle, &tree, text, replaces_all));
    Ok(())
  }

  fn last_place(&self, window: &Window, target: Target) -> Option<(Handle, Point)> {
    let Target::Control(number) = target else { return None };
    if let Some(aim) = self.0.borrow().aims.get(&number) {
      return aim.is_in_sight.then_some((aim.handle, aim.point));
    }
    let known = self.numbers(|numbers, who| numbers.find(who, window.handle, number).cloned());
    let which = known.ok()?.control;
    let scene = self.0.borrow();
    let mut read = scene.marks.iter().rev();
    let (_, last) = read.find(|(_, then)| then.window == window.handle)?;
    let Area { x, y, width, height } = last.controls.iter().find(|control| control.number == which)?.place;
    let at = Point {
      x: window.place.x + x + width / 2,
      y: window.place.y + y + height / 2,
    };
    Some((window.handle, at))
  }

  fn aim(&mut self, window: &Window, target: Target) -> Result<Aim, Trouble> {
    self.0.borrow_mut().last_aim = None;
    if let (Target::Focus, Some(aim)) = (target, &self.0.borrow().has_the_focus) {
      return Ok(aim.clone());
    }
    let Target::Control(number) = target else {
      let (window, moment) = self.now(window)?;
      let aim = self.aim_in(&window, target, &moment);
      if aim.is_ok() {
        let mark = self.keep(moment);
        self.0.borrow_mut().last_aim = Some((window.handle, mark));
      }
      return aim;
    };
    if let Some(aim) = self.0.borrow().aims.get(&number) {
      return Ok(aim.clone());
    }
    let (window, moment) = self.now(window)?;
    let tree = self.flat_tree(&window, true);
    let which = self.numbers(|numbers, who| Ok(numbers.find(who, window.handle, number)?.control))?;
    let base = self.aim_in(&window, Target::Control(which), &moment);
    let aim = self.numbers(|numbers, who| {
      numbers.aim(who, window.handle, number, tree, |tree, at| Aim {
        control: Some(tree.nodes[at].as_control()),
        ..base.expect("it is in the window")
      })
    });
    if aim.is_ok() {
      let mark = self.keep(moment);
      self.0.borrow_mut().last_aim = Some((window.handle, mark));
    }
    aim
  }

  fn aim_mark(&self, window: &Window) -> Option<Mark> {
    self
      .0
      .borrow()
      .last_aim
      .filter(|(handle, _)| *handle == window.handle)
      .map(|(_, mark)| mark)
  }
}

impl MadeUp {
  fn aim_in(&self, window: &Window, target: Target, now: &Moment) -> Result<Aim, Trouble> {
    let window = window.clone();
    let (control, at) = match target {
      Target::Control(which) => {
        let control = now.controls.iter().find(|control| control.number == which);
        (Some(control.cloned().ok_or(Trouble::Changed)?), None)
      }
      Target::Point { at, seen } => {
        let then = self.then(seen, &window)?;
        let [before, there] = [&then, now].map(|moment| front_at(at, &moment.controls).cloned());
        let numbers = [&before, &there].map(|control| control.as_ref().map(|control| control.number));
        if numbers[0] != numbers[1] {
          return Err(Trouble::Changed);
        }
        // Where the app tells of nothing only the colours say what is there.
        if before != there || there.is_none() && then.drawn != now.drawn {
          return Err(looks_different());
        }
        (there, Some(at))
      }
      Target::Focus => {
        let scene = self.0.borrow();
        let made = scene.windows.iter().find(|made| made.window.handle == window.handle);
        let focus = made.and_then(|made| made.focus);
        let mut controls = now.controls.iter();
        let focused = controls.find(|control| Some(control.number) == focus);
        (focused.cloned(), None)
      }
    };
    let place = control.as_ref().map_or(Area::default(), |control| control.place);
    let at = at.unwrap_or(Point {
      x: place.x + place.width / 2,
      y: place.y + place.height / 2,
    });
    let scene = self.0.borrow();
    let mut made = scene.windows.iter();
    let made = made.find(|made| made.window.handle == window.handle).unwrap();
    let is_in_front =
      |control: &Control| front_at(at, &now.controls) == Some(control) && !made.out_of_sight.contains(&control.number);
    let is_in_sight = !made.is_out_of_reach_of_the_mouse && control.as_ref().is_none_or(is_in_front);
    Ok(Aim {
      element: None,
      which: control.as_ref().map(|control| control.number),
      control,
      handle: window.handle,
      point: Point {
        x: window.place.x + at.x,
        y: window.place.y + at.y,
      },
      is_in_sight,
      gets_its_click: None,
    })
  }
}

fn looks_different() -> Trouble {
  Trouble::LooksDifferent(Trouble::Changed.to_string())
}

fn no_control(number: Option<u32>) -> Trouble {
  Trouble::Refused(format!("There is no control {}.", number.unwrap_or_default()))
}

fn front_at(point: Point, controls: &[Control]) -> Option<&Control> {
  controls.iter().find(|control| is_in(point, control.place))
}

fn is_in(point: Point, area: Area) -> bool {
  (area.x..area.x + area.width).contains(&point.x) && (area.y..area.y + area.height).contains(&point.y)
}

fn cut(control: &Control) -> Control {
  let value = control.value.as_deref();
  Control {
    value: value.map(|value| value[..value.floor_char_boundary(LONGEST_VALUE)].into()),
    ..control.clone()
  }
}

/// Not a real one: nobody unpacks it.
fn picture(window: &Window, largest: Largest, detail: Option<Area>) -> Picture {
  let side = |side: i32| (side as u32).min(largest.side);
  let area = detail.unwrap_or(window.place);
  Picture {
    image: Image {
      media_type: "image/png".into(),
      bytes: Arc::from(window.title.as_bytes()),
    },
    width: side(area.width),
    height: side(area.height),
  }
}

struct Hand {
  world: MadeUp,
  call: Call,
}

impl Hand {
  fn aim(&self, look: &mut dyn Look, window: &Window, action: &Action) -> Result<Option<Control>, Trouble> {
    let target = match action {
      Action::Press(target) | Action::Drag { from: target, .. } => *target,
      Action::Set { target, .. } | Action::Click { target, .. } | Action::Scroll { target, .. } => *target,
      Action::Type(_) | Action::Key(_) => Target::Focus,
    };
    let control = look.aim(window, target)?.control;
    match control.as_ref().is_some_and(|control| control.is_password) {
      true => Err(Trouble::Refused("That is a field for a password.".into())),
      false => Ok(control),
    }
  }

  fn did(&self, app: &App, what: &str, done: Option<Done>) {
    self.call.did(&Did {
      app: app.name.clone(),
      what: what.into(),
      done,
    });
  }
}

impl Act for Hand {
  fn start(&mut self, _look: &mut dyn Look, app: &Allowed) -> Result<(), Trouble> {
    let happens = self.world.0.borrow().when_started.get(&app.name).cloned();
    if let Some(happens) = happens {
      happens(&self.world);
    }
    self.did(app, "start", None);
    Ok(())
  }

  fn restore(&mut self, window: &Window) -> Result<(), Trouble> {
    self.world.now(window)?;
    self.world.change(window, |made| made.window.minimized = false);
    Ok(())
  }

  fn act(&mut self, look: &mut dyn Look, window: &Window, action: &Action) -> Result<Done, Trouble> {
    self.call.waits_to_be_seen()?;
    self.call.stop.check()?;
    let mut control = self.aim(look, window, action)?;
    let way = match self.world.0.borrow().need_input.contains(&window.app) {
      true => Way::Real,
      false if matches!(action, Action::Press(_) | Action::Set { .. }) => Way::Control,
      false => Way::Message,
    };
    if way == Way::Real {
      self.call.input(&window.app)?;
      control = self.aim(look, window, action)?;
    }
    self.world.0.borrow_mut().done.push(action.clone());
    let named = control.as_ref().map(|control| &control.name);
    let fails = named.and_then(|name| self.world.0.borrow().fail_once_sent.get(name).cloned());
    let done = Done {
      way,
      arrived: control.is_some() && fails.is_none(),
    };
    self.did(&window.app, &action.to_string(), Some(done));
    if let Some(why) = fails {
      return Err(why);
    }
    let Some(control) = control else { return Ok(done) };
    match action {
      Action::Set { value, .. } => self.world.sets(window, &control.name, value),
      Action::Type(text) => {
        let value = control.value.unwrap_or_default() + text;
        self.world.sets(window, &control.name, &value);
        let happens = self.world.0.borrow().when_typed.clone();
        if let Some(happens) = happens {
          happens(&self.world);
        }
      }
      Action::Press(_) | Action::Click { .. } => {
        let happens = self.world.0.borrow().when_pressed.get(&control.name).cloned();
        if let Some(happens) = happens {
          happens(&self.world);
        }
      }
      _ => {}
    }
    Ok(done)
  }

  fn settle(&mut self, _look: &mut dyn Look, window: &Window) -> Result<(), Trouble> {
    self.call.stop.check()?;
    self.world.now(window).map(drop)
  }

  fn came_out_differently(&mut self) -> Vec<CameOut> {
    mem::take(&mut self.world.0.borrow_mut().came_out)
  }
}

impl Drop for Hand {
  fn drop(&mut self) {
    self.world.0.borrow_mut().hands_given_back += 1;
    let happens = self.world.0.borrow().when_given_back.clone();
    if let Some(happens) = happens {
      happens(&self.world);
    }
  }
}

#[derive(Default)]
pub struct Listening {
  pub asked: RefCell<Vec<Wish>>,
  pub did: RefCell<Vec<Did>>,
  pub refuses: RefCell<Vec<Wish>>,
  pub told: RefCell<Vec<on_screen::Act>>,
  pub is_watched: Cell<bool>,
  pub is_unseen: RefCell<Option<IsSo>>,
  pub when_told: RefCell<Option<Told>>,
  pub once_it_would_wait: RefCell<Option<Box<dyn FnOnce()>>>,
}

type Told = Rc<dyn Fn(&on_screen::Act)>;
type IsSo = Box<dyn Fn() -> bool>;

#[cfg(windows)]
pub fn marks_as_showing_an_agent(window: Handle) {
  let is_so = HANDLE(ptr::without_provenance_mut(1));
  // SAFETY: the window is of the test, and the name lives until it returns.
  unsafe { SetPropW(window.into(), &HSTRING::from(on_screen::WINDOW_PROPERTY), Some(is_so)) }.unwrap();
}

impl Listening {
  pub fn call(self: &Rc<Self>, limit: Duration) -> Call {
    Call::new(Stop::after(limit), self.clone())
  }
}

impl Runner for Listening {
  fn may(&self, wish: &Wish) -> Result<(), Trouble> {
    self.asked.borrow_mut().push(wish.clone());
    match self.refuses.borrow().contains(wish) {
      true => Err(Trouble::Refused("The user has said no.".into())),
      false => Ok(()),
    }
  }

  fn did(&self, did: &Did) {
    self.did.borrow_mut().push(did.clone());
  }

  fn does(&self, act: &on_screen::Act) {
    self.told.borrow_mut().push(act.clone());
    let happens = self.when_told.borrow().clone();
    if let Some(happens) = happens {
      happens(act);
    }
  }

  /// It is asked for right before a wait for the cursor.
  fn is_watched(&self) -> bool {
    if self.is_watched.get()
      && let Some(happens) = self.once_it_would_wait.take()
    {
      happens();
    }
    self.is_watched.get()
  }

  fn has_lost_sight(&self) -> bool {
    self.is_unseen.borrow().as_ref().is_some_and(|is_so| is_so())
  }
}

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::super::{Area, Control, Handle, Offer, Point, Tells};
use super::kinds::*;

const DEEPEST: usize = 200;
const MOST_TOLD_APART: usize = 100_000;
const LONGEST_NAME: usize = 120;
const LONGEST_VALUE: usize = 200;
/// Quotes and ends of lines take two signs each, and the line has to fit into a look all the same.
const LONGEST_INSIDE: usize = 7_500;
const END_OF_TEXT: usize = 50;

/// In percent, from the left and from above. `None` where it does not scroll.
pub type Scrolled = (Option<f64>, Option<f64>);

#[derive(Clone, Debug, Default)]
pub struct Raw {
  /// It stands behind its parent.
  pub parent: Option<usize>,
  /// What tells it from all others, for as long as it is there. Some apps give the same to whatever is in the third row.
  pub id: Vec<i32>,
  pub kind: i32,
  pub name: String,
  pub value: Option<String>,
  pub value_goes_on: bool,
  pub is_unread: bool,
  pub lacks_some_inside: bool,
  pub name_in_code: String,
  pub has_own_window: bool,
  pub is_iso_date: bool,
  /// On the screen.
  pub place: Area,
  pub offers: Vec<Offer>,
  pub is_enabled: bool,
  pub is_offscreen: bool,
  pub is_password: bool,
  pub has_focus: bool,
  pub has_value: bool,
  pub is_read_only: bool,
  pub ticked: Option<i32>,
  pub open: Option<i32>,
  pub is_chosen: bool,
  pub range: Option<(f64, f64)>,
  /// `None` if the app does not tell.
  pub scrolled: Option<Scrolled>,
  /// On a Mac it stands outside of all windows. What it holds can be pressed without opening it.
  pub is_of_the_menu_bar: bool,
}

pub struct Part<'a> {
  pub handle: Handle,
  pub place: Area,
  pub raws: &'a [Raw],
  /// What an app says of this is right only while the window is on the screen.
  pub knows_what_is_offscreen: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
  /// 0 until somebody [gives](super::cards::Numbers::give) it one. Another agent gets another one.
  pub number: u32,
  /// It stays the same whatever stands near it, so no agent may be told of it.
  pub control: u32,
  pub kind: &'static str,
  pub name: String,
  pub value: Option<Rc<str>>,
  pub value_goes_on: bool,
  pub is_unread: bool,
  /// Also for what it contains without being named here, because that only arranges others.
  pub lacks_some_inside: bool,
  pub states: String,
  pub lasting_states: String,
  pub scrolled: Option<Scrolled>,
  /// From the corner of the window.
  pub place: Area,
  pub seen: Option<Area>,
  pub offers: Vec<Offer>,
  pub is_split: bool,
  pub is_password: bool,
  pub has_focus: bool,
  pub handle: Handle,
  pub has_own_window: bool,
  /// Nobody sees it in the window, and nothing there would lead to it.
  pub is_always_told: bool,
  pub parent: Option<usize>,
  /// Behind the last one inside it.
  pub end: usize,
  pub id: Vec<i32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
  /// Each stands behind what contains it, and the window itself is the first.
  pub nodes: Vec<Node>,
  pub is_minimized: bool,
  pub is_silent: bool,
  pub dialogs_before: Vec<String>,
}

#[derive(Clone, Copy)]
pub struct Origin {
  pub part: usize,
  pub raw: usize,
}

/// For what the numbers of the controls are not there yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
  id: Vec<i32>,
  name: String,
}

struct Twig {
  node: Node,
  origin: Origin,
  children: Vec<Twig>,
}

struct Twigs {
  twigs: Vec<Twig>,
  /// Besides these, so whatever contains them lacks it.
  lacks_some: bool,
}

#[derive(Clone, Copy)]
enum Lacks {
  Rest,
  Value,
}

struct Texts {
  name: String,
  value: Option<String>,
  length_if_cut: Option<String>,
}

pub struct Absent {
  pub at: usize,
  /// The nearest around it that both have.
  pub around: Option<usize>,
  /// It can stand here only because something around it was not read to its end: a box is left out once it is known that it
  /// holds a single control.
  pub is_doubtful_here: bool,
  pub is_unread_there: bool,
}

pub fn common(one: Area, other: Area) -> Option<Area> {
  let (x, y) = (one.x.max(other.x), one.y.max(other.y));
  let width = (one.x + one.width).min(other.x + other.width) - x;
  let height = (one.y + one.height).min(other.y + other.height) - y;
  (width > 0 && height > 0).then_some(Area { x, y, width, height })
}

pub fn is_in(point: Point, area: Area) -> bool {
  (area.x..area.x + area.width).contains(&point.x) && (area.y..area.y + area.height).contains(&point.y)
}

pub fn from(area: Area, corner: Point) -> Area {
  Area {
    x: area.x - corner.x,
    y: area.y - corner.y,
    ..area
  }
}

impl Node {
  pub fn as_control(&self) -> Control {
    Control {
      number: self.number,
      kind: self.kind.into(),
      name: self.name.clone(),
      value: self.value.as_deref().map(str::to_owned),
      place: self.place,
      offers: self.offers.clone(),
      is_password: self.is_password,
    }
  }

  pub(in crate::hands) fn shows_whole_value(&self) -> bool {
    !self.value_goes_on && !self.is_unread && self.value.as_ref().is_none_or(|value| value.len() <= LONGEST_VALUE)
  }

  pub fn line(&self) -> String {
    let number = self.number;
    let how = |what| match what {
      Lacks::Rest => format!(", look inside {number} for more"),
      Lacks::Value => format!(", look inside {number} for it"),
    };
    format!(
      "{number} {}{}",
      self.said(&self.states, self.texts(LONGEST_NAME, LONGEST_VALUE), how),
      self.actions()
    )
  }

  pub(super) fn actions(&self) -> &'static str {
    if self.is_password || self.states_but_for_the_focus().split(", ").next() == Some("disabled") {
      return "";
    }
    let press = self
      .offers
      .iter()
      .any(|offer| matches!(offer, Offer::Press | Offer::Tick | Offer::Open | Offer::Choose));
    match (
      self.offers.contains(&Offer::Set),
      press,
      self.offers.contains(&Offer::Scroll),
    ) {
      (true, true, true) => " [set press scroll]",
      (true, true, false) => " [set press]",
      (true, false, true) => " [set scroll]",
      (true, false, false) => " [set]",
      (false, true, true) => " [press scroll]",
      (false, true, false) => " [press]",
      (false, false, true) => " [scroll]",
      _ => "",
    }
  }

  /// Where it is cut, the usual line names the number as well.
  pub fn line_without_its_number(&self) -> String {
    self.said(&self.states, self.texts(LONGEST_NAME, LONGEST_VALUE), |_| String::new())
  }

  pub fn named(&self) -> String {
    match self.name.is_empty() {
      true => self.kind.into(),
      false => format!("{} {:?}", self.kind, cut(&self.name, LONGEST_NAME)),
    }
  }

  /// To look inside it once more shows no more of it.
  pub fn line_when_looked_inside(&self, sees: bool) -> String {
    let number = self.number;
    let how = |what| match (what, sees) {
      (Lacks::Rest, true) => format!(", for the rest scroll {number} and look with a picture"),
      (Lacks::Rest, false) => ", the rest is too long to be shown".into(),
      (Lacks::Value, true) => ", look again or with a picture".into(),
      (Lacks::Value, false) => ", look again".into(),
    };
    let texts = match self.value {
      Some(_) => self.texts(LONGEST_NAME, LONGEST_INSIDE),
      // A paragraph is the name of a text.
      None => self.texts(LONGEST_INSIDE, 0),
    };
    format!("{number} {}{}", self.said(&self.states, texts, how), self.actions())
  }

  /// All of it, but nothing that only passes, unless the line says nothing else. Where the focus is belongs to the person: it
  /// comes and goes with the window, and would make another control of each that says nothing.
  pub fn on_a_card(&self) -> String {
    let is_all_state = self.name.is_empty() && self.value.is_none() && self.lasting_states.is_empty();
    let states = match is_all_state {
      true => self.states_but_for_the_focus(),
      false => &self.lasting_states,
    };
    self.said(states, self.texts(usize::MAX, usize::MAX), |_| String::new())
  }

  pub(super) fn scroll_card(&self) -> String {
    let (right, down) = self.scrolled.unwrap_or_default();
    let states = self
      .states_but_for_the_focus()
      .split(", ")
      .take_while(|state| !state.starts_with("scrolls"));
    let states = states.collect::<Vec<_>>().join(", ");
    let said = self.said(&states, self.texts(usize::MAX, usize::MAX), |_| String::new());
    format!(
      "{said} {:?} {} {}",
      self.lasting_states,
      right.is_some(),
      down.is_some()
    )
  }

  fn texts(&self, longest_name: usize, longest_value: usize) -> Texts {
    let mut length_if_cut = (self.name.len() > longest_name).then(|| self.name.chars().count().to_string());
    let value = self.value.as_deref().map(|value| {
      let value = value.replace("\r\n", "\n").replace('\r', "\n");
      let length = value.chars().count();
      if self.value_goes_on {
        length_if_cut = Some(format!("more than {length}"));
        return format!("{} ...", beginning(&value, longest_value));
      }
      if value.len() > longest_value {
        length_if_cut = Some(length.to_string());
      }
      cut(&value, longest_value)
    });
    Texts {
      name: cut(&self.name, longest_name),
      value,
      length_if_cut,
    }
  }

  /// What comes out and what is compared before an act are both made here, so that nothing is compared of which nobody was
  /// told.
  fn said(&self, states: &str, texts: Texts, how: impl Fn(Lacks) -> String) -> String {
    let mut line = self.kind.to_owned();
    if !texts.name.is_empty() {
      line += &format!(" {:?}", texts.name);
    }
    if let Some(value) = &texts.value {
      line += &format!(" = {value:?}");
    }
    let rest = texts.length_if_cut;
    let rest = rest.map(|length| format!("{length} characters{}", how(Lacks::Rest)));
    let unread = self
      .is_unread
      .then(|| format!("its value could not be read{}", how(Lacks::Value)));
    let inside = self.lacks_some_inside.then(|| "not read to its end".into());
    let states = Some(states.to_owned()).filter(|states| !states.is_empty());
    let said: Vec<_> = [states, rest, unread, inside].into_iter().flatten().collect();
    if !said.is_empty() {
      line += &format!(" ({})", said.join(", "));
    }
    line
  }

  /// What may be missing in a button or a text does not make another row of the one that it stands in.
  pub fn hides_more(&self) -> bool {
    self.lacks_some_inside && !SAYS_ALL_ITSELF.contains(&self.kind)
  }

  /// Some apps call a field after what is in it.
  fn own_name(&self) -> &str {
    let is_its_value = self.value.as_deref().is_some_and(|value| clean(value) == self.name);
    if is_its_value { "" } else { &self.name }
  }

  /// A value that did not come in time has not changed for that.
  fn is_like(&self, other: &Self) -> bool {
    let is_known = !self.is_unread && !other.is_unread;
    let has_same_value = (&self.value, self.value_goes_on) == (&other.value, other.value_goes_on);
    let about = |node: &Self| {
      (
        node.kind,
        node.place,
        node.seen,
        node.handle,
        node.is_password,
        node.has_focus,
      )
    };
    (!is_known || has_same_value)
      && about(self) == about(other)
      && (&self.name, &self.states, &self.offers) == (&other.name, &other.states, &other.offers)
      && self.scrolled == other.scrolled
  }

  pub fn states_but_for_the_focus(&self) -> &str {
    let states = self.states.strip_prefix(FOCUSED).unwrap_or(&self.states);
    states.trim_start_matches(", ")
  }

  pub fn known(&self) -> Option<Known> {
    (!self.id.is_empty()).then(|| Known {
      id: self.id.clone(),
      name: self.name.clone(),
    })
  }

  pub fn has_id(&self, id: &[i32]) -> bool {
    self.id == id
  }

  pub fn is_same_as(&self, other: &Self) -> bool {
    (self.control, &self.name) == (other.control, &other.name)
  }

  /// Whatever it is called by now.
  pub fn is_in_place_of(&self, other: &Self) -> bool {
    let has_the_id = !self.id.is_empty() && self.id == other.id;
    self.kind == other.kind && (has_the_id || self.control == other.control)
  }
}

impl Raw {
  /// Whatever it is called by now. Windows Forms gives the same ID to a menu and to a cell of a table.
  pub fn is_in_place_of(&self, other: &Self) -> bool {
    !self.id.is_empty() && (&self.id, self.kind) == (&other.id, other.kind)
  }
}

impl Known {
  pub fn is(&self, raw: &Raw) -> bool {
    self.id == raw.id && self.name == clean(&raw.name)
  }
}

fn beginning(text: &str, longest: usize) -> &str {
  &text[..text.floor_char_boundary(longest)]
}

/// The beginning and the end, for what is typed comes at the end.
fn cut(text: &str, longest: usize) -> String {
  if text.len() <= longest {
    return text.into();
  }
  let end = END_OF_TEXT.min(longest / 2);
  let (head, tail) = (
    beginning(text, longest - end),
    text.ceil_char_boundary(text.len() - end),
  );
  format!("{head} ... {}", &text[tail..])
}

impl Tree {
  pub fn find(&self, number: u32) -> Option<usize> {
    self.nodes.iter().position(|node| node.number == number)
  }

  pub fn find_control(&self, control: u32) -> Option<usize> {
    self.nodes.iter().position(|node| node.control == control)
  }

  /// More than one where something lies over something else.
  pub fn innermost_front_first(&self, point: Point) -> Vec<usize> {
    let mut found = Vec::new();
    if !self.nodes.is_empty() && self.has_at(0, point) {
      self.add_innermost(0, point, &mut found);
    }
    found.sort_by_key(|at| self.lets_clicks_through(*at));
    found
  }

  /// In a dialog of Windows the box around a group stands beside what it seems to hold, and can lie in front of it.
  fn lets_clicks_through(&self, node: usize) -> bool {
    let has_nothing_inside = self.nodes[node].end == node + 1;
    let node = &self.nodes[node];
    node.kind == "group" && node.has_own_window && has_nothing_inside
  }

  pub fn is_in_front(&self, node: usize, point: Point) -> bool {
    let Node { seen, name, end, .. } = &self.nodes[node];
    let inside = node..*end;
    // Some pages draw the name of an empty field into it, as a text of its own.
    let is_its_label = |other: usize| {
      let other = &self.nodes[other];
      other.kind == "text" && other.name == *name && other.offers.iter().all(|offer| *offer == Offer::Set)
    };
    let mut there = self.innermost_front_first(point).into_iter();
    let front = there.find(|other| inside.contains(other) || !is_its_label(*other));
    seen.is_some_and(|seen| is_in(point, seen)) && front.is_some_and(|front| inside.contains(&front))
  }

  fn add_innermost(&self, node: usize, point: Point, found: &mut Vec<usize>) {
    let inside = self.children(node).filter(|child| self.has_at(*child, point));
    // Windows lists its windows from the front one on. What an app draws in one of them comes the other way round.
    let (windows, mut drawn): (Vec<_>, Vec<_>) = inside.partition(|child| {
      let child = &self.nodes[*child];
      child.has_own_window || child.handle != self.nodes[node].handle
    });
    drawn.reverse();
    if windows.is_empty() && drawn.is_empty() {
      found.push(node);
    }
    for child in windows.into_iter().chain(drawn) {
      self.add_innermost(child, point, found);
    }
  }

  /// Only by what is known in both. A slow app tells a little more or less each time, and has not changed for that.
  pub fn has_changed_to(&self, now: &Self) -> bool {
    let places = self.places_in(now);
    let is_other = |(node, place): (&Node, &Option<usize>)| place.is_some_and(|at| !node.is_like(&now.nodes[at]));
    let has_surely_more = |one: &Self, other: &Self| {
      let mut absent = one.absent_in(other).into_iter();
      absent.any(|absent| !absent.is_doubtful_here && !absent.is_unread_there)
    };
    self.is_minimized != now.is_minimized
      || self.dialogs_before != now.dialogs_before
      || self.nodes.iter().zip(&places).any(is_other)
      || has_surely_more(self, now)
      || has_surely_more(now, self)
  }

  pub fn places_in(&self, other: &Self) -> Vec<Option<usize>> {
    let by_control: HashMap<u32, usize> = other.nodes.iter().map(|node| node.control).zip(0..).collect();
    let places = self.nodes.iter().map(|node| by_control.get(&node.control).copied());
    let mut places: Vec<_> = places.collect();
    let found: HashSet<usize> = places.iter().flatten().copied().collect();
    let left = other.nodes.iter().enumerate();
    let left = left.filter(|(at, node)| !found.contains(at) && !node.id.is_empty());
    let mut by_id: HashMap<_, _> = left.map(|(at, node)| ((&node.id, node.kind), at)).collect();
    for (place, node) in places.iter_mut().zip(&self.nodes) {
      *place = place.or_else(|| by_id.remove(&(&node.id, node.kind)));
    }
    places
  }

  pub fn absent_in(&self, other: &Self) -> Vec<Absent> {
    let places = self.places_in(other);
    let here: HashMap<usize, usize> = places
      .iter()
      .zip(0..)
      .filter_map(|(at, own)| Some(((*at)?, own)))
      .collect();
    // What was here can stand there inside something that is new, too.
    let lacking = (0..other.nodes.len()).filter(|at| other.nodes[*at].lacks_some_inside);
    let around_what_is_unread: HashSet<usize> = lacking
      .filter_map(|at| {
        std::iter::once(at)
          .chain(other.above(at))
          .find_map(|at| here.get(&at).copied())
      })
      .collect();
    let mut absent: Vec<Absent> = Vec::new();
    let mut known: Vec<Option<usize>> = vec![None; self.nodes.len()];
    for (at, node) in self.nodes.iter().enumerate() {
      if places[at].is_some() {
        continue;
      }
      let above = node.parent.and_then(|parent| known[parent]).map(|above| &absent[above]);
      let around = above.map_or(node.parent, |above| above.around);
      let is_doubtful_around = above.map_or_else(
        || around.is_some_and(|around| self.nodes[around].lacks_some_inside),
        |above| above.is_doubtful_here,
      );
      known[at] = Some(absent.len());
      absent.push(Absent {
        at,
        around,
        is_doubtful_here: node.lacks_some_inside || is_doubtful_around,
        is_unread_there: around.is_some_and(|around| around_what_is_unread.contains(&around)),
      });
    }
    absent
  }

  pub fn is_whole(&self) -> bool {
    !self.nodes.iter().any(|node| node.lacks_some_inside)
  }

  pub fn tells(&self, inside: Option<usize>) -> Tells {
    let has_all = match inside {
      Some(node) => self.has_all_inside(node),
      None => self.is_whole() && !self.nodes.iter().any(|node| node.is_unread),
    };
    match has_all {
      false => Tells::Part,
      true if self.is_silent => Tells::Nothing,
      true => Tells::All,
    }
  }

  pub fn has_all_inside(&self, node: usize) -> bool {
    let nodes = &self.nodes[node..self.nodes[node].end];
    !nodes.iter().any(|node| node.lacks_some_inside || node.is_unread)
  }

  /// Also if only something inside it is there: what is under a branch of a tree does not lie within its line.
  fn has_at(&self, node: usize, point: Point) -> bool {
    let nodes = &self.nodes[node..self.nodes[node].end];
    nodes
      .iter()
      .any(|node| node.seen.is_some_and(|seen| is_in(point, seen)))
  }

  pub fn children(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
    let end = self.nodes.get(node).map_or(0, |node| node.end);
    let first = (node + 1 < end).then_some(node + 1);
    std::iter::successors(first, move |child| {
      let next = self.nodes[*child].end;
      (next < end).then_some(next)
    })
  }

  pub fn above(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(self.nodes[node].parent, |parent| self.nodes[*parent].parent)
  }
}

pub fn grow(window_and_popups: &[Part], is_minimized: bool, controls: &mut Controls) -> (Tree, Vec<Origin>) {
  let parts = window_and_popups;
  let corner = parts.first().map_or(Point::default(), |window| Point {
    x: window.place.x,
    y: window.place.y,
  });
  let mut elsewhere = HashSet::new();
  let mut twigs = Vec::new();
  for (at, part) in parts.iter().enumerate() {
    let mut children = vec![Vec::new(); part.raws.len()];
    for (index, raw) in part.raws.iter().enumerate() {
      if let Some(parent) = raw.parent {
        children[parent].push(index);
      }
    }
    let mut growing = Growing {
      part: at,
      parts,
      children,
      corner,
      is_minimized,
      elsewhere: &elsewhere,
    };
    if !part.raws.is_empty() {
      let all_of_it = Clip {
        place: part.place,
        handle: part.handle,
        is_scrolled: false,
      };
      twigs.push(growing.twigs(0, None, all_of_it, 0).twigs);
    }
    elsewhere.extend(part.raws.iter().map(|raw| (&*raw.id, raw.kind, &*raw.name)));
  }
  let mut twigs = twigs.into_iter().flatten();
  let mut nodes = Vec::new();
  let mut origins = Vec::new();
  if let Some(mut window) = twigs.next() {
    // What was in front of the window is read behind it, and yet it is what the person sees first.
    window.children.splice(0..0, twigs);
    flatten(window, None, &mut nodes, &mut origins);
  }
  controls.tell_apart(&mut nodes);
  let is_the_apps = |origin: &Origin| {
    let raws = &parts[origin.part].raws;
    if raws[origin.raw].is_of_the_menu_bar {
      return false;
    }
    let parent = raws[origin.raw]
      .parent
      .map(|parent| UIA_CONTROLTYPE_ID(raws[parent].kind));
    parent != Some(UIA_TitleBarControlTypeId)
  };
  let tree = Tree {
    is_silent: !origins.iter().skip(1).any(is_the_apps),
    nodes,
    is_minimized,
    dialogs_before: Vec::new(),
  };
  (tree, origins)
}

fn flatten(twig: Twig, parent: Option<usize>, nodes: &mut Vec<Node>, origins: &mut Vec<Origin>) {
  let at = nodes.len();
  nodes.push(Node { parent, ..twig.node });
  origins.push(twig.origin);
  for child in twig.children {
    flatten(child, Some(at), nodes, origins);
  }
  nodes[at].end = nodes.len();
}

#[derive(Clone, Copy)]
struct Clip {
  place: Area,
  handle: Handle,
  is_scrolled: bool,
}

struct Growing<'a> {
  part: usize,
  parts: &'a [Part<'a>],
  children: Vec<Vec<usize>>,
  corner: Point,
  is_minimized: bool,
  elsewhere: &'a HashSet<(&'a [i32], i32, &'a str)>,
}

impl Growing<'_> {
  /// More than one if this only arranges what it contains.
  fn twigs(&mut self, at: usize, parent: Option<&Node>, clip: Clip, depth: usize) -> Twigs {
    let parts = self.parts;
    let part = &parts[self.part];
    let raw = &part.raws[at];
    // An open list stands in the window that it belongs to and in its own.
    let is_there_already = !raw.id.is_empty() && self.elsewhere.contains(&(&*raw.id, raw.kind, &*raw.name));
    let is_too_deep = depth > DEEPEST;
    if is_too_deep || is_left_out(raw, parent) || is_there_already {
      return Twigs {
        twigs: Vec::new(),
        lacks_some: is_too_deep,
      };
    }
    let seen = self.seen(raw, clip, part.knows_what_is_offscreen && raw.is_offscreen);
    let mut node = self.node(
      raw,
      seen.unwrap_or(Clip {
        place: Area::default(),
        ..clip
      }),
      parent,
    );
    let is_first = depth == 0;
    let only_arranges = !is_first && only_arranges(raw, &node, parent);
    let clip = match raw.offers.contains(&Offer::Scroll) {
      true => Clip {
        is_scrolled: true,
        ..seen.unwrap_or(Clip {
          place: Area::default(),
          ..clip
        })
      },
      false => seen.map_or(clip, |seen| Clip {
        handle: seen.handle,
        ..clip
      }),
    };
    let inside = match raw.is_password {
      // Some draw the word letter by letter, as texts inside the field.
      true => Vec::new(),
      false => std::mem::take(&mut self.children[at]),
    };
    let parent = if only_arranges { parent } else { Some(&node) };
    let mut held = Twigs {
      twigs: Vec::new(),
      lacks_some: raw.lacks_some_inside,
    };
    for child in inside {
      let Twigs { twigs, lacks_some } = self.twigs(child, parent, clip, depth + 1);
      held.twigs.extend(twigs);
      held.lacks_some |= lacks_some;
    }
    if !only_arranges {
      leave_out_what_the_name_says(&node, &mut held);
    }
    leave_out_labels(&mut held);
    if only_arranges || !is_first && is_wrapped_around_one(&node, &held.twigs) {
      return held;
    }
    node.lacks_some_inside = held.lacks_some;
    let origin = Origin {
      part: self.part,
      raw: at,
    };
    Twigs {
      twigs: vec![Twig {
        node,
        origin,
        children: held.twigs,
      }],
      lacks_some: false,
    }
  }

  /// What a menu or a list shows can stand in the window that it belongs to, and is drawn in its own. Windows Forms says then
  /// that it is off the screen.
  fn seen(&self, raw: &Raw, clip: Clip, is_offscreen: bool) -> Option<Clip> {
    let own = || {
      let seen = common(raw.place, clip.place).filter(|_| !is_offscreen);
      seen.map(|place| Clip { place, ..clip })
    };
    let dropped = || {
      let mut others = self
        .parts
        .iter()
        .skip(1)
        .filter(|_| self.part == 0 && !clip.is_scrolled);
      others.find_map(|other| {
        let handle = other.handle;
        let seen = common(raw.place, other.place).filter(|seen| !is_offscreen || *seen == raw.place);
        seen.map(|place| Clip { place, handle, ..clip })
      })
    };
    match DROP_DOWN.contains(&UIA_CONTROLTYPE_ID(raw.kind)) {
      true => dropped().or_else(own),
      false if is_offscreen => None,
      false => own().or_else(dropped),
    }
  }

  fn node(&self, raw: &Raw, seen: Clip, parent: Option<&Node>) -> Node {
    let kind = if raw.is_iso_date {
      "date"
    } else {
      in_a_table(kind(raw.kind), parent)
    };
    let name = clean(&raw.name);
    let is_field = ["field", "combobox", "document", "spinner", "date"].contains(&kind);
    let value = raw.value.as_deref().filter(|_| !raw.is_password);
    let value = value.filter(|value| is_field || !value.is_empty() && clean(value) != name);
    let place = from(raw.place, self.corner);
    let states = states_and_whether_they_last(raw, kind, &name);
    let lasting = states.iter().filter(|(_, lasts)| *lasts).map(|(state, _)| &**state);
    Node {
      number: 0,
      control: 0,
      kind,
      value: value.map(Rc::from),
      value_goes_on: raw.value_goes_on,
      is_unread: raw.is_unread,
      lacks_some_inside: false,
      states: states.iter().map(|(state, _)| &**state).collect::<Vec<_>>().join(", "),
      lasting_states: lasting.collect::<Vec<_>>().join(", "),
      scrolled: raw.scrolled,
      name,
      place,
      seen: match self.is_minimized {
        true => Some(place),
        false => (seen.place != Area::default()).then(|| from(seen.place, self.corner)),
      },
      offers: raw.offers.clone(),
      is_split: is_split(raw),
      is_password: raw.is_password,
      has_focus: raw.has_focus,
      handle: seen.handle,
      has_own_window: raw.has_own_window,
      is_always_told: raw.is_of_the_menu_bar && parent.is_some_and(|parent| parent.kind != "menu item"),
      parent: None,
      end: 0,
      id: raw.id.clone(),
    }
  }
}

fn is_left_out(raw: &Raw, parent: Option<&Node>) -> bool {
  let kind = UIA_CONTROLTYPE_ID(raw.kind);
  let scrolls = parent.is_some_and(|parent| parent.offers.contains(&Offer::Scroll));
  let is_in_a_bar = parent.is_some_and(|parent| [SCROLL_BAR, SLIDER].contains(&parent.kind));
  kind == UIA_ThumbControlTypeId
    || kind == UIA_SeparatorControlTypeId
    || kind == UIA_ScrollBarControlTypeId && scrolls
    || is_in_a_bar
    // The one behind the icon in the title bar. That of the app has another name in the code.
    || kind == UIA_MenuBarControlTypeId && raw.name_in_code == "SystemMenuBar"
}

const DROP_DOWN: [UIA_CONTROLTYPE_ID; 5] = [
  UIA_MenuControlTypeId,
  UIA_MenuItemControlTypeId,
  UIA_ListControlTypeId,
  UIA_ListItemControlTypeId,
  UIA_ToolTipControlTypeId,
];
const SCROLL_BAR: &str = "scroll bar";
const SLIDER: &str = "slider";
const KINDS: [(UIA_CONTROLTYPE_ID, &str); 36] = [
  (UIA_ButtonControlTypeId, "button"),
  (UIA_SplitButtonControlTypeId, "button"),
  (UIA_CalendarControlTypeId, "calendar"),
  (UIA_CheckBoxControlTypeId, "checkbox"),
  (UIA_ComboBoxControlTypeId, "combobox"),
  (UIA_EditControlTypeId, "field"),
  (UIA_HyperlinkControlTypeId, "link"),
  (UIA_ImageControlTypeId, "image"),
  (UIA_ListItemControlTypeId, "list item"),
  (UIA_ListControlTypeId, "list"),
  (UIA_MenuControlTypeId, "menu"),
  (UIA_MenuBarControlTypeId, "menu bar"),
  (UIA_MenuItemControlTypeId, "menu item"),
  (UIA_ProgressBarControlTypeId, "progress bar"),
  (UIA_RadioButtonControlTypeId, "radio button"),
  (UIA_ScrollBarControlTypeId, SCROLL_BAR),
  (UIA_SliderControlTypeId, SLIDER),
  (UIA_SpinnerControlTypeId, "spinner"),
  (UIA_StatusBarControlTypeId, "status bar"),
  (UIA_TabControlTypeId, "tabs"),
  (UIA_TabItemControlTypeId, "tab"),
  (UIA_TextControlTypeId, "text"),
  (UIA_ToolBarControlTypeId, "toolbar"),
  (UIA_AppBarControlTypeId, "toolbar"),
  (UIA_ToolTipControlTypeId, "tooltip"),
  (UIA_TreeControlTypeId, "tree"),
  (UIA_TreeItemControlTypeId, "tree item"),
  (UIA_GroupControlTypeId, "group"),
  (UIA_DataGridControlTypeId, "table"),
  (UIA_TableControlTypeId, "table"),
  (UIA_DataItemControlTypeId, "row"),
  (UIA_DocumentControlTypeId, "document"),
  (UIA_WindowControlTypeId, "window"),
  (UIA_PaneControlTypeId, "pane"),
  (UIA_HeaderControlTypeId, "header"),
  (UIA_HeaderItemControlTypeId, "column header"),
];
const FOCUSED: &str = "focused";
const ROWS: [&str; 3] = ["row", "list item", "tree item"];
const HAS_A_LABEL: [&str; 13] = [
  "field",
  "combobox",
  "spinner",
  "slider",
  "checkbox",
  "calendar",
  "progress bar",
  "document",
  "list",
  "table",
  "tree",
  "tabs",
  "group",
];
const SAYS_ALL_ITSELF: [&str; 13] = [
  "button",
  "checkbox",
  "radio button",
  "link",
  "image",
  "text",
  "field",
  "slider",
  SCROLL_BAR,
  "progress bar",
  "spinner",
  "column header",
  "tooltip",
];
pub const HOLDS_OTHERS: [&str; 13] = [
  "window",
  "pane",
  "group",
  "custom",
  "document",
  "list",
  "tree",
  "table",
  "toolbar",
  "status bar",
  "tabs",
  "menu",
  "grid",
];

fn only_arranges(raw: &Raw, node: &Node, parent: Option<&Node>) -> bool {
  let kind = UIA_CONTROLTYPE_ID(raw.kind);
  if [
    UIA_TitleBarControlTypeId,
    UIA_MenuBarControlTypeId,
    UIA_HeaderControlTypeId,
  ]
  .contains(&kind)
  {
    return true;
  }
  let is_plain = [
    UIA_PaneControlTypeId,
    UIA_GroupControlTypeId,
    UIA_CustomControlTypeId,
    UIA_ImageControlTypeId,
    UIA_TextControlTypeId,
    UIA_ToolBarControlTypeId,
    UIA_StatusBarControlTypeId,
  ]
  .contains(&kind);
  // Windows Forms lets the value of everything be set.
  let does_nothing = node.offers.iter().all(|offer| *offer == Offer::Set) && node.value.is_none();
  if is_plain && does_nothing && node.name.is_empty() {
    return true;
  }
  let says_it_again = parent.is_some_and(|parent| parent.name == node.name);
  is_plain && does_nothing && says_it_again && kind != UIA_TextControlTypeId
}

pub fn is_row(node: &Node) -> bool {
  ROWS.contains(&node.kind)
}

/// In `Order 1` a quantity of 1 is not said by the name. So each word of it stands for one text only, and in a row, which holds
/// values, the texts have to be the whole name together.
fn leave_out_what_the_name_says(node: &Node, held: &mut Twigs) {
  let children = &mut held.twigs;
  let words = words(&node.name);
  if node.name.is_empty() || node.kind == "document" {
    return;
  }
  let only_says = |node: &Node| {
    ["text", "image"].contains(&node.kind)
      && !node.name.is_empty()
      && node.value.is_none()
      && node.offers.iter().all(|offer| *offer == Offer::Set)
  };
  let mut texts: Vec<_> = (0..children.len())
    .filter(|at| only_says(&children[*at].node))
    .collect();
  texts.sort_by_key(|at| Reverse(children[*at].node.name.len()));
  let mut is_said = vec![false; words.len()];
  let mut said_again = Vec::new();
  for at in texts {
    let text = self::words(&children[at].node.name);
    let is_there = |start: &usize| {
      let run = *start..*start + text.len();
      words[run.clone()] == text && !is_said[run].contains(&true)
    };
    let mut starts = 0..(words.len() + 1).saturating_sub(text.len());
    if let Some(start) = starts.find(is_there) {
      is_said[start..start + text.len()].fill(true);
      said_again.push(at);
    }
  }
  let is_the_whole_name = !is_said.contains(&false);
  let is_enough = match node.kind {
    kind if HOLDS_OTHERS.contains(&kind) => is_the_whole_name && said_again.len() == 1,
    "cell" => is_the_whole_name,
    _ => is_the_whole_name || !is_row(node),
  };
  if !is_enough {
    return;
  }
  said_again.sort_unstable();
  for at in said_again.into_iter().rev() {
    let text = children.remove(at);
    held.lacks_some |= text.node.lacks_some_inside;
    children.splice(at..at, text.children);
  }
}

/// Without the signs between them, unless there is nothing else: `Ada, online` and `+`.
fn words(name: &str) -> Vec<&str> {
  let words = name.split(' ').filter(|word| word.contains(char::is_alphanumeric));
  let words: Vec<_> = words.map(|word| word.trim_end_matches([',', '.', ':', ';'])).collect();
  if words.is_empty() { vec![name] } else { words }
}

fn is_wrapped_around_one(node: &Node, children: &[Twig]) -> bool {
  let is_wrapper = ["row", "cell", "custom", "group", "pane"].contains(&node.kind);
  let does_nothing = node.offers.is_empty() && node.value.is_none();
  let says_the_same =
    |one: &Node| one.name == node.name || one.name.is_empty() && one.value.as_deref() == Some(&node.name);
  is_wrapper && does_nothing && matches!(children, [one] if says_the_same(&one.node))
}

/// A field is called like the text in front of it.
fn leave_out_labels(held: &mut Twigs) {
  let children = &mut held.twigs;
  for at in (1..children.len()).rev() {
    let (label, next) = (&children[at - 1], &children[at]);
    let is_label = label.node.kind == "text" && label.node.offers.is_empty() && label.children.is_empty();
    if is_label && HAS_A_LABEL.contains(&next.node.kind) && label.node.name == next.node.name {
      held.lacks_some |= children.remove(at - 1).node.lacks_some_inside;
    }
  }
}

fn kind(kind: i32) -> &'static str {
  let known = KINDS.iter().find(|(known, _)| known.0 == kind);
  known.map_or("custom", |(_, name)| name)
}

pub fn begins_with_a_kind(text: &str) -> bool {
  let mut kinds = KINDS.iter().map(|(_, kind)| *kind).chain(["custom", "cell", "date"]);
  kinds.any(|kind| {
    text
      .strip_prefix(kind)
      .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
  })
}

/// Windows Forms calls one a button that can be pressed and opened.
fn is_split(raw: &Raw) -> bool {
  let can = |offer| raw.offers.contains(&offer);
  raw.kind == UIA_SplitButtonControlTypeId.0 || can(Offer::Press) && can(Offer::Open)
}

/// What Windows calls an item of data is a row in one app and a cell in another.
fn in_a_table(kind: &'static str, parent: Option<&Node>) -> &'static str {
  match (kind, parent.map(|parent| parent.kind)) {
    ("custom", Some("table")) => "row",
    ("custom" | "row", Some("row")) => "cell",
    _ => kind,
  }
}

fn states_and_whether_they_last(raw: &Raw, kind: &str, name: &str) -> Vec<(String, bool)> {
  let mut states = Vec::new();
  let mut say = |is_so: bool, state: &str, lasts: bool| {
    if is_so {
      states.push((state.to_owned(), lasts));
    }
  };
  let (passes, lasts) = (false, true);
  say(raw.has_focus, FOCUSED, passes);
  say(!raw.is_enabled, "disabled", passes);
  say(raw.is_password, "password", lasts);
  if let Some(ticked) = raw.ticked.map(ToggleState) {
    let (yes, no) = if kind == "button" {
      ("on", "off")
    } else {
      ("ticked", "not ticked")
    };
    say(ticked == ToggleState_On, yes, passes);
    say(ticked == ToggleState_Off, no, passes);
    say(ticked == ToggleState_Indeterminate, "partly ticked", passes);
  }
  say(raw.is_chosen, "chosen", passes);
  if let Some(open) = raw.open.map(ExpandCollapseState) {
    // That one opens is what everybody expects of an item of a menu.
    let is_closed = open == ExpandCollapseState_Collapsed;
    say(!is_closed, "open", passes);
    say(is_closed && kind != "menu item", "closed", passes);
  }
  say(
    raw.is_read_only && kind == "field" && !raw.is_password,
    "read-only",
    lasts,
  );
  if let Some((least, most)) = raw.range {
    say(true, &format!("from {least} to {most}"), lasts);
  }
  let (right, down) = raw.scrolled.unwrap_or_default();
  if let Some(down) = down {
    say(true, &format!("scrolls, at {down:.0} %"), passes);
  }
  if let Some(right) = right {
    say(true, &format!("scrolls sideways, at {right:.0} %"), passes);
  }
  let is_only_counted = raw.name_in_code.chars().all(|letter| letter.is_ascii_digit());
  if name.is_empty() && !is_only_counted && !raw.offers.is_empty() {
    let id = cut(&clean(&raw.name_in_code), LONGEST_NAME / 2);
    say(true, &format!("id {id:?}"), lasts);
  }
  states
}

/// Fonts of icons use letters that stand for nothing elsewhere, and some apps put signs without width into their names.
fn clean(text: &str) -> String {
  let is_seen = |letter: &char| {
    let hidden = [
      '\u{200b}'..='\u{200f}',
      '\u{202a}'..='\u{202e}',
      '\u{2060}'..='\u{206f}',
      '\u{e000}'..='\u{f8ff}',
    ];
    letter.is_whitespace()
      || !letter.is_control()
        && !hidden.iter().any(|range| range.contains(letter))
        && !['\u{feff}', '\u{fffc}'].contains(letter)
  };
  let text: String = text.chars().filter(is_seen).collect();
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
pub struct Controls {
  last: u32,
  of: HashMap<Key, u32>,
}

type Key = (Vec<i32>, &'static str, String);

impl Controls {
  /// To the same ID, kind and name always the same. Whatever has something else by now is another one.
  fn tell_apart(&mut self, nodes: &mut [Node]) {
    let mut times: HashMap<Key, usize> = HashMap::new();
    let mut children = vec![0; nodes.len()];
    for node in &*nodes {
      *times.entry(key(node)).or_default() += 1;
      if let Some(parent) = node.parent {
        children[parent] += 1;
      }
    }
    if self.of.len() > MOST_TOLD_APART {
      self.of.retain(|key, _| times.contains_key(key));
    }
    let mut given = vec![0; nodes.len()];
    for at in 0..nodes.len() {
      let (mut key, parent) = (key(&nodes[at]), nodes[at].parent);
      let place = parent.map(|parent| {
        given[parent] += 1;
        [nodes[parent].control as i32, given[parent], children[parent]]
      });
      // Then only its place tells it from others, as long as they are as many. No ID of Windows begins like this.
      if key.0.is_empty() || times[&key] > 1 {
        key.0 = [&[-1][..], &place.unwrap_or_default()].concat();
      }
      let last = &mut self.last;
      nodes[at].control = *self.of.entry(key).or_insert_with(|| {
        *last += 1;
        *last
      });
    }
  }
}

fn key(node: &Node) -> Key {
  (node.id.clone(), node.kind, node.own_name().to_owned())
}

#[cfg(test)]
pub mod tests {
  use super::*;

  pub const WINDOW: Area = Area {
    x: 1000,
    y: 500,
    width: 400,
    height: 1000,
  };

  pub fn raws(lines: &[(&str, UIA_CONTROLTYPE_ID, &str)]) -> Vec<Raw> {
    let mut above: Vec<usize> = Vec::new();
    let mut raws = Vec::new();
    for (at, (depth, kind, name)) in lines.iter().enumerate() {
      above.truncate(depth.len());
      let place = Area {
        x: WINDOW.x,
        y: WINDOW.y + 20 * at as i32,
        width: 100,
        height: 20,
      };
      raws.push(Raw {
        parent: above.last().copied(),
        id: vec![at as i32],
        kind: kind.0,
        name: (*name).into(),
        place: if at == 0 { WINDOW } else { place },
        is_enabled: true,
        ..Raw::default()
      });
      above.push(at);
    }
    raws
  }

  pub fn tree(raws: Vec<Raw>, controls: &mut Controls) -> Tree {
    let part = Part {
      handle: Handle(1),
      place: WINDOW,
      raws: &raws,
      knows_what_is_offscreen: true,
    };
    let mut tree = grow(&[part], false, controls).0;
    for node in &mut tree.nodes {
      node.number = node.control;
    }
    tree
  }

  fn lines(tree: &Tree) -> Vec<String> {
    let deep = |at| "  ".repeat(tree.above(at).count());
    let lines = tree.nodes.iter().enumerate();
    lines.map(|(at, node)| deep(at) + &node.line()).collect()
  }

  #[test]
  fn look_leaves_out_what_only_arranges_others() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_PaneControlTypeId, ""),
      ("  ", UIA_GroupControlTypeId, ""),
      ("   ", UIA_TextControlTypeId, "Name"),
      ("   ", UIA_EditControlTypeId, "Name"),
      ("   ", UIA_ButtonControlTypeId, "Save"),
      ("    ", UIA_ImageControlTypeId, ""),
      ("    ", UIA_TextControlTypeId, "Save"),
      (" ", UIA_GroupControlTypeId, "Options"),
      ("  ", UIA_CheckBoxControlTypeId, "Large"),
      (" ", UIA_ScrollBarControlTypeId, "Vertical"),
      ("  ", UIA_ThumbControlTypeId, "Position"),
    ]);
    raws[4].value = Some("old".into());
    raws[4].offers = vec![Offer::Set];
    raws[5].offers = vec![Offer::Press];
    raws[9].offers = vec![Offer::Tick, Offer::Choose];
    assert_eq!(
      lines(&tree(raws, &mut Controls::default())),
      [
        "1 window \"Notes\"",
        "  2 field \"Name\" = \"old\" [set]",
        "  3 button \"Save\" [press]",
        "  4 group \"Options\"",
        "    5 checkbox \"Large\" [press]",
        "  6 scroll bar \"Vertical\"",
      ]
    );
  }

  #[test]
  fn look_shows_nothing_of_what_is_in_a_field_for_a_password() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_EditControlTypeId, "Word"),
      ("  ", UIA_TextControlTypeId, "secret"),
    ]);
    raws[1].is_password = true;
    raws[1].offers = vec![Offer::Set];
    raws[1].value = Some("secret".into());
    let tree = tree(raws, &mut Controls::default());
    assert_eq!(lines(&tree), ["1 window \"Notes\"", "  2 field \"Word\" (password)"]);
    assert!(!format!("{tree:?} {:?}", tree.nodes[1].as_control()).contains("secret"));
  }

  fn list(names: &[&str]) -> Vec<Raw> {
    let mut all = vec![
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_ListControlTypeId, "Rows"),
    ];
    all.extend(names.iter().map(|name| ("  ", UIA_ListItemControlTypeId, *name)));
    raws(&all)
  }

  fn numbered(tree: &Tree) -> Vec<(u32, &str)> {
    tree.nodes.iter().map(|node| (node.number, &*node.name)).collect()
  }

  #[test]
  fn look_takes_what_has_another_id_kind_or_name_for_another_control() {
    let mut controls = Controls::default();
    let before = tree(list(&["a", "b", "c"]), &mut controls);
    assert_eq!(
      numbered(&before),
      [(1, "Notes"), (2, "Rows"), (3, "a"), (4, "b"), (5, "c")]
    );
    // In this list an ID only says which row it is, so all below another one have another ID once that is gone.
    let without = tree(list(&["a", "c"]), &mut controls);
    assert_eq!(numbered(&without)[2..], [(3, "a"), (6, "c")]);
    let places = before.places_in(&without);
    assert_eq!(places, [Some(0), Some(1), Some(2), Some(3), None]);
    let again = tree(list(&["a", "b", "d"]), &mut controls);
    assert_eq!(numbered(&again)[2..], [(3, "a"), (4, "b"), (7, "d")]);
    let mut other = list(&["a"]);
    other[2].kind = UIA_ButtonControlTypeId.0;
    assert_eq!(numbered(&tree(other, &mut controls))[2..], [(8, "a")]);
  }

  #[test]
  fn look_goes_by_the_place_of_what_no_id_tells_from_others_as_long_as_they_are_as_many() {
    for id in [vec![], vec![7]] {
      let mut controls = Controls::default();
      let mut rows = |count| {
        let mut raws = list(&vec!["Delete"; count]);
        for raw in &mut raws[2..] {
          raw.id = id.clone();
        }
        tree(raws, &mut controls).nodes[2..]
          .iter()
          .map(|node| node.number)
          .collect::<Vec<_>>()
      };
      assert_eq!([rows(3), rows(3)], [[3, 4, 5]; 2]);
      assert!(rows(2).iter().all(|number| *number > 5));
    }
  }

  #[test]
  fn look_takes_a_field_for_the_same_that_is_called_after_what_is_in_it() {
    let mut controls = Controls::default();
    let mut field = |value: &str| {
      let mut raws = raws(&[
        ("", UIA_WindowControlTypeId, "Notes"),
        (" ", UIA_EditControlTypeId, value),
      ]);
      raws[1].value = Some(value.into());
      tree(raws, &mut controls).nodes[1].number
    };
    assert_eq!(["", "Ada", "Ada Lovelace", ""].map(&mut field), [2; 4]);
  }

  #[test]
  fn look_knows_what_is_out_of_sight() {
    let mut raws = list(&["a", "b", "c"]);
    raws[1].offers = vec![Offer::Scroll];
    raws[1].place.height = 60;
    raws[4].place.y = raws[1].place.y + 60;
    let mut controls = Controls::default();
    let first = tree(raws.clone(), &mut controls);
    let seen = |tree: &Tree| tree.nodes.iter().map(|node| node.seen.is_some()).collect::<Vec<_>>();
    assert_eq!(seen(&first), [true, true, true, true, false]);
    raws[2].is_offscreen = true;
    assert_eq!(seen(&tree(raws, &mut controls)), [true, true, false, true, false]);
  }

  fn with_a_popup(main: &[Raw], (place, popup): (Area, &[Raw])) -> Tree {
    let part = |handle, place, raws| Part {
      handle: Handle(handle),
      place,
      raws,
      knows_what_is_offscreen: true,
    };
    let parts = [part(1, WINDOW, main), part(2, place, popup)];
    grow(&parts, false, &mut Controls::default()).0
  }

  #[test]
  fn look_finds_an_open_menu_in_its_own_window() {
    let main = raws(&[
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_MenuItemControlTypeId, "File"),
      ("  ", UIA_MenuItemControlTypeId, "Open"),
    ]);
    let mut menu = raws(&[
      ("", UIA_MenuControlTypeId, "File"),
      (" ", UIA_MenuItemControlTypeId, "Open"),
    ]);
    let place = Area {
      x: WINDOW.x + 500,
      ..WINDOW
    };
    menu[0].place = place;
    menu[1].id = main[2].id.clone();
    menu[1].place.x = place.x;
    let mut main = main;
    main[2].place = menu[1].place;
    let tree = with_a_popup(&main, (place, &menu));
    let open: Vec<_> = tree.nodes.iter().filter(|node| node.name == "Open").collect();
    assert_eq!(open.len(), 1, "{:?}", lines(&tree));
    assert_eq!(open[0].handle, Handle(2));
    assert!(open[0].seen.is_some());
  }

  #[test]
  fn look_leaves_out_only_what_the_name_says() {
    let inside = |kind, name: &str, texts: &[&str]| -> Vec<String> {
      let mut all = vec![("", UIA_WindowControlTypeId, "Shop"), (" ", kind, name)];
      all.extend(texts.iter().map(|text| ("  ", UIA_TextControlTypeId, *text)));
      let tree = tree(raws(&all), &mut Controls::default());
      tree.nodes[2..].iter().map(|node| node.name.clone()).collect()
    };
    let item = |name: &str, texts: &[&str]| inside(UIA_ListItemControlTypeId, name, texts);
    let button = |name: &str, texts: &[&str]| inside(UIA_ButtonControlTypeId, name, texts);
    assert_eq!(item("Order 10", &["1"]), ["1"]);
    assert_eq!(item("Order 1", &["Order 1", "1"]), ["1"]);
    assert_eq!(item("Order 1", &["1", "Order 1"]), ["1"]);
    assert_eq!(item("3", &["3", "3"]), ["3"]);
    assert_eq!(item("Order 10", &["10"]), ["10"]);
    assert_eq!(item("Invoice 2024", &["Invoice 2024", "2"]), ["2"]);
    assert_eq!(item("Ada Lovelace, 3 unread", &["Ada Lovelace", "3 unread"]), [""; 0]);
    assert_eq!(button("Page 12", &["Page 12", "1"]), ["1"]);
    assert_eq!(button("Page 12", &["1"]), ["1"]);
    assert_eq!(button("Send message", &["Send"]), [""; 0]);
    assert_eq!(button("+", &["+"]), [""; 0]);
    assert_eq!(button("Add", &["+"]), ["+"]);
    assert_eq!(inside(UIA_GroupControlTypeId, "Ada 5", &["Ada", "5"]), ["Ada", "5"]);
    assert_eq!(inside(UIA_GroupControlTypeId, "Options", &["Options"]), [""; 0]);
  }

  #[test]
  fn look_takes_a_text_for_a_label_only_where_something_has_one() {
    let raws = raws(&[
      ("", UIA_WindowControlTypeId, "Shop"),
      (" ", UIA_TextControlTypeId, "1"),
      (" ", UIA_ButtonControlTypeId, "1"),
      (" ", UIA_TextControlTypeId, "Pieces"),
      (" ", UIA_SliderControlTypeId, "Pieces"),
    ]);
    let tree = tree(raws, &mut Controls::default());
    let kinds: Vec<_> = tree.nodes.iter().map(|node| node.kind).collect();
    assert_eq!(kinds, ["window", "text", "button", "slider"]);
  }

  #[test]
  fn look_finds_all_that_lies_in_a_place() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Shop"),
      (" ", UIA_ButtonControlTypeId, "Next"),
      (" ", UIA_GroupControlTypeId, "Question"),
      ("  ", UIA_ButtonControlTypeId, "Delete"),
    ]);
    let place = raws[1].place;
    for raw in &mut raws[2..] {
      raw.place = place;
    }
    let middle = Point {
      x: place.x - WINDOW.x + 5,
      y: place.y - WINDOW.y + 5,
    };
    let there = |raws: &[Raw], point| -> Vec<String> {
      let tree = tree(raws.to_vec(), &mut Controls::default());
      let there = tree.innermost_front_first(point).into_iter();
      there.map(|at| tree.nodes[at].name.clone()).collect()
    };
    // An app draws what comes later over what was there.
    assert_eq!(there(&raws, middle), ["Delete", "Next"]);
    assert_eq!(there(&raws[..2], middle), ["Next"]);
    assert_eq!(there(&raws, Point { x: 300, y: 900 }), ["Shop"]);
    assert_eq!(there(&raws, Point { x: 3000, y: 900 }), [""; 0]);
    // Of windows, the front one comes first.
    for raw in &mut raws[1..] {
      raw.has_own_window = true;
    }
    assert_eq!(there(&raws, middle), ["Next", "Delete"]);
  }

  #[test]
  fn look_finds_what_lies_in_front_in_a_menu() {
    let main = raws(&[("", UIA_WindowControlTypeId, "Shop")]);
    let mut popup = raws(&[
      ("", UIA_WindowControlTypeId, "More"),
      (" ", UIA_ImageControlTypeId, "Sky"),
      (" ", UIA_ButtonControlTypeId, "Buy"),
    ]);
    popup[2].place = popup[1].place;
    for (at, raw) in popup.iter_mut().enumerate() {
      raw.id = vec![100 + at as i32];
    }
    let tree = with_a_popup(&main, (WINDOW, &popup));
    let first = |tree: &Tree| {
      let there = tree.innermost_front_first(Point { x: 5, y: 25 });
      tree.nodes[there[0]].name.clone()
    };
    assert_eq!(first(&tree), "Buy");
    for raw in &mut popup[1..] {
      raw.has_own_window = true;
    }
    assert_eq!(first(&with_a_popup(&main, (WINDOW, &popup))), "Sky");
  }

  #[test]
  fn look_finds_what_a_box_of_windows_lies_before() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Print"),
      (" ", UIA_GroupControlTypeId, "Options"),
      (" ", UIA_RadioButtonControlTypeId, "All"),
      (" ", UIA_EditControlTypeId, "Pages"),
    ]);
    raws[1].place.height = 60;
    raws[1].place.width = 200;
    for raw in &mut raws[1..] {
      raw.has_own_window = true;
    }
    let of = |raws: &[Raw]| tree(raws.to_vec(), &mut Controls::default());
    let first = |tree: &Tree, x, y| {
      let there = tree.innermost_front_first(Point { x, y });
      tree.nodes[there[0]].name.clone()
    };
    let window = of(&raws);
    assert_eq!([first(&window, 5, 45), first(&window, 5, 65)], ["All", "Pages"]);
    assert_eq!(first(&window, 150, 45), "Options");
    assert!(window.is_in_front(2, Point { x: 5, y: 45 }) && !window.is_in_front(1, Point { x: 5, y: 45 }));
    // One that an app draws itself, later than the others, hides them.
    raws.swap(1, 3);
    for raw in &mut raws[1..] {
      raw.has_own_window = false;
    }
    assert_eq!(first(&of(&raws), 5, 45), "Options");
  }

  #[test]
  fn look_knows_what_lies_over_a_control() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Shop"),
      (" ", UIA_TextControlTypeId, "Old"),
      (" ", UIA_ButtonControlTypeId, "Next"),
      ("  ", UIA_ImageControlTypeId, "Arrow"),
      (" ", UIA_GroupControlTypeId, "Cookies"),
      ("  ", UIA_ButtonControlTypeId, "Accept all"),
      (" ", UIA_EditControlTypeId, "Search"),
      (" ", UIA_TextControlTypeId, "Search"),
    ]);
    let place = raws[2].place;
    for at in [1, 3, 4, 5] {
      raws[at].place = place;
    }
    raws[7].place = raws[6].place;
    let of = |raws: &[Raw]| tree(raws.to_vec(), &mut Controls::default());
    let is_in_front = |tree: &Tree, name: &str| {
      let at = tree.nodes.iter().position(|node| node.name == name).unwrap();
      let place = tree.nodes[at].place;
      tree.is_in_front(
        at,
        Point {
          x: place.x + 5,
          y: place.y + 5,
        },
      )
    };
    let covered = of(&raws);
    assert!(is_in_front(&covered, "Accept all") && !is_in_front(&covered, "Next"));
    // Its own name, drawn into the empty field, does not hide it.
    assert!(is_in_front(&covered, "Search"));
    raws[4].place.x += 200;
    raws[5].place.x += 200;
    let free = of(&raws);
    assert!(is_in_front(&free, "Next") && !is_in_front(&free, "Old"));
    raws[2].place.y += 5000;
    raws[2].is_offscreen = true;
    assert!(!is_in_front(&of(&raws), "Next"));
  }

  #[test]
  fn look_says_of_each_control_whether_it_was_read_to_its_end() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_GroupControlTypeId, "Options"),
      ("  ", UIA_PaneControlTypeId, ""),
      ("   ", UIA_CheckBoxControlTypeId, "Large"),
      (" ", UIA_ListControlTypeId, "Files"),
      ("  ", UIA_ListItemControlTypeId, "a.txt"),
      ("   ", UIA_TextControlTypeId, "a.txt"),
      (" ", UIA_ListControlTypeId, "Rows"),
      ("  ", UIA_ScrollBarControlTypeId, "Vertical"),
      (" ", UIA_ButtonControlTypeId, "Save"),
    ]);
    raws[7].offers = vec![Offer::Scroll];
    let of = |cut: &[usize]| {
      let mut raws = raws.clone();
      for at in cut {
        raws[*at].lacks_some_inside = true;
      }
      tree(raws, &mut Controls::default())
    };
    let cut = |at: &[usize]| {
      let tree = of(at);
      let cut = tree.nodes.iter().filter(|node| node.lacks_some_inside);
      cut.map(|node| node.name.clone()).collect::<Vec<_>>()
    };
    // What is not named itself lies in what contains it. A bar that is left out is missed by nobody.
    assert_eq!(cut(&[2]), ["Options"]);
    assert_eq!(cut(&[6]), ["a.txt"]);
    assert_eq!(cut(&[8]), [""; 0]);
    let tree = of(&[4, 9]);
    let lines = lines(&tree);
    for line in ["  4 list \"Files\"", "  7 button \"Save\""] {
      let line = format!("{line} (not read to its end)");
      assert!(lines.contains(&line), "{lines:?}");
    }
    assert!(!tree.is_whole() && !tree.has_all_inside(3) && tree.has_all_inside(1));
    assert!(of(&[]).is_whole());
  }

  #[test]
  fn look_takes_nothing_for_changed_that_was_not_read() {
    let mut controls = Controls::default();
    let mut all = list(&["a", "b", "c"]);
    let whole = tree(all.clone(), &mut controls);
    let mut cut = all[..3].to_vec();
    cut[1].lacks_some_inside = true;
    let cut = tree(cut, &mut controls);
    assert!(!whole.has_changed_to(&cut) && !cut.has_changed_to(&whole));
    let unread = |then: &Tree, now: &Tree| -> Vec<_> {
      let absent = then.absent_in(now).into_iter();
      absent
        .map(|absent| {
          (
            then.nodes[absent.at].name.clone(),
            absent.around,
            absent.is_unread_there,
          )
        })
        .collect()
    };
    let list = Some(1);
    assert_eq!(
      unread(&whole, &cut),
      [("b".into(), list, true), ("c".into(), list, true)]
    );
    let gone = tree(all[..3].to_vec(), &mut controls);
    assert!(whole.has_changed_to(&gone) && gone.has_changed_to(&whole));
    assert_eq!(unread(&whole, &gone)[0], ("b".into(), list, false));

    // Next to what is missing the rest is known all the same.
    all[1].lacks_some_inside = true;
    all[0].name = "Other".into();
    let other = tree(all, &mut controls);
    assert!(whole.has_changed_to(&other) && other.has_changed_to(&whole));
  }

  #[test]
  fn look_does_not_take_a_box_for_new_that_only_shows_when_it_is_empty() {
    let mut controls = Controls::default();
    let all = raws(&[
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_GroupControlTypeId, "Large"),
      ("  ", UIA_CheckBoxControlTypeId, "Large"),
    ]);
    let whole = tree(all.clone(), &mut controls);
    assert_eq!(lines(&whole), ["1 window \"Notes\"", "  2 checkbox \"Large\""]);
    let mut cut = all[..2].to_vec();
    cut[1].lacks_some_inside = true;
    let cut = tree(cut, &mut controls);
    assert_eq!(cut.nodes[1].kind, "group");
    assert!(!whole.has_changed_to(&cut) && !cut.has_changed_to(&whole));
    assert!(whole.absent_in(&cut).iter().all(|absent| absent.is_unread_there));
  }

  #[test]
  fn look_says_how_to_see_the_rest_of_a_long_text() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_EditControlTypeId, "Text"),
      (" ", UIA_TextControlTypeId, &"word ".repeat(100)),
    ]);
    raws[1].value = Some("\u{4e2d}".repeat(10_000));
    let long = tree(raws.clone(), &mut Controls::default());
    let ends = |line: String, end: &str| assert!(line.ends_with(end), "{line}");
    ends(long.nodes[1].line(), "(10000 characters, look inside 2 for more)");
    ends(
      long.nodes[1].line_when_looked_inside(true),
      "(10000 characters, for the rest scroll 2 and look with a picture)",
    );
    ends(
      long.nodes[1].line_when_looked_inside(false),
      "(10000 characters, the rest is too long to be shown)",
    );
    ends(long.nodes[2].line(), "(499 characters, look inside 3 for more)");
    ends(long.nodes[2].line_when_looked_inside(true), "word word\"");
    raws[1].value_goes_on = true;
    let cut = tree(raws.clone(), &mut Controls::default());
    ends(
      cut.nodes[1].line(),
      " ...\" (more than 10000 characters, look inside 2 for more)",
    );
    raws[1].value = None;
    raws[1].value_goes_on = false;
    raws[1].is_unread = true;
    let unread = tree(raws, &mut Controls::default());
    assert_eq!(
      unread.nodes[1].line(),
      "2 field \"Text\" (its value could not be read, look inside 2 for it)"
    );
    // Nobody knows then what it is. But it need not have changed.
    assert!(!unread.has_changed_to(&long));
  }

  #[test]
  fn look_shows_of_every_kind_what_is_compared() {
    let mut lines = vec![("", UIA_WindowControlTypeId, "Notes")];
    lines.extend(KINDS.iter().map(|(kind, name)| (" ", *kind, *name)));
    let mut raws = raws(&lines);
    for raw in &mut raws {
      (raw.lacks_some_inside, raw.is_read_only, raw.range) = (true, true, Some((0.0, 9.0)));
    }
    let tree = tree(raws, &mut Controls::default());
    assert!(tree.nodes.len() > 30, "{}", tree.nodes.len());
    for node in &tree.nodes {
      assert_eq!(node.line(), format!("{} {}", node.number, node.on_a_card()));
      assert!(node.line().contains("not read to its end"), "{}", node.line());
    }
  }

  #[test]
  fn look_cuts_a_long_value_and_says_so() {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Notes"),
      (" ", UIA_EditControlTypeId, "Text"),
    ]);
    raws[1].value = Some(format!("begin{}the end", "\u{e4}".repeat(1000)));
    let line = tree(raws, &mut Controls::default()).nodes[1].line();
    assert!(
      line.starts_with("2 field \"Text\" = \"begin") && line.contains("the end\""),
      "{line}"
    );
    assert!(line.ends_with("(1012 characters, look inside 2 for more)"), "{line}");
    assert!(line.chars().count() < 300, "{line}");
  }

  #[test]
  fn look_cleans_names_of_what_nobody_sees() {
    assert_eq!(clean(" a\u{200b}b\r\n\u{e001} c\u{fffc} "), "ab c");
  }
}

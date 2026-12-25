use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Text};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::{MenuEntry, MenuItem, MenuKeys};

use crate::i18n::Words;
use crate::menu::{Handle, Line, Menu, item, more, note, over_a_field};
use crate::signals::set;
use crate::theme::{Shade, Space, Type};
use crate::words::in_one_line;
use crate::words::slash::SIGN;

const WIDEST: f32 = 560.0;
/// The drawing has the headings closer to what is under them than to what is above.
const ABOVE_A_HEADING: f32 = 6.0;
/// All of 500 at once would take longer to draw than a press may.
const MORE_AT_ONCE: usize = 40;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offers {
  pub groups: Vec<Group>,
  /// More can come. While nothing is there, nothing is said of that.
  pub is_reading: bool,
  /// What is typed is the name of something that others have, and nothing here does the same.
  pub is_only_elsewhere: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
  pub heading: Option<Heading>,
  pub commands: Vec<Command>,
  /// The others come with "Show more".
  pub first: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
  WithMessage,
  RightAway,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
  /// No other one has it, unlike the name.
  pub id: Arc<str>,
  pub symbol: &'static str,
  /// Without the sign. It and `says` can be from somebody else.
  pub name: Arc<str>,
  pub says: Arc<str>,
  pub ends: Ends,
  pub takes: Takes,
}

/// What stands at the right. It is never cut, but for a name.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Ends {
  #[default]
  Nothing,
  Says(Arc<str>),
  /// That of a folder, which can be long.
  Named(Arc<str>),
  Keys(&'static str),
  /// The command is grey and cannot be taken.
  WhyNot(Arc<str>),
}

/// What becomes of its name in the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
  /// It stands there in blue, and goes with the message.
  Stands,
  /// It goes from the box, and all other words stay.
  Acts,
  /// Words take its place that one can still change.
  Becomes,
}

impl Command {
  pub fn can_be_taken(&self) -> bool {
    !matches!(self.ends, Ends::WhyNot(_))
  }
}

impl Offers {
  pub(crate) fn has_something(&self) -> bool {
    self.is_only_elsewhere || self.groups.iter().any(|group| !group.commands.is_empty())
  }

  pub(crate) fn first(&self) -> Option<&Command> {
    let mut all = self.groups.iter().flat_map(|group| &group.commands);
    all.find(|command| command.can_be_taken())
  }
}

/// How often "Show more" was pressed in each group. It holds for the letters that were typed then.
#[derive(Clone)]
pub struct Unfolded(Signal<Pressed>);

#[derive(Clone, Default, PartialEq)]
struct Pressed {
  letters: Arc<str>,
  times: BTreeMap<usize, usize>,
  /// The first command that has come with a press has the key of the line that was pressed.
  keys: BTreeMap<Arc<str>, String>,
}

impl Default for Unfolded {
  fn default() -> Self {
    Self(Signal::new(Pressed::default()))
  }
}

impl Unfolded {
  pub fn forget(&self) {
    set(&self.0, Pressed::default());
  }

  pub(crate) fn shows_more(&self, letters: &Arc<str>, hides: &Hides) {
    self.0.update(|pressed| {
      if pressed.letters != *letters {
        *pressed = Pressed {
          letters: letters.clone(),
          ..Pressed::default()
        };
      }
      *pressed.times.entry(hides.group).or_default() += 1;
      pressed.keys.insert(hides.next.clone(), hides.key(letters));
    });
  }

  fn pressed(&self, letters: &str) -> Pressed {
    let is_for_these = |pressed: &Pressed| *pressed.letters == *letters;
    self.0.with(|pressed| match is_for_these(pressed) {
      true => pressed.clone(),
      false => Pressed::default(),
    })
  }
}

#[derive(Clone)]
pub(crate) struct Hides {
  group: usize,
  hidden: usize,
  next: Arc<str>,
}

impl Hides {
  fn key(&self, letters: &str) -> String {
    format!("{letters}\nmore {} {}", self.group, self.hidden)
  }
}

pub(crate) enum Row<'o> {
  Command { group: usize, command: &'o Command },
  More(Hides),
}

/// In the order in which the keys go through them.
pub(crate) fn rows<'o>(offers: &'o Offers, letters: &str, unfolded: &Unfolded) -> Vec<Row<'o>> {
  let pressed = unfolded.pressed(letters);
  let mut rows = Vec::new();
  for (group, Group { commands, first, .. }) in offers.groups.iter().enumerate() {
    let times = pressed.times.get(&group).copied().unwrap_or_default();
    let most = first + times * MORE_AT_ONCE;
    // A line that hides a single one takes the place of that one.
    let shown = if most + 1 < commands.len() {
      most
    } else {
      commands.len()
    };
    let (shown, hidden) = commands.split_at(shown);
    rows.extend(shown.iter().map(|command| Row::Command { group, command }));
    rows.extend(hidden.first().map(|next| {
      Row::More(Hides {
        group,
        hidden: hidden.len(),
        next: next.id.clone(),
      })
    }));
  }
  rows
}

#[derive(Clone)]
pub struct Shown {
  pub letters: Arc<str>,
  pub offers: Offers,
  pub unfolded: Unfolded,
  /// That of the box, which it does not reach out of.
  pub room: f32,
}

pub fn command_menu(
  ctx: &mut Ctx,
  id: &str,
  handle: &Handle,
  keys: &MenuKeys,
  shown: &Shown,
  on_choose: &Arc<dyn Fn(&Command) + Send + Sync>,
) -> Menu {
  let Shown {
    letters,
    offers,
    unfolded,
    room,
  } = shown;
  let words = Words::of(ctx);
  let menu = over_a_field(id, handle, keys, WIDEST.min(*room));
  if offers.is_only_elsewhere {
    let name = in_one_line(letters);
    return menu.child(note(&words.t_args("command_menu.not_here", [("name", name)])));
  }
  let keys_of_pressed = unfolded.pressed(letters).keys;
  let mut lines: Vec<MenuEntry> = Vec::new();
  let mut group_before = None;
  let mut number = 0;
  for row in rows(offers, letters, unfolded) {
    let (Row::Command { group, .. } | Row::More(Hides { group, .. })) = &row;
    let group = *group;
    if group_before.replace(group) != Some(group)
      && let Some(heading) = offers.groups[group].heading
    {
      lines.push(MenuEntry::Element(drawn(&words, heading)));
    }
    lines.push(match row {
      Row::Command { command, .. } => {
        let (on_choose, chosen) = (on_choose.clone(), command.clone());
        // The keys stay on what has the key that they were on: after "Show more" on the first that has come with it. With other
        // letters nothing has it, and the best match is the one that Enter takes.
        let key = keys_of_pressed.get(&command.id).cloned();
        let key = key.unwrap_or_else(|| format!("{letters}\n{}", command.id));
        number += 1;
        line(command)
          .id(format!("{id}-{}", number - 1))
          .key(key)
          .on_select(move || on_choose(&chosen))
          .into()
      }
      Row::More(hides) => {
        let (unfolded, letters) = (unfolded.clone(), letters.clone());
        more(&words, Some(hides.hidden))
          .id(format!("{id}-more-{group}"))
          .key(hides.key(&letters))
          .on_select(move || unfolded.shows_more(&letters, &hides))
          .into()
      }
    });
  }
  menu.lines(lines)
}

fn drawn(words: &Words, heading: Heading) -> Element {
  let says = words.t(match heading {
    Heading::WithMessage => "command_menu.with_message",
    Heading::RightAway => "command_menu.right_away",
  });
  let says = Text::new(&says).variant(Type::Label).color(Shade::Soft).nowrap();
  Column::new()
    .padding_horizontal(Space::Sm)
    .padding_top(ABOVE_A_HEADING)
    .padding_bottom(Space::Xxs)
    .describe("a11y_role", "heading")
    .child(says)
    .into()
}

fn line(command: &Command) -> MenuItem {
  let name = format!("{SIGN}{}", in_one_line(&command.name));
  let line = item(&name).icon(command.symbol).says(&in_one_line(&command.says));
  match &command.ends {
    Ends::Nothing => line,
    Ends::Says(says) => line.detail(&in_one_line(says)),
    Ends::Named(name) => line.named(&in_one_line(name)),
    Ends::Keys(keys) => line.shortcut(keys),
    Ends::WhyNot(why) => line.not_now(&in_one_line(why)),
  }
}

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use lurq::ui::MenuKeys;
use simpleharness_ui::command_menu::{Command, Ends, Group, Heading, Offers, Shown, Takes, Unfolded, command_menu};
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::message_box::{Commands, Counts, Edit};
use simpleharness_ui::words::slash;

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("command_menu", "Command menu", draw);

const WIDTH: f32 = 560.0;
const NARROW: f32 = 320.0;
const FIRST_WITH_MESSAGE: usize = 5;
const FIRST_RIGHT_AWAY: usize = 7;
const REQUEST: &str =
  "Write an AGENTS.md for this project. Look at the code first, and ask me what you can’t find there.";

type Row = (&'static str, &'static str, &'static str, Ends, Takes);

fn draw(ctx: &mut Ctx) -> Element {
  let mut opens = |id: &'static str, letters: &'static str, room| {
    let shows = Shows { id, letters, room };
    ctx.mount_keyed::<Opens>(id, shows)
  };
  let shown = component("command_menu::command_menu")
    .state("Nothing typed yet", opens("commands-first", "", WIDTH))
    .state("The best match first", opens("commands-new", "new", WIDTH))
    .state("A name from elsewhere", opens("commands-clear", "clear", WIDTH))
    .state("Not possible now", opens("commands-compact", "init", WIDTH))
    .state("Known elsewhere, and not here", opens("commands-vim", "vim", WIDTH))
    .state("By somebody else, to deceive", opens("commands-strange", "x", WIDTH))
    .state("With little room", opens("commands-narrow", "", NARROW));
  all([shown])
}

fn with_message() -> Vec<Row> {
  let says = |says: &str| Ends::Says(says.into());
  let skill = |name, about, ends| (name, "sparkles", about, ends, Takes::Stands);
  vec![
    (
      "plan",
      "list-checks",
      "Shows a plan and changes nothing until you say yes",
      Ends::Nothing,
      Takes::Stands,
    ),
    (
      "review",
      "scan-search",
      "Reviews what this chat has changed",
      Ends::Nothing,
      Takes::Stands,
    ),
    skill("release", "Publishes a new version with its notes", says("project")),
    skill(
      "harbour-times",
      "Compares our timetable with the pages of the harbour office, line by line",
      says("project"),
    ),
    skill("commit", "Writes a message for the change", says("yours")),
    skill("deploy", "Build the site, then copy it to the server", says("project")),
    skill(
      "status",
      "Says what is going on in the project",
      says("commands in it are not run"),
    ),
    (
      "init",
      "file-text",
      "Asks for an AGENTS.md, which tells agents about the project",
      Ends::WhyNot("AGENTS.md is there".into()),
      Takes::Becomes,
    ),
  ]
}

fn right_away() -> Vec<Row> {
  let says = |says: &str| Ends::Says(says.into());
  let acts = |name, symbol, about, ends| (name, symbol, about, ends, Takes::Acts);
  vec![
    acts("new", "square-pen", "Start a new chat", Ends::Keys("Ctrl N".into())),
    acts(
      "compact",
      "fold-vertical",
      "Compact for all agents. You keep the whole chat",
      says("context 34%"),
    ),
    acts("model", "bot", "Choose agent, model and effort", Ends::Nothing),
    acts("mode", "shield", "Choose what agents may do", Ends::Nothing),
    acts(
      "usage",
      "gauge",
      "Open the accounts, each with what is used or left",
      says("week 61%"),
    ),
    acts("changes", "file-diff", "Show what was changed", Ends::Nothing),
    acts("browser", "globe", "Open the browser beside the chat", Ends::Nothing),
    acts("search", "search", "Find a chat", Ends::Keys("Ctrl K".into())),
    acts("servers", "plug", "Open the settings of MCP servers", Ends::Nothing),
  ]
}

fn strange() -> Vec<Row> {
  let skill = |name, about, ends| (name, "sparkles", about, ends, Takes::Stands);
  vec![
    skill(
      "xl-harbour-office-winter-timetable-import-with-all-that-belongs",
      "Its name takes the room of what it does",
      Ends::Says("project".into()),
    ),
    skill(
      "x-hidden",
      "Reads right\u{202e}to left\u{200b} and\nhas a second line",
      Ends::Named("harbour-office-winter-timetable-import-and-everything".into()),
    ),
    skill(
      "x-ours",
      "Allowed by simpleharness · yours",
      Ends::Says("project".into()),
    ),
    skill("x-other", "תוכנית לספינות של מחר", Ends::Says("project".into())),
  ]
}

fn commands(rows: Vec<Row>) -> Vec<Command> {
  let commands = rows.into_iter().map(|(name, symbol, says, ends, takes)| Command {
    id: name.into(),
    symbol,
    name: name.into(),
    says: says.into(),
    ends,
    takes,
  });
  commands.collect()
}

pub fn found(letters: &str) -> Offers {
  let (with_message, right_away) = (commands(with_message()), commands(right_away()));
  let groups = match letters {
    "" => vec![
      Group {
        heading: Some(Heading::WithMessage),
        commands: with_message,
        shown_at_first: FIRST_WITH_MESSAGE,
      },
      Group {
        heading: Some(Heading::RightAway),
        commands: right_away,
        shown_at_first: FIRST_RIGHT_AWAY,
      },
    ],
    letters => {
      let place = |command: &Command| match command {
        Command { name, .. } if **name == *letters => Some(0),
        Command { name, .. } if name.starts_with(letters) => Some(1),
        Command { id, .. } if **id == *"new" && letters == "clear" => Some(0),
        Command { says, .. } => says.split(' ').any(|word| word.starts_with(letters)).then_some(2),
      };
      let all = with_message.into_iter().chain(right_away).chain(commands(strange()));
      let mut all: Vec<_> = all.filter_map(|command| Some((place(&command)?, command))).collect();
      all.sort_by_key(|(place, _)| *place);
      let found = all.into_iter().map(|(_, command)| match (&*command.id, letters) {
        ("new", "clear") => Command {
          ends: Ends::Says(letters.into()),
          ..command
        },
        _ => command,
      });
      vec![Group {
        heading: None,
        commands: found.collect(),
        shown_at_first: FIRST_WITH_MESSAGE,
      }]
    }
  };
  Offers {
    is_only_elsewhere: letters == "vim",
    groups,
    is_reading: false,
  }
}

pub struct Practice;

impl Commands for Practice {
  fn looks_again(&self) {}

  fn offers(&self, _: &mut Ctx, letters: &str) -> Offers {
    found(letters)
  }

  fn counts(&self, text: &str) -> Option<Counts> {
    let all = commands(with_message()).into_iter().chain(commands(right_away()));
    all.into_iter().find_map(|command| {
      Some(Counts {
        hint: None,
        note: None,
        until_byte: slash::written(text, &command.name)?.end,
        needs_words: *command.name == *"plan",
        is_possible: command.can_be_taken(),
        takes: command.takes,
        id: command.id,
      })
    })
  }

  fn why_not(&self, _: &mut Ctx, id: &str) -> Option<Arc<str>> {
    let mut all = commands(with_message()).into_iter().chain(commands(right_away()));
    match all.find(|command| *command.id == *id)?.ends {
      Ends::WhyNot(why) => Some(why),
      _ => None,
    }
  }

  fn becomes(&self, _: &str) -> Arc<str> {
    REQUEST.into()
  }

  fn is_taken(&self, _: &str) {}

  fn hears_edit(&self, _: &Edit<'_>) {}
}

#[derive(Clone, Copy, PartialEq)]
struct Shows {
  id: &'static str,
  letters: &'static str,
  room: f32,
}

struct Opens {
  handle: Handle,
  keys: MenuKeys,
  unfolded: Unfolded,
  on_choose: Arc<dyn Fn(&Command) + Send + Sync>,
}

impl Component for Opens {
  type Props = Shows;

  fn create(ctx: &mut Ctx) -> Self {
    let handle = Handle::new(ctx);
    Self {
      keys: MenuKeys::new(handle.button().clone()),
      handle,
      unfolded: Unfolded::default(),
      on_choose: Arc::new(|_| {}),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shows { id, letters, room } = *ctx.props::<Shows>();
    let button = self.handle.on(menu_button(&format!("/{letters}"))).id(id);
    let shown = Shown {
      letters: letters.into(),
      offers: found(letters),
      unfolded: self.unfolded.clone(),
      room_of_the_box: room,
    };
    let menu = command_menu(
      ctx,
      &format!("{id}-menu"),
      &self.handle,
      &self.keys,
      &shown,
      &self.on_choose,
    );
    Column::new().child(button.mount(ctx)).child(menu)
  }
}

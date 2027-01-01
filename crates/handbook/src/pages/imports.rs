use std::collections::BTreeSet;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::import::{Found, Hurdle, Importable, Origin, Program};
use simpleharness_link::told::Told;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{WIDTH, buttons, question, refused, says};
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::imports::{left, row};
use simpleharness_ui::rows::card;
use simpleharness_ui::theme::Shade;

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("imports", "Imports", draw);

const COLUMN: f32 = 800.0;
const LIST: f32 = 504.0;

fn found(name: &str, place: &str, programs: &[Program]) -> Found {
  let origin = |program: &Program| Origin {
    program: *program,
    project: None,
  };
  Found {
    id: name.to_lowercase(),
    name: name.to_owned(),
    place: place.to_owned(),
    origins: programs.iter().map(origin).collect(),
    signs_in_again: false,
    hurdle: None,
  }
}

fn hindered(hurdle: Hurdle, name: &str, place: &str) -> Found {
  Found {
    hurdle: Some(hurdle),
    ..found(name, place, &[Program::ClaudeCode])
  }
}

fn figma() -> Found {
  Found {
    signs_in_again: true,
    ..found("Figma", "mcp.figma.com", &[Program::ClaudeCode])
  }
}

fn of_a_project() -> Found {
  let mut found = found("Timetables", "node server.js", &[Program::ClaudeCode]);
  found.origins[0].project = Some("ferry-times".to_owned());
  found
}

fn five() -> Vec<Found> {
  use Program::{ClaudeCode, Codex, Dsh};
  vec![
    found("GitHub", "api.githubcopilot.com", &[ClaudeCode, Codex]),
    figma(),
    found("Postgres", "uvx postgres-mcp", &[Codex]),
    found("Playwright", "npx @playwright/mcp", &[Codex, Dsh]),
    hindered(Hurdle::SameName, "Sentry", "mcp.sentry.dev"),
  ]
}

fn many() -> Vec<Found> {
  let mut many = five();
  many.push(of_a_project());
  many.extend((1..=20).map(|number| {
    let name = format!("Harbour {number}");
    found(&name, &format!("harbour-{number}.example"), &[Program::Codex])
  }));
  many
}

fn draw(ctx: &mut Ctx) -> Element {
  let words = Words::of(ctx);
  let shows = |found: Found, is_ticked| card().child(row(&words, &found, is_ticked).on_click(|_: MouseEvent| {}));
  let hinders = |hurdle, name, place| card().child(row(&words, &hindered(hurdle, name, place), false));
  let line = |servers: Vec<Found>, unread: &[&str]| {
    let unread = unread.iter().map(|sentence| Told::said(*sentence)).collect();
    let line = left(&words, "imports-left", &Importable { servers, unread }, |_| {});
    Column::new().with_children(line)
  };
  let long = Found {
    origins: many().into_iter().flat_map(|one| one.origins).take(9).collect(),
    ..found(
      "The timetables of all harbours and their holidays",
      "timetables.of-all-harbours.example",
      &[],
    )
  };
  let of = |program| vec![found("GitHub", "api.githubcopilot.com", &[program])];
  all([
    component("imports::row")
      .on(Shade::Raised)
      .within(LIST, "Ticked", shows(five().remove(0), true))
      .within(LIST, "Not ticked", shows(five().remove(0), false))
      .within(LIST, "One has to sign in again", shows(figma(), true))
      .within(LIST, "Of one project", shows(of_a_project(), true))
      .within(LIST, "Longer than its row", shows(long, true))
      .within(LIST, "Its name is taken", shows(five().remove(4), false))
      .within(LIST, "Of another kind", hinders(Hurdle::Kind, "Old", "old.example"))
      .within(LIST, "Not to be read", hinders(Hurdle::Unreadable, "Broken", ""))
      .within(
        LIST,
        "A variable is missing",
        hinders(Hurdle::Needs("HARBOUR".to_owned()), "Tides", "npx ${HARBOUR}"),
      ),
    component("imports::left")
      .on(Shade::Raised)
      .within(COLUMN, "In one program", line(of(Program::Codex), &[]))
      .within(COLUMN, "In several", line(five(), &[]))
      .within(
        COLUMN,
        "None can be imported",
        line(vec![hindered(Hurdle::Kind, "Old", "old.example")], &[]),
      )
      .within(
        COLUMN,
        "One cannot be read",
        line(
          of(Program::ClaudeCode),
          &["`config.toml` of Codex cannot be read, so its servers are missing here."],
        ),
      )
      .within(
        COLUMN,
        "Nothing can be read",
        line(
          Vec::new(),
          &["`config.toml` of Codex cannot be read, so its servers are missing here."],
        ),
      ),
  ])
}

pub(super) const SOME: Own = Own {
  name: "import some",
  draws: |ctx, opened| ctx.mount_keyed::<Imports>(&opened.number().to_string(), Props::of(opened, five(), None)),
};
pub(super) const MANY: Own = Own {
  name: "import many",
  draws: |ctx, opened| ctx.mount_keyed::<Imports>(&opened.number().to_string(), Props::of(opened, many(), None)),
};
pub(super) const FAILED: Own = Own {
  name: "import failed",
  draws: |ctx, opened| {
    let why =
      "`Figma` was not imported: Another version of simpleharness has set up a server `Figma`. Take another name.";
    let props = Props::of(opened, vec![figma()], Some(why));
    ctx.mount_keyed::<Imports>(&props.opened.number().to_string(), props)
  },
};

#[derive(Clone, PartialEq)]
struct Props {
  opened: Opened<Own>,
  found: Vec<Found>,
  refused: Option<&'static str>,
}

impl Props {
  fn of(opened: Opened<Own>, found: Vec<Found>, refused: Option<&'static str>) -> Self {
    Self { opened, found, refused }
  }
}

struct Imports {
  dialogs: Dialogs<Own>,
  ticked: Signal<BTreeSet<String>>,
}

impl Component for Imports {
  type Props = Props;

  fn create(ctx: &mut Ctx) -> Self {
    let found = ctx.props::<Props>().found.clone();
    let ticked = found.into_iter().filter(|one| one.hurdle.is_none()).map(|one| one.id);
    Self {
      dialogs: Dialogs::of(ctx),
      ticked: ctx.signal(ticked.collect()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Props {
      opened,
      found,
      refused: why,
    } = ctx.props::<Props>().clone();
    let (words, ticked) = (Words::of(ctx), self.ticked.get());
    let rows = found.iter().map(|one| {
      let (own, id) = (self.ticked.clone(), one.id.clone());
      let row = row(&words, one, ticked.contains(&one.id)).id(format!("import-{}", one.id));
      Element::from(row.on_click(move |_: MouseEvent| {
        own.update(|ticked| {
          if !ticked.remove(&id) {
            ticked.insert(id.clone());
          }
        });
      }))
    });
    let close = || {
      let (dialogs, opened) = (self.dialogs.clone(), opened.clone());
      move |_: MouseEvent| dialogs.close(&opened)
    };
    question(ctx, &opened, "Import MCP servers?")
      .width(WIDTH)
      .child(says(
        "Your other programs have servers that simpleharness doesn’t. They stay there as they are.",
      ))
      .child(card().with_children(rows))
      .child(says(
        "Keys and tokens come along into Windows Credential Manager. Each server starts once you have imported it.",
      ))
      .children(why.map(refused))
      .footer(buttons([
        quiet("Not now").id("not-now").on_click(close()),
        main(&format!("Import {}", ticked.len()))
          .id("import")
          .disabled(ticked.is_empty())
          .on_click(close()),
      ]))
  }
}

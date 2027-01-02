use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_link::tools::BUILT_IN;
use simpleharness_ui::accounts::Said;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::output::Printed;
use simpleharness_ui::servers::{On, Press, ServerDetails, ServerRow, built_in_tools, card, what_it_said};
use simpleharness_ui::theme::Shade;

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("servers", "Servers", draw);

const COLUMN: f32 = 800.0;
const DIALOG: f32 = 512.0;

const GITHUB: [&str; 18] = [
  "create_issue",
  "create_pull_request",
  "search_code",
  "list_issues",
  "list_pull_requests",
  "get_file_contents",
  "get_issue",
  "merge_pull_request",
  "list_commits",
  "add_issue_comment",
  "create_branch",
  "create_or_update_file",
  "create_repository",
  "fork_repository",
  "push_files",
  "search_issues",
  "search_repositories",
  "update_issue",
];
const POSTGRES: [&str; 6] = [
  "list_schemas",
  "list_objects",
  "get_object_details",
  "execute_sql",
  "explain_query",
  "analyze_db_health",
];
const PRINTED: &str = "OperationalError: connection to server at \"db.internal\" (10.0.4.12), port 5432 failed:\n\
                       Connection timed out. Is the server running on that host?\n";
const PLAYWRIGHT: &str = "npx -y @playwright/mcp@latest --browser msedge --isolated --caps vision,pdf --output-dir \
                          C:\\Users\\ada\\Pictures\\ferry-times --viewport-size 1280x720 --allowed-origins \
                          https://ferry-times.example;https://timetables.example;https://harbour.example";
const LONG: &str = "The database with the timetables of all harbours, their holidays, the ferries that are late and \
                    whoever has to be called then, which only the harbour office may change and everybody else may \
                    read as often as they like";

fn draw(ctx: &mut Ctx) -> Element {
  let words = Words::of(ctx);
  all([
    rows(),
    component("servers::card")
      .within(COLUMN, "Four servers", Element::component::<Four>(()))
      .within(COLUMN, "None yet", card::<ServerRow>(&words, [], None)),
    component("servers::what_it_said").within(
      DIALOG,
      "Below the command of a server that ended",
      what_it_said(&words, "what-it-said", Printed::whole(PRINTED)),
    ),
    component("servers::built_in_tools")
      .within(
        COLUMN,
        "By when they ask",
        built_in_tools(&words, &On::TheOnlyOne, &BUILT_IN),
      )
      .within(
        COLUMN,
        "The same on several computers",
        built_in_tools(&words, &On::Every, &BUILT_IN),
      )
      .within(
        COLUMN,
        "Others on another computer",
        built_in_tools(&words, &On::One("This PC".into()), &BUILT_IN),
      ),
  ])
}

fn named(tools: &[&str]) -> Arc<[String]> {
  tools.iter().map(|tool| (*tool).to_owned()).collect()
}

fn server(id: &str, name: &str, place: &str) -> ServerRow {
  ServerRow {
    id: id.into(),
    name: name.to_owned(),
    place: place.to_owned(),
    said: None,
    helps: None,
    is_on: true,
    begins_open: false,
    details: ServerDetails::default(),
    busy: None,
    refused: None,
    row: ElementRef::new(),
    removes: ElementRef::new(),
    on_press: Arc::new(|_| {}),
  }
}

fn github(id: &str) -> ServerRow {
  ServerRow {
    said: Some(Said::quiet("18 tools")),
    details: ServerDetails {
      tools: named(&GITHUB),
      can_reconnect: true,
      can_sign_out: true,
      ..ServerDetails::default()
    },
    ..server(id, "GitHub", "https://api.githubcopilot.com/mcp/")
  }
}

fn postgres(id: &str) -> ServerRow {
  let place = "uvx postgres-mcp --access-mode=restricted";
  after(Press::Switch(true), server(id, "Postgres", place))
}

fn figma(id: &str) -> ServerRow {
  let place = "https://mcp.figma.com/mcp";
  after(Press::Cancel, server(id, "Figma", place))
}

fn after(press: Press, server: ServerRow) -> ServerRow {
  let ServerDetails { can_sign_out, .. } = server.details;
  let rests = |said, helps, details| ServerRow {
    said,
    helps,
    details,
    ..server.clone()
  };
  let nothing = ServerDetails::default();
  match press {
    Press::Switch(false) => ServerRow {
      is_on: false,
      ..rests(None, None, nothing)
    },
    Press::Switch(true) if &*server.name == "Postgres" => ServerRow {
      is_on: true,
      ..rests(
        Some(Said::trouble("Can’t connect")),
        Some(Press::Reconnect),
        ServerDetails {
          trouble: Some("The server ended before it was ready. It is started again by itself.".to_owned()),
          printed: PRINTED.into(),
          ..nothing
        },
      )
    },
    Press::Switch(true) if &*server.name == "Figma" => ServerRow {
      is_on: true,
      ..after(Press::Cancel, server.clone())
    },
    Press::Switch(true) => ServerRow {
      is_on: true,
      ..after(Press::Reconnect, server.clone())
    },
    Press::Reconnect if &*server.name == "Postgres" => rests(
      Some(Said::quiet("6 tools")),
      None,
      ServerDetails {
        tools: named(&POSTGRES),
        can_reconnect: true,
        ..nothing
      },
    ),
    Press::Reconnect => rests(
      Some(Said::quiet("18 tools")),
      None,
      ServerDetails {
        tools: named(&GITHUB),
        can_reconnect: true,
        can_sign_out,
        ..nothing
      },
    ),
    Press::SignIn => rests(
      Some(Said::waits("Waiting for your browser")),
      Some(Press::Cancel),
      nothing,
    ),
    Press::Cancel | Press::SignOut => rests(Some(Said::trouble("Not signed in")), Some(Press::SignIn), nothing),
    Press::Edit | Press::Remove => server,
  }
}

fn rows() -> Shown {
  let opened = |server| ServerRow {
    begins_open: true,
    ..server
  };
  let off = ServerRow {
    is_on: false,
    ..server("off", "Playwright", PLAYWRIGHT)
  };
  let connects = ServerRow {
    said: Some(Said::waits("Connecting")),
    ..server("connects", "Sentry", "https://mcp.sentry.dev/mcp")
  };
  let refused = ServerRow {
    refused: Some("The runner, which does the work, has stopped.".to_owned()),
    ..github("refused-server")
  };
  let not_signed_in = ServerRow {
    details: ServerDetails {
      trouble: Some("The sign-in at mcp.figma.com took longer than five minutes.".to_owned()),
      ..ServerDetails::default()
    },
    ..opened(figma("late"))
  };
  let mut many: Vec<String> = named(&GITHUB).iter().map(|tool| format!("harbour_{tool}")).collect();
  many.extend((many.len()..40).map(|at| format!("read_the_timetable_of_harbour_number_{at}_on_a_holiday")));
  let long = ServerRow {
    said: Some(Said::quiet("40 tools")),
    details: ServerDetails {
      tools: many.into(),
      left_out: Some(
        "88 more tools are left out: an agent can be given 128 in all, and the built-in ones and those of GitHub \
         come first."
          .to_owned(),
      ),
      can_reconnect: true,
      ..ServerDetails::default()
    },
    ..opened(server(
      "long-server",
      LONG,
      &format!("https://{}.example.com/mcp", "timetables-".repeat(21)),
    ))
  };
  component("servers::ServerRow")
    .on(Shade::Raised)
    .within(COLUMN, "Connected and opened", lives(opened(github("connected"))))
    .within(COLUMN, "Failed, with what it said", lives(opened(postgres("failed"))))
    .within(COLUMN, "Not signed in", lives(figma("not-signed-in")))
    .within(
      COLUMN,
      "Being signed in",
      lives(after(Press::SignIn, figma("signs-in"))),
    )
    .within(COLUMN, "A sign-in that went wrong", lives(not_signed_in))
    .within(COLUMN, "Being connected", connects)
    .within(COLUMN, "Switched off, with a long command", lives(off))
    .within(COLUMN, "The runner has refused what was pressed", refused)
    .within(COLUMN, "A long name, a long address and forty tools", long)
}

fn lives(server: ServerRow) -> Element {
  Element::component_keyed::<Lives>(server.id.clone(), Begins(server))
}

/// What is pressed does nothing before the server lives, so that it does not count.
#[derive(Clone)]
struct Begins(ServerRow);

impl PartialEq for Begins {
  fn eq(&self, other: &Self) -> bool {
    let on_press = self.0.on_press.clone();
    self.0
      == ServerRow {
        on_press,
        ..other.0.clone()
      }
  }
}

struct Lives(Kept);

impl Component for Lives {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let Begins(server) = ctx.props::<Begins>().clone();
    Self(Kept::new(ctx, server))
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    self.0.row()
  }
}

struct Kept {
  server: Signal<ServerRow>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Kept {
  fn new(ctx: &mut Ctx, server: ServerRow) -> Self {
    let server = ctx.signal(server);
    let on_press = {
      let server = server.clone();
      Arc::new(move |press| server.set(after(press, server.get_untracked())))
    };
    Self { server, on_press }
  }

  fn row(&self) -> ServerRow {
    ServerRow {
      on_press: self.on_press.clone(),
      ..self.server.get()
    }
  }
}

struct Four {
  servers: Vec<Kept>,
}

impl Component for Four {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let off = ServerRow {
      is_on: false,
      ..server("playwright", "Playwright", PLAYWRIGHT)
    };
    let servers = [github("github"), postgres("postgres"), off, figma("figma")];
    Self {
      servers: servers.map(|server| Kept::new(ctx, server)).into(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let servers = self.servers.iter().map(|server| {
      let server = server.row();
      (server.id.clone(), server)
    });
    card(&Words::of(ctx), servers, None)
  }
}

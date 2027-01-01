use simpleharness_link::import::{Found, Hurdle, Importable, Origin, Program};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::imports::{IMPORT, left, row};
use simpleharness_ui::rows::card;

use lurq::app::events::MouseEvent;
use lurq::components::Column;

use crate::support::Screen;

fn found(name: &str, origins: Vec<Origin>) -> Found {
  Found {
    id: name.to_lowercase(),
    name: name.to_owned(),
    place: "npx harbour".to_owned(),
    origins,
    signs_in_again: false,
    hurdle: None,
  }
}

fn of(program: Program, project: Option<&str>) -> Origin {
  Origin {
    program,
    project: project.map(str::to_owned),
  }
}

#[test]
fn row_names_the_project_and_gives_way_to_its_name() {
  let many = (0..20).map(|number| of(Program::ClaudeCode, Some(&format!("harbour-{number}"))));
  let many = found("Harbours of the whole coast", many.collect());
  let one = found("One", vec![of(Program::ClaudeCode, Some("ferry-times"))]);
  let mut screen = Screen::of((560, 200), move |ctx| {
    let words = Words::of(ctx);
    let rows = [&one, &many].map(|found| {
      row(&words, found, true)
        .id(found.id.clone())
        .on_click(|_: MouseEvent| {})
    });
    Column::new()
      .padding(16.0)
      .child(card().id("list").with_children(rows))
      .into()
  });
  screen.settle();
  assert!(screen.text("one").contains("Claude Code (ferry-times)"));
  assert_eq!(screen.said("one", "a11y_role").as_deref(), Some("checkbox"));
  assert_eq!(screen.sticks_out_of("list"), Vec::<String>::new());
  screen.picture("import-rows");
}

#[test]
fn line_is_there_only_while_something_is_left() {
  let screen = |servers: Vec<Found>| {
    let mut screen = Screen::of((800, 100), move |ctx| {
      let importable = Importable {
        servers: servers.clone(),
        unread: Vec::new(),
      };
      let line = left(&Words::of(ctx), IMPORT, &importable, |_| {});
      Column::new().id("all").with_children(line).into()
    });
    screen.settle();
    screen.text("all")
  };
  assert_eq!(screen(Vec::new()), "");
  let codex = || vec![of(Program::Codex, None)];
  let hindered = |name: &str| Found {
    hurdle: Some(Hurdle::Kind),
    ..found(name, codex())
  };
  assert!(screen(vec![hindered("A"), found("B", codex())]).contains("1 more in Codex"));
  let only = screen(vec![hindered("A")]);
  assert!(
    only.contains("1 server in your other programs can’t be imported") && only.contains("Show"),
    "{only}"
  );
  let both = vec![of(Program::ClaudeCode, None), of(Program::ClaudeCode, Some("a"))];
  assert!(screen(vec![found("A", codex())]).contains("1 more in Codex"));
  assert!(screen(vec![found("A", codex()), found("B", both)]).contains("2 more in Claude Code and Codex"));
}

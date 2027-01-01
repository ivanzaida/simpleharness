use std::collections::BTreeSet;

use lurq::app::events::MouseEvent;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::node::dimension::Dimension;
use lurq::ui::ButtonSize;
use simpleharness_link::import::{Found, Hurdle, Importable, Origin, Program};

use crate::controls::{quiet, symbol};
use crate::dialog::refused;
use crate::i18n::Words;
use crate::motion::come_and_go;
use crate::rows::{self, Entry};
use crate::theme::{NOT_NOW, Shade, Space, Type};
use crate::words::in_one_line;

pub const IMPORT: &str = "import-servers";

/// One that can be imported still needs its `.on_click(..)`.
pub fn row(words: &Words, found: &Found, is_ticked: bool) -> Entry {
  let row = rows::row(&in_one_line(&found.name)).ticked(is_ticked && found.can_be_imported());
  let row = match found.place.as_str() {
    "" => row,
    place => row.detail(in_one_line(place)),
  };
  let row = match &found.hurdle {
    Some(hurdle) => row.note_to_cut(&why(words, hurdle), Shade::Attention),
    None => row.note_to_cut(&whence(words, found), Shade::Soft),
  };
  match found.can_be_imported() {
    true => row,
    false => row.leading(Row::new().opacity(NOT_NOW).child(symbol("square"))).soft(),
  }
}

fn why(words: &Words, hurdle: &Hurdle) -> String {
  let why = match hurdle {
    Hurdle::SameName => words.t("imports.same_name"),
    Hurdle::Kind => words.t("imports.not_supported"),
    Hurdle::Unreadable => words.t("imports.unreadable"),
    Hurdle::Needs(name) => words.t_args("imports.needs", [("name", in_one_line(name))]),
  };
  why.to_string()
}

fn whence(words: &Words, found: &Found) -> String {
  let origin = |origin: &Origin| match &origin.project {
    None => origin.program.name().to_owned(),
    Some(project) => {
      let project = in_one_line(project);
      let named = [("program", origin.program.name()), ("project", &*project)];
      words.t_args("imports.in_project", named).to_string()
    }
  };
  let programs = found.origins.iter().map(origin).collect::<Vec<_>>().join(", ");
  match found.signs_in_again {
    true => words
      .t_args("imports.sign_in_again", [("programs", programs)])
      .to_string(),
    false => programs,
  }
}

pub fn left(
  words: &Words,
  id: &str,
  found: &Importable,
  on_import: impl Fn(MouseEvent) + Send + Sync + 'static,
) -> Option<Column> {
  let left: Vec<&Found> = found.servers.iter().filter(|one| one.can_be_imported()).collect();
  let programs: BTreeSet<Program> = left
    .iter()
    .flat_map(|one| one.origins.iter().map(|origin| origin.program))
    .collect();
  let programs: Vec<&str> = programs.into_iter().map(Program::name).collect();
  let many = left.len();
  let says = match &*programs {
    [] if found.servers.is_empty() => None,
    [] => Some(words.t_count("imports.hindered", found.servers.len())),
    [first] => Some(words.t_count_args("imports.left.one_program", many, [("first", *first)])),
    [first, second] => {
      let named = [("first", *first), ("second", *second)];
      Some(words.t_count_args("imports.left.two_programs", many, named))
    }
    [first, second, third, ..] => {
      let named = [("first", *first), ("second", *second), ("third", *third)];
      Some(words.t_count_args("imports.left.three_programs", many, named))
    }
  };
  if says.is_none() && found.unread.is_empty() {
    return None;
  }
  let opens = match many {
    0 => words.t("imports.show"),
    _ => words.t("imports.import"),
  };
  let line = says.map(|says| {
    Row::new()
      .width(Dimension::Pct(100.0))
      .spacing(Space::Md)
      .align_items(Alignment::Center)
      .child(
        Text::new(&says)
          .variant(Type::Label.wrapped())
          .color(Shade::Soft)
          .flex(1.0),
      )
      .child(quiet(&opens).size(ButtonSize::Sm).id(id.to_owned()).on_click(on_import))
  });
  let unread = found
    .unread
    .iter()
    .map(|told| words.told(told))
    .map(|told| (told.to_string(), refused(&told)));
  Some(
    Column::new()
      .padding_horizontal(Space::Lg)
      .padding_vertical(Space::Sm)
      .child(come_and_go("left").gap(Space::Sm).rows(unread).row_if("line", line)),
  )
}

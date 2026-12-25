use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::changes::{Returning, Returns, Stays};
use simpleharness_link::visible::written_out;

use crate::clock::Clock;
use crate::controls::{spinner, switch};
use crate::dialog::says;
use crate::i18n::Words;
use crate::rows::{Entry, card, folding, row};
use crate::theme::Space;
use crate::under_message::since;
use crate::words::{in_one_line, split_path};

const FIRST: usize = 4;
/// Far more than one line has room for: a message can be as long as a book.
const MOST_OF_A_MESSAGE: usize = 400;

#[derive(Clone)]
pub struct GoingBack {
  pub id: Arc<str>,
  pub text: Arc<str>,
  pub pictures: usize,
  pub at_in_ms: u64,
  /// Then nothing comes back into the message box.
  pub planned_by: Option<Arc<str>>,
  /// Those that stay come first. `None` until somebody has looked at them.
  pub files: Option<Arc<[Returning]>>,
  pub puts_back: Signal<bool>,
  pub is_under_way: bool,
}

impl PartialEq for GoingBack {
  fn eq(&self, other: &Self) -> bool {
    let of = |own: &Self| (own.pictures, own.at_in_ms, own.puts_back.id(), own.is_under_way);
    of(self) == of(other)
      && (&self.id, &self.text, &self.files) == (&other.id, &other.text, &other.files)
      && self.planned_by == other.planned_by
  }
}

impl From<GoingBack> for Element {
  fn from(going_back: GoingBack) -> Self {
    Element::component::<Drawn>(going_back)
  }
}

struct Drawn {
  has_all: Signal<bool>,
}

impl Component for Drawn {
  type Props = GoingBack;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      has_all: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let going_back = ctx.props::<GoingBack>().clone();
    let (words, clock) = (Words::of(ctx), Clock::of(ctx));
    let (text, pictures) = (going_back.text.trim(), going_back.pictures);
    let begins = match text.is_empty() {
      true => words.t_count("going_back.pictures", pictures).to_string(),
      false => in_one_line(&text.chars().take(MOST_OF_A_MESSAGE).collect::<String>()),
    };
    let comes_back = match (&going_back.planned_by, text.is_empty(), pictures) {
      (Some(agent), ..) => words.t_args("going_back.nothing_comes_back", [("agent", written_out(agent))]),
      (None, false, 0) => words.t("going_back.text_comes_back"),
      (None, false, _) => words.t("going_back.all_comes_back"),
      (None, true, _) => words.t("going_back.pictures_come_back"),
    };
    let message = row(&begins).note(&*since(&words, &clock, going_back.at_in_ms));
    let files = match &going_back.files {
      None => {
        let looks = row(&words.t("going_back.looks")).leading(spinner());
        Some(card().child(looks))
      }
      Some(files) if files.is_empty() => None,
      Some(files) => Some(self.files(ctx, &going_back, files)),
    };
    Column::new()
      .width(Dimension::Pct(100.0))
      .spacing(Space::Lg)
      .child(card().child(message))
      .child(says(&comes_back))
      .with_children(files)
      .child(says(&words.t("going_back.commands")))
  }
}

impl Drawn {
  fn files(&self, ctx: &mut Ctx, going_back: &GoingBack, files: &[Returning]) -> Column {
    let (words, id) = (Words::of(ctx), &going_back.id);
    let return_at_all = files.iter().filter(|file| !file.stays()).count();
    let puts_back = going_back.puts_back.get();
    let heading = match return_at_all {
      0 => row(&words.t("going_back.all_stay")),
      many => {
        let label = words.t_count("going_back.puts_back", many);
        let turns = going_back.puts_back.clone();
        let switch = switch(&label)
          .on(puts_back)
          .disabled(going_back.is_under_way)
          .on_change(move |is_on| turns.set(is_on))
          .id(format!("{id}-files"));
        row(&label).control(switch)
      }
    };
    let rows = files.iter().enumerate().map(|(at, file)| {
      let is_left = return_at_all > 0 && !puts_back;
      let row = shown(&words, file).id(format!("{id}-{at}"));
      Element::from(row.disabled(is_left))
    });
    let rows = folding(ctx, &format!("{id}-more"), &self.has_all, FIRST, rows.collect());
    card().child(heading.symbol("rotate-ccw")).child(rows)
  }
}

fn shown(words: &Words, file: &Returning) -> Entry {
  let (name, folder) = split_path(&file.path);
  let row = row(&written_out(name)).symbol("file-diff").cuts_the_name_last();
  let row = match folder.is_empty() {
    true => row,
    false => row.detail(written_out(folder)),
  };
  match &file.what {
    Returns::AsItWas(lines) => row.lines(*lines),
    Returns::To { path, lines } => {
      let places = [("path", written_out(&file.path)), ("before", written_out(path))];
      row
        .lines(*lines)
        .note(&*words.t("going_back.moved"))
        .whole(words.t_args("going_back.goes_back_to", places))
    }
    Returns::IsDeleted => row.note(&*words.t("going_back.new")),
    Returns::ComesBack => row.note(&*words.t("going_back.deleted")),
    Returns::Stays(why) => row.note(&*words.t(stays(*why))).soft(),
  }
}

fn stays(why: Stays) -> &'static str {
  match why {
    Stays::ChangedSince => "going_back.stays.changed_since",
    Stays::MayHoldKeys => "going_back.stays.may_hold_keys",
    Stays::TooLarge => "going_back.stays.too_large",
    Stays::OutOfReach => "going_back.stays.out_of_reach",
    Stays::NotKept => "going_back.stays.not_kept",
    Stays::CannotBeWritten => "going_back.stays.cannot_be_written",
    Stays::GoesWithAnother => "going_back.stays.goes_with_another",
  }
}

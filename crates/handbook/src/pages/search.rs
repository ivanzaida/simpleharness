use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::rows::Mark;
use simpleharness_ui::search::{Found, Search, WIDTH, over};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use crate::pages::Page;
use crate::show::{all, component, note};

pub const PAGE: Page = Page::of("search", "Search", draw);

const MANY: usize = 5000;

fn draw(ctx: &mut Ctx) -> Element {
  let mut finds = |id, typed, of| ctx.mount_keyed::<Finds>(id, Begins { id, typed, of });
  let boxes = component("search::Search")
    .within(WIDTH, "All, and what one types", finds("search-all", "", Of::Some))
    .within(WIDTH, "Two words", finds("search-winter", "winter ferry", Of::Some))
    .within(
      WIDTH,
      "Nothing is found",
      finds("search-nothing", "harbour master", Of::Some),
    )
    .within(WIDTH, "Long names", finds("search-long", "", Of::Long))
    .within(WIDTH, "No other chats yet", finds("search-none", "", Of::Nothing))
    .within(
      WIDTH,
      "Nothing can be opened",
      finds("search-disabled", "winter", Of::Disabled),
    );
  let over = component("search::over").state("Over the window, with 5,000 chats", ctx.mount::<Opens>(()));
  all([over, boxes])
}

type Chat = (&'static str, &'static str, Option<Mark>, &'static str);

const SOME: [Chat; 13] = [
  ("Last CSV row missing", "ferry-times", Some(Mark::Works), "now"),
  ("Winter timetable parser", "ferry-times", Some(Mark::Needs), "4m"),
  ("Speed up route search", "ferry-times", Some(Mark::New), "2h"),
  ("Read HEIC photo dates", "photo-sorter", None, "1d"),
  ("Crossings after midnight", "ferry-times", None, "1d"),
  ("Skip duplicate imports", "photo-sorter", None, "3d"),
  ("Broken links on mobile", "notes-site", Some(Mark::New), "5d"),
  ("Darker headings", "notes-site", None, "1w"),
  ("Holidays that move", "ferry-times", None, "1w"),
  ("Sort by the camera", "photo-sorter", None, "2w"),
  ("Move to the new parser", "ferry-times", None, "3w"),
  ("Winter timetable of 2024", "ferry-times", None, "archived, 3w"),
  ("Try another font", "notes-site", None, "archived, 7w"),
];

const LONG: [Chat; 4] = [
  (
    "Read the winter timetable again, compare it with the one that the harbour office has sent last week, and write down each crossing that has moved by more than five minutes or that is gone",
    "ferry-times",
    Some(Mark::Needs),
    "4m",
  ),
  (
    "Another font",
    "timetables-of-the-harbour-office-and-of-its-northern-branch-in-winter-and-in-summer",
    None,
    "archived, 7w",
  ),
  (
    "جداول العبارات الشتوية لميناء الشمال كما كتبها مكتب الميناء",
    "ferry-times",
    None,
    "2h",
  ),
  ("קישורים שבורים בטלפון", "מפת-הנמל", None, "1d"),
];

fn found((name, project, mark, age): &Chat, number: usize) -> Found {
  let since = age.strip_prefix("archived, ");
  Found {
    id: number.to_string().into(),
    name: (*name).to_owned(),
    project: (*project).to_owned(),
    mark: *mark,
    is_archived: since.is_some(),
    age: since.unwrap_or(age).to_owned(),
  }
}

#[derive(Clone, Copy, PartialEq)]
enum Of {
  Some,
  Long,
  Nothing,
  Many,
  Disabled,
}

impl Of {
  fn chats(self) -> Vec<Found> {
    let chats: &[Chat] = match self {
      Self::Some | Self::Disabled => &SOME,
      Self::Long => &LONG,
      Self::Nothing => &[],
      Self::Many => return (0..MANY).map(numbered).collect(),
    };
    chats
      .iter()
      .zip(0..)
      .map(|(chat, number)| found(chat, number))
      .collect()
  }
}

fn numbered(number: usize) -> Found {
  let chat = found(&SOME[number % SOME.len()], number);
  Found {
    name: format!("{} {}", chat.name, number + 1),
    ..chat
  }
}

fn finds_in(text: &Signal<String>, all: Vec<Found>) -> Memo<Arc<Vec<Found>>> {
  let text = text.clone();
  Memo::new(move || {
    let text = text.with(|text| text.to_lowercase());
    let has_all = |chat: &&Found| {
      let named = format!("{} {}", chat.name, chat.project).to_lowercase();
      text.split_whitespace().all(|word| named.contains(word))
    };
    Arc::new(all.iter().filter(has_all).cloned().collect())
  })
}

#[derive(Clone, Copy, PartialEq)]
struct Begins {
  id: &'static str,
  typed: &'static str,
  of: Of,
}

struct Finds {
  search: Search,
  opened: Signal<String>,
}

impl Component for Finds {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let Begins { id, typed, of } = *ctx.props::<Begins>();
    let (text, opened) = (Signal::new(typed.to_owned()), Signal::new(String::new()));
    let (all, says) = (of.chats(), opened.clone());
    let names = all.clone();
    let on_open = move |id: &str| {
      let name = names.iter().find(|chat| &*chat.id == id).map(|chat| &chat.name);
      set(&says, format!("Opens {}", name.map_or("nothing", String::as_str)));
    };
    Self {
      search: Search {
        id: id.into(),
        found: finds_in(&text, all),
        text,
        are_chats_disabled: of == Of::Disabled,
        on_open: Arc::new(on_open),
      },
      opened,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let opened = self.opened.get();
    Column::new()
      .width(Dimension::Pct(100.0))
      .spacing(Space::Sm)
      .child(self.search.clone())
      .with_children((!opened.is_empty()).then(|| note(&opened)))
  }
}

struct Opens {
  search: Search,
  open: Signal<bool>,
  opened: Signal<String>,
  on_close: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Opens {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let (text, open) = (Signal::new(String::new()), Signal::new(false));
    let opened = ctx.signal("Nothing was opened yet.".to_owned());
    let (closes, says, clears) = (open.clone(), opened.clone(), text.clone());
    let all = Of::Many.chats();
    let names = all.clone();
    let on_open = move |id: &str| {
      set(&closes, false);
      set(&clears, String::new());
      if let Some(chat) = names.iter().find(|chat| &*chat.id == id) {
        set(&says, format!("Opens {} of {}", chat.name, chat.project));
      }
    };
    let forgets = text.clone();
    Self {
      search: Search {
        id: "search-over".into(),
        found: finds_in(&text, all),
        text,
        are_chats_disabled: false,
        on_open: Arc::new(on_open),
      },
      open,
      opened,
      on_close: Arc::new(move || set(&forgets, String::new())),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let opens = self.open.clone();
    Column::new()
      .spacing(Space::Sm)
      .child(
        quiet("Search chats")
          .id("search-opens")
          .on_click(move |_| set(&opens, true)),
      )
      .child(note(&self.opened.get()))
      .child(over(self.search.clone(), &self.open, self.on_close.clone()))
  }
}

use std::cmp::Reverse;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::messages::Shown;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::Mark;
use simpleharness_ui::search::{self, Found};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::Ago;

use crate::computers::{ChatAt, Computers, names};
use crate::desk::Desk;
use crate::place::{Opened, Place};
use crate::projects::all::Project;
use crate::way::{Computer, Stop};

#[derive(Clone, PartialEq)]
pub struct SearchProps {
  pub opened: Opened,
}

pub struct Search {
  computers: Computers,
  search: search::Search,
  close: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Search {
  type Props = SearchProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, computers) = (Desk::of(ctx), Computers::of_window(ctx));
    let opened = ctx.props::<SearchProps>().opened.clone();
    let close: Arc<dyn Fn() + Send + Sync> = {
      let desk = desk.clone();
      Arc::new(move || desk.dialogs.close(&opened))
    };
    let on_open: Arc<dyn Fn(&str) + Send + Sync> = {
      let (computers, close) = (computers.clone(), close.clone());
      Arc::new(move |chat| {
        if let Some(at) = ChatAt::read(chat)
          && let Some(desk) = computers.of_untracked(at.on)
        {
          close();
          desk.places.go(Place::Chat(at.chat));
        }
      })
    };
    let text = Signal::new(String::new());
    let found = found(ctx, &computers, &text);
    let search = search::Search {
      id: "search-chats".into(),
      text,
      found,
      are_chats_disabled: false,
      on_open,
    };
    Self {
      computers,
      search,
      close,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<SearchProps>().opened.clone();
    let are_all_away = self.computers.all().iter().all(|desk| desk.known.is_away());
    let search = search::Search {
      are_chats_disabled: are_all_away,
      ..self.search.clone()
    };
    search::over(search, opened.open(), self.close.clone())
  }
}

fn found(ctx: &mut Ctx, computers: &Computers, text: &Signal<String>) -> Memo<Arc<Vec<Found>>> {
  let named = Signal::new(Arc::<Vec<Named>>::default());
  // No memo: that would follow only the computers that were there at first.
  ctx.on_effect({
    let (computers, named) = (computers.clone(), named.clone());
    let (clock, words) = (computers.here().clock.clone(), Words::of(ctx));
    move || {
      let (projects, now) = (computers.projects().get(), clock.by_the_minute());
      // If there is no chat yet, nobody would hear that another language is spoken.
      let _speaks = words.t("words.new_chat");
      let mut all = Vec::new();
      for desk in computers.all() {
        let chats = desk.known.chats().get();
        all.extend(chats.iter().filter_map(|shown| {
          let project = projects
            .iter()
            .find(|own| own.is_at(desk.computer, &shown.chat.project))?;
          Some(Named::of(shown, &words, now, &desk, project))
        }));
      }
      // Of one computer they come in this order already.
      all.sort_by_key(|named: &Named| Reverse(named.shown.chat.changed));
      set(&named, Arc::new(all));
    }
  });
  let (way, text) = (computers.way().clone(), text.clone());
  ctx.memo(move || {
    let (named, stop) = (named.get(), way.stop().get());
    let typed = text.with(|text| text.to_lowercase());
    let typed: Vec<&str> = typed.split_whitespace().collect();
    Arc::new(those_with(&named, &typed, &stop))
  })
}

fn those_with(named: &[Named], typed: &[&str], stop: &Stop) -> Vec<Found> {
  if typed.is_empty() {
    let is_other = |chat: &&Named| !chat.shown.chat.put_away && chat.at.place() != *stop;
    return named.iter().filter(is_other).map(Named::found).collect();
  }
  let (mut all, mut within) = (Vec::new(), Vec::new());
  for named in named {
    match named.has(typed) {
      Some(At::Beginning) => all.push(named.found()),
      Some(At::Within) => within.push(named.found()),
      None => {}
    }
  }
  all.append(&mut within);
  all
}

#[derive(PartialEq)]
struct Named {
  at: ChatAt,
  mark: Option<Mark>,
  shown: Arc<Shown>,
  name: String,
  project: String,
  age: Arc<str>,
  in_lowercase: String,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum At {
  Beginning,
  Within,
}

impl Named {
  fn of(shown: &Arc<Shown>, words: &Words, now: u64, desk: &Desk, project: &Project) -> Self {
    let name = words.chat_name(&shown.chat).to_string();
    let project = match desk.computer {
      Computer::THIS => project.says(),
      _ => {
        let names = [("project", &*project.says()), ("computer", &*names::name(words, desk))];
        words.t_args("computers.project_there", names).to_string()
      }
    };
    Self {
      at: ChatAt {
        on: desk.computer,
        chat: shown.chat.id,
      },
      mark: desk.known.mark(shown),
      shown: shown.clone(),
      in_lowercase: format!("{name}\n{project}").to_lowercase(),
      name,
      project,
      age: words.ago(Ago::of(shown.chat.changed, now)),
    }
  }

  fn found(&self) -> Found {
    Found {
      id: self.at.id().into(),
      name: self.name.clone(),
      project: self.project.clone(),
      mark: self.mark,
      is_archived: self.shown.chat.put_away,
      age: self.age.to_string(),
    }
  }

  fn has(&self, typed: &[&str]) -> Option<At> {
    let place_of = |word: &&str| {
      let mut places = self.in_lowercase.match_indices(*word).map(|(at, _)| at).peekable();
      places.peek()?;
      let begins = |at: usize| {
        let before = self.in_lowercase[..at].chars().next_back();
        before.is_none_or(|before| !before.is_alphanumeric())
      };
      Some(if places.any(begins) { At::Beginning } else { At::Within })
    };
    let places: Option<Vec<At>> = typed.iter().map(place_of).collect();
    places?.into_iter().max()
  }
}

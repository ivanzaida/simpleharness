use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Shown;
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::search::{self, Found};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::Ago;

use crate::apart::Apart;
use crate::desk::Desk;
use crate::place::{Opened, Place};

#[derive(Clone, PartialEq)]
pub struct SearchProps {
  pub opened: Opened,
}

pub struct Search {
  desk: Desk,
  search: search::Search,
  said: Said,
  close: Arc<dyn Fn() + Send + Sync>,
}

/// A memo cannot read a text, so each render puts here what `found` needs.
#[derive(Clone)]
struct Said {
  names: Signal<BTreeMap<ChatId, Arc<str>>>,
  ages: Signal<BTreeMap<ChatId, Arc<str>>>,
}

impl Component for Search {
  type Props = SearchProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let opened = ctx.props::<SearchProps>().opened.clone();
    let close: Arc<dyn Fn() + Send + Sync> = {
      let desk = desk.clone();
      Arc::new(move || desk.dialogs.close(&opened))
    };
    let on_open: Arc<dyn Fn(&str) + Send + Sync> = {
      let (desk, close) = (desk.clone(), close.clone());
      Arc::new(move |chat| {
        if let Ok(chat) = chat.parse() {
          close();
          desk.places.go(Place::Chat(chat));
        }
      })
    };
    let text = Signal::new(String::new());
    let said = Said {
      names: Signal::new(BTreeMap::new()),
      ages: Signal::new(BTreeMap::new()),
    };
    let found = found(ctx, &desk, &text, &said);
    let search = search::Search {
      id: "search-chats".into(),
      text,
      found,
      are_chats_disabled: false,
      on_open,
    };
    Self {
      desk,
      search,
      said,
      close,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<SearchProps>().opened.clone();
    let (words, now) = (Words::of(ctx), self.desk.clock.by_the_minute());
    let (names, ages) = self.desk.known.chats().with(|chats| {
      let chats = chats.iter().map(|shown| &shown.chat);
      let of_each = chats.map(|chat| {
        (
          (chat.id, words.chat_name(chat)),
          (chat.id, words.ago(Ago::of(chat.changed, now))),
        )
      });
      of_each.unzip()
    });
    set(&self.said.names, names);
    set(&self.said.ages, ages);
    let search = search::Search {
      are_chats_disabled: self.desk.known.is_away(),
      ..self.search.clone()
    };
    search::over(search, opened.open(), self.close.clone())
  }
}

fn found(ctx: &mut Ctx, desk: &Desk, text: &Signal<String>, said: &Said) -> Memo<Arc<Vec<Found>>> {
  let named = {
    let (chats, settings) = (desk.known.chats().clone(), desk.known.settings().clone());
    let names = said.names.clone();
    ctx.memo(move || {
      let (chats, settings, names) = (chats.get(), settings.get(), names.get());
      let apart = Apart::of(&settings.projects);
      let named = chats
        .iter()
        .filter(|shown| settings.project(&shown.chat.project).is_some())
        .filter_map(|shown| Named::of(shown, &names, &apart));
      Arc::new(named.collect::<Vec<_>>())
    })
  };
  let (desk, text, ages) = (desk.clone(), text.clone(), said.ages.clone());
  ctx.memo(move || {
    let known = &desk.known;
    let (named, place, ages) = (named.get(), desk.places.now().get(), ages.get());
    // `mark` reads these for each chat. If there is none yet, the memo would never hear of them.
    let _marks_go_by = (known.is_away(), known.remembered().seen.get());
    let found = |named: &Named| {
      let chat = &named.shown.chat;
      Found {
        id: chat.id.to_string().into(),
        name: named.name.clone(),
        project: named.project.clone(),
        mark: known.mark(&named.shown),
        is_archived: chat.put_away,
        age: ages.get(&chat.id).map(|age| age.to_string()).unwrap_or_default(),
      }
    };
    let typed = text.with(|text| text.to_lowercase());
    let typed: Vec<&str> = typed.split_whitespace().collect();
    if typed.is_empty() {
      let is_other = |chat: &&Named| !chat.shown.chat.put_away && place != Place::Chat(chat.shown.chat.id);
      return Arc::new(named.iter().filter(is_other).map(found).collect());
    }
    let (mut all, mut within) = (Vec::new(), Vec::new());
    for named in named.iter() {
      match named.has(&typed) {
        Some(At::Beginning) => all.push(found(named)),
        Some(At::Within) => within.push(found(named)),
        None => {}
      }
    }
    all.append(&mut within);
    Arc::new(all)
  })
}

#[derive(PartialEq)]
struct Named {
  shown: Arc<Shown>,
  name: String,
  project: String,
  in_lowercase: String,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum At {
  Beginning,
  Within,
}

impl Named {
  fn of(shown: &Arc<Shown>, names: &BTreeMap<ChatId, Arc<str>>, apart: &Apart<'_>) -> Option<Self> {
    let name = names.get(&shown.chat.id)?.to_string();
    let project = written_out(&apart.name(&shown.chat.project)).into_owned();
    Some(Self {
      shown: shown.clone(),
      in_lowercase: format!("{name}\n{project}").to_lowercase(),
      name,
      project,
    })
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

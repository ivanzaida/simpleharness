use std::sync::Arc;

use simpleharness_link::commands::Whose;
use simpleharness_ui::command_menu::{Command, Ends, Group, Heading, Offers, Takes};
use simpleharness_ui::details::Context;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::usage::Allowance;
use simpleharness_ui::words::split_path;

use super::id_of;
use super::ours::{self, Ours, Stands};
use super::skills::{Skill, Skills};
use crate::chat::models::instead::how_much;
use crate::desk::Desk;
use crate::known::{OpenChat, Room};
use crate::side::details::context::of_chosen;

const FIRST_WITH_MESSAGE: usize = 5;
const FIRST_FOUND: usize = 13;
const MINUTES_OF_A_WEEK: u64 = 7 * 24 * 60;

/// The order counts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
  Whole,
  WholeElsewhere,
  Begins,
  BeginsElsewhere,
  WordOfName,
  WordOfWhatItSays,
}

pub fn offers(words: &Words, desk: &Desk, chat: &OpenChat, letters: &str) -> Offers {
  let stands = Stands::of(desk, chat);
  let used = desk.known.remembered().files_of_skills_used.get();
  let (all, is_asked) = Skills::with(chat).with(|skills| (skills.all().clone(), skills.is_asked()));
  let mut skills: Vec<&Skill> = all.iter().collect();
  // One that cannot be used stands below all others, and only then it counts which was used last.
  skills.sort_by_key(|skill| {
    let last = used.iter().position(|used| *used == skill.offered.file);
    (!skill.can_be_used(), last.unwrap_or(usize::MAX))
  });
  let ours = Rows {
    words,
    desk,
    chat,
    stands: &stands,
  };
  let groups = match letters {
    "" => without_letters(&ours, &skills),
    letters => vec![Group {
      heading: None,
      commands: with_letters(&ours, &skills, &letters.to_lowercase()),
      shown_at_first: FIRST_FOUND,
    }],
  };
  let is_empty = groups.iter().all(|group| group.commands.is_empty());
  Offers {
    is_only_elsewhere: is_empty && !is_asked && ours::ONLY_ELSEWHERE.contains(&&*letters.to_lowercase()),
    groups,
    is_reading: is_asked,
  }
}

fn without_letters(ours: &Rows, skills: &[&Skill]) -> Vec<Group> {
  let own = ours::WITH_MESSAGE.map(|own| (ours.stands.why_not(own).is_some(), ours.of(own, None)));
  let (grey, own): (Vec<_>, Vec<_>) = own.into_iter().partition(|(is_grey, _)| *is_grey);
  let skills = skills.iter().map(|skill| of_skill(ours.words, skill));
  let own = own.into_iter().map(|(_, row)| row);
  let grey = grey.into_iter().map(|(_, row)| row);
  let right_away = ours::RIGHT_AWAY.map(|own| ours.of(own, None));
  vec![
    Group {
      heading: Some(Heading::WithMessage),
      commands: own.chain(skills).chain(grey).collect(),
      shown_at_first: FIRST_WITH_MESSAGE,
    },
    Group {
      heading: Some(Heading::RightAway),
      commands: right_away.into(),
      shown_at_first: ours::FIRST_RIGHT_AWAY,
    },
  ]
}

fn with_letters(ours: &Rows, skills: &[&Skill], letters: &str) -> Vec<Command> {
  let is_meant_and_grey = ours::all().any(|own| own.name() == letters && ours.stands.why_not(own).is_some());
  // Else Enter would take a skill of the same name.
  let skills = skills
    .iter()
    .filter(|skill| !is_meant_and_grey || skill.name_in_small != letters);
  let is_called_like_ours = |skill: &&&Skill| ours::all().any(|own| own.name() == skill.name_in_small);
  let (called_like_ours, others): (Vec<_>, Vec<_>) = skills.partition(is_called_like_ours);
  let mut found: Vec<(Place, Command)> = Vec::new();
  let of_ours = |own: &Ours| {
    let elsewhere = own.names_elsewhere().iter().find(|name| name.starts_with(letters));
    let place = place(letters, own.name(), elsewhere.copied(), || {
      own.says(ours.words).to_lowercase()
    })?;
    let elsewhere = elsewhere.filter(|_| matches!(place, Place::WholeElsewhere | Place::BeginsElsewhere));
    Some((place, ours.of(*own, elsewhere.copied())))
  };
  let of_skills = |skill: &&Skill| {
    let place = place(letters, &skill.name_in_small, None, || &*skill.says_in_small)?;
    Some((place, of_skill(ours.words, skill)))
  };
  found.extend(ours::WITH_MESSAGE.iter().filter_map(of_ours));
  found.extend(others.into_iter().filter_map(of_skills));
  found.extend(ours::RIGHT_AWAY.iter().filter_map(of_ours));
  found.extend(called_like_ours.into_iter().filter_map(of_skills));
  found.sort_by_key(|(place, _)| *place);
  // Whoever has written the whole name of one that is grey means that one, and Enter is not to take another.
  let is_meant = found.first().is_some_and(|(place, command)| {
    let is_whole = matches!(place, Place::Whole | Place::WholeElsewhere);
    is_whole && !command.can_be_taken()
  });
  let found = found
    .into_iter()
    .filter(|(place, _)| !is_meant || *place == Place::Whole || *place == Place::WholeElsewhere);
  found.map(|(_, command)| command).collect()
}

fn place<S: AsRef<str>>(letters: &str, name: &str, elsewhere: Option<&str>, says: impl FnOnce() -> S) -> Option<Place> {
  let has_word = |text: &str| {
    let mut words = text.split(|sign: char| !sign.is_alphanumeric());
    words.any(|word| word.starts_with(letters))
  };
  if name == letters {
    Some(Place::Whole)
  } else if elsewhere == Some(letters) {
    Some(Place::WholeElsewhere)
  } else if name.starts_with(letters) {
    Some(Place::Begins)
  } else if elsewhere.is_some() {
    Some(Place::BeginsElsewhere)
  } else if has_word(name) {
    Some(Place::WordOfName)
  } else {
    has_word(says().as_ref()).then_some(Place::WordOfWhatItSays)
  }
}

struct Rows<'r> {
  words: &'r Words,
  desk: &'r Desk,
  chat: &'r OpenChat,
  stands: &'r Stands,
}

impl Rows<'_> {
  fn of(&self, ours: Ours, found_by: Option<&str>) -> Command {
    let ends = match (self.stands.why_not(ours), found_by) {
      (Some(why), _) => Ends::WhyNot(why.says(self.words)),
      (None, Some(found_by)) => Ends::Says(found_by.into()),
      (None, None) => self.ends(ours),
    };
    Command {
      id: ours.name().into(),
      symbol: ours.symbol(),
      name: ours.name().into(),
      says: ours.says(self.words),
      ends,
      takes: ours.takes(),
    }
  }

  fn ends(&self, ours: Ours) -> Ends {
    if let Some(keys) = ours.keys() {
      return Ends::Keys(self.words.t(keys));
    }
    let says = match ours {
      Ours::Compact => self.context(),
      Ours::Usage => self.usage(),
      _ => None,
    };
    says.map_or(Ends::Nothing, Ends::Says)
  }

  fn context(&self) -> Option<Arc<str>> {
    let held = of_chosen(&self.desk.known, self.chat)?;
    let percent = Context::percent(held.holds, held.fits);
    Some(self.words.t_args("slash.context", [("percent", percent)]))
  }

  fn usage(&self) -> Option<Arc<str>> {
    let (known, with) = (&self.desk.known, self.chat.goes_with()?);
    let room = known.room(&with.account, known.model_of(&with).as_deref())?;
    let of_the_week = match &room {
      Room::Within(Allowance::Limit(limit)) if limit.minutes == Some(MINUTES_OF_A_WEEK) && limit.only_for.is_none() => {
        limit.percent_used
      }
      _ => None,
    };
    Some(match of_the_week {
      Some(percent) => self.words.t_args("slash.week", [("percent", percent)]),
      None => how_much(self.words, &self.desk.clock, &room),
    })
  }
}

fn of_skill(words: &Words, skill: &Skill) -> Command {
  let offered = &skill.offered;
  let ends = match (&offered.why_not, &offered.whose) {
    (Some(why), _) => Ends::WhyNot(words.told(why)),
    _ if offered.has_commands => Ends::Says(words.t("slash.commands_not_run")),
    (None, Whose::Project) => Ends::Says(words.t("slash.project")),
    (None, Whose::Person) => Ends::Says(words.t("slash.yours")),
    (None, Whose::Above(folder)) => {
      let (name, _) = split_path(folder);
      Ends::Named(words.t_args("slash.above", [("folder", name)]))
    }
  };
  Command {
    id: id_of(&skill.command()),
    symbol: "sparkles",
    name: offered.name.as_str().into(),
    says: offered.description.as_str().into(),
    ends,
    takes: Takes::Stands,
  }
}

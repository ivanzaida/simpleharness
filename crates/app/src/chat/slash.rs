mod acts;
mod found;
mod ours;
mod picked;
mod skills;

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use simpleharness_link::chat::Now;
use simpleharness_link::commands::Command;
use simpleharness_link::messages::{Refusal, Shown};
use simpleharness_link::visible::seen;
use simpleharness_ui::command_menu::{Offers, Takes};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::message_box::{Commands, Counts, Edit};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::slash;
use tokio::runtime::Handle;

use self::ours::{Ours, Stands};
use self::skills::{Skill, Skills};
use crate::chat::attached::queue::is_on_its_way;
use crate::chat::message_box::just_put::is_put;
use crate::desk::Desk;
use crate::known::{Draft, Known, OpenChat};

/// A chat is in the list from the moment its first message is on its way.
pub fn has_begun(listed: &Shown) -> bool {
  let chat = &listed.chat;
  !chat.title.is_empty() || chat.now != Now::Idle || chat.ended.is_some()
}

struct Meant {
  until_byte: usize,
  what: What,
}

enum What {
  Ours(Ours),
  Skill(Command),
}

impl What {
  fn command(self) -> Option<Command> {
    match self {
      Self::Ours(ours) => ours.command(),
      Self::Skill(skill) => Some(skill),
    }
  }
}

/// One that was picked comes first, for two can be called the same. By hand no skill takes the name of one of ours, but that
/// of what is only called so elsewhere.
fn meant(text: &str, picked: Option<&Command>, skills: &[Skill]) -> Option<Meant> {
  let until = |name: &str| slash::written(text, name).map(|at| at.end);
  let picked = picked.filter(|picked| matches!(picked, Command::Skill { .. } | Command::Script { .. }));
  let picked = picked.and_then(|picked| Some((until(picked.name())?, What::Skill(picked.clone()))));
  let of_ours = || ours::all().find_map(|ours| Some((until(ours.name())?, What::Ours(ours))));
  let of_skills = || {
    let usable = skills.iter().filter(|skill| skill.can_be_used());
    let written = usable.filter_map(|skill| Some((until(&skill.offered.name)?, skill)));
    let longest = written.rev().max_by_key(|(until, _)| *until);
    longest.map(|(until, skill)| (until, What::Skill(skill.command())))
  };
  let of_others = || {
    ours::all().find_map(|ours| {
      let mut names = ours.names_elsewhere().iter();
      Some((names.find_map(|name| until(name))?, What::Ours(ours)))
    })
  };
  slash::begins_at(text)?;
  let (until_byte, what) = picked.or_else(of_ours).or_else(of_skills).or_else(of_others)?;
  Some(Meant { until_byte, what })
}

fn is_plan(text: &str, picked: Option<&Command>) -> bool {
  let meant = meant(text, picked, &[]);
  matches!(meant.map(|meant| meant.what), Some(What::Ours(Ours::Plan)))
}

pub fn plans_first(chat: &OpenChat) -> bool {
  let draft = chat.in_box();
  let picked = draft.picked.get();
  draft.text.with(|text| is_plan(text, picked.as_ref()))
}

/// The runner knows a command only by its own name.
pub fn as_sent(chat: &OpenChat, draft: &Draft) -> (String, Option<Command>) {
  let text = draft.text.get_untracked();
  let picked = draft.picked.get_untracked();
  let skills = Skills::with(chat).with_untracked(|skills| skills.all().clone());
  let Some(Meant { until_byte, what }) = meant(&text, picked.as_ref(), &skills) else {
    return (text, None);
  };
  match what.command() {
    Some(command) => {
      let whole = format!("{}{}{}", slash::SIGN, command.name(), &text[until_byte..]);
      (whole, Some(command))
    }
    None => (text, None),
  }
}

pub enum Starts {
  /// The words behind its name.
  Script(Range<usize>),
  /// Also if it will turn out that it starts none.
  MaybeScript(Range<usize>),
  NoScript,
}

/// As [`as_sent`] will have it.
pub fn starts(chat: &OpenChat, draft: &Draft) -> Starts {
  let (text, picked) = (draft.text.get_untracked(), draft.picked.get_untracked());
  let folder = chat.works_in_untracked();
  let words = |from: usize| (!text[from..].trim().is_empty()).then_some(from..text.len());
  Skills::with(chat).with_untracked(|skills| {
    let here = skills.in_folder(folder.as_ref());
    let meant = meant(&text, picked.as_ref(), here.map_or(&[], |all| &**all));
    let words = match &meant {
      Some(Meant {
        until_byte,
        what: What::Skill(Command::Script { .. }),
      }) => return words(*until_byte).map_or(Starts::NoScript, Starts::Script),
      Some(_) => None,
      None if here.is_some() && !skills.is_asked() => None,
      None => slash::begins_at(&text).and_then(|at| {
        let name = text[at..].find(char::is_whitespace)?;
        (name > slash::SIGN.len_utf8()).then(|| words(at + name))?
      }),
    };
    words.map_or(Starts::NoScript, Starts::MaybeScript)
  })
}

pub fn asks_what_is_offered(known: &Known, runtime: &Handle, chat: &OpenChat) {
  skills::ask_on(known, runtime, chat, true);
}

pub fn asks_for_the_goal(chat: &OpenChat) -> bool {
  let draft = chat.in_box_untracked();
  let picked = draft.picked.get_untracked();
  let has_goal = chat.goal.with_untracked(Option::is_some);
  has_goal
    && draft.text.with_untracked(|text| {
      let goal = meant(text, picked.as_ref(), &[]).filter(|meant| matches!(meant.what, What::Ours(Ours::Goal)));
      goal.is_some_and(|goal| seen(&text[goal.until_byte..]).all(char::is_whitespace))
    })
}

/// What was picked in one project is in another only if its list says so. By its name alone it can be one of ours as well.
fn has_picked_elsewhere(chat: &OpenChat) -> bool {
  let draft = chat.in_box_untracked();
  let stands = |picked: Command| {
    let is_written = |text: &String| slash::written(text, picked.name()).is_some();
    matches!(picked, Command::Skill { .. } | Command::Script { .. }) && draft.text.with_untracked(is_written)
  };
  skills::may_be_of_another_project(chat) && draft.picked.get_untracked().is_some_and(stands)
}

/// While the list of the skills is awaited, nobody can say whether a name that is written is one of them.
pub fn is_unsure(desk: &Desk, chat: &OpenChat) -> Option<impl Future<Output = ()> + Send + use<>> {
  let (draft, is_from_elsewhere) = (chat.in_box_untracked(), has_picked_elsewhere(chat));
  let picked = draft.picked.get_untracked();
  let is_open = draft.text.with_untracked(|text| {
    let behind = slash::begins_at(text).map(|at| &text[at + slash::SIGN.len_utf8()..]);
    let is_a_name = behind.is_some_and(|behind| behind.starts_with(|next: char| !next.is_whitespace()));
    is_a_name && meant(text, picked.as_ref(), &[]).is_none()
  });
  if !is_open && !is_from_elsewhere {
    return None;
  }
  skills::ask(desk, chat, true);
  let skills = Skills::with(chat);
  let is_known = skills.with_untracked(|skills| {
    let is_one = |text: &String| {
      let meant = meant(text, None, skills.all());
      matches!(meant.map(|meant| meant.what), Some(What::Skill(_)))
    };
    !skills.is_asked() || !is_from_elsewhere && draft.text.with_untracked(is_one)
  });
  (!is_known).then(|| skills::once_told(chat))
}

/// The list could not be had, so what was picked would go with the file of the project before.
pub fn cannot_go(chat: &OpenChat) -> Option<Refusal> {
  has_picked_elsewhere(chat).then(|| skills::refused(chat))?
}

/// With what was not sent and with what is pasted no menu opens, and still it counts.
pub fn knows_what_is_written(desk: &Desk, chat: &OpenChat) -> impl Fn() + Send + Sync + use<> {
  let (desk, chat, was_one) = (desk.clone(), chat.clone(), AtomicBool::new(false));
  move || {
    // A list that could not be had is asked for again once the next runner is there.
    desk.known.connection().with(|_| ());
    let (draft, project) = (chat.in_box(), chat.works_in());
    let is_one = draft.text.with(|text| slash::begins_at(text).is_some());
    let is_new = !was_one.swap(is_one, Ordering::Relaxed);
    if is_one && project.is_some() {
      skills::ask(&desk, &chat, !is_new);
    }
  }
}

pub struct OfChat {
  desk: Desk,
  chat: OpenChat,
  words: Words,
}

impl OfChat {
  pub fn new(desk: &Desk, chat: &OpenChat, words: Words) -> Self {
    Self {
      desk: desk.clone(),
      chat: chat.clone(),
      words,
    }
  }

  fn picked(&self) -> Signal<Option<Command>> {
    self.chat.in_box_untracked().picked
  }
}

impl Commands for OfChat {
  fn looks_again(&self) {
    skills::ask(&self.desk, &self.chat, false);
  }

  fn offers(&self, ctx: &mut Ctx, letters: &str) -> Offers {
    found::offers(&Words::of(ctx), &self.desk, &self.chat, letters)
  }

  fn counts(&self, text: &str) -> Option<Counts> {
    let (picked, stands) = (self.chat.in_box().picked.get(), Stands::of(&self.desk, &self.chat));
    let skills = Skills::with(&self.chat).with(|skills| skills.all().clone());
    let Meant { until_byte, what } = meant(text, picked.as_ref(), &skills)?;
    Some(match what {
      What::Ours(ours) => Counts {
        id: ours.name().into(),
        until_byte,
        takes: match ours.command() {
          Some(_) => Takes::Stands,
          None => ours.takes(),
        },
        // By itself it puts the goal of this chat into the box.
        needs_words: ours == Ours::Plan || ours == Ours::Goal && self.chat.goal.with(Option::is_none),
        hint: None,
        note: (ours == Ours::Goal).then(|| self.words.t("slash.goal")),
        is_possible: stands.why_not(ours).is_none(),
      },
      What::Skill(skill) => Counts {
        id: id_of(&skill),
        until_byte,
        takes: Takes::Stands,
        needs_words: false,
        hint: if matches!(&skill, Command::Script { .. })
          && &text[until_byte..] == " "
          && picked.as_ref() == Some(&skill)
        {
          skills
            .iter()
            .find(|s| s.command() == skill && !s.offered.input.is_empty())
            .map(|s| s.offered.input.as_str().into())
        } else {
          None
        },
        note: None,
        is_possible: true,
      },
    })
  }

  fn why_not(&self, ctx: &mut Ctx, id: &str) -> Option<Arc<str>> {
    let ours = ours::all().find(|ours| ours.name() == id)?;
    let why_not = Stands::of(&self.desk, &self.chat).why_not(ours)?;
    Some(why_not.says(&Words::of(ctx)))
  }

  fn becomes(&self, _: &str) -> Arc<str> {
    is_put(&self.desk.clock, &self.chat);
    self.words.t("details.request_for_instructions")
  }

  fn is_taken(&self, id: &str) {
    if let Some(ours) = ours::all().find(|ours| ours.name() == id) {
      set(&self.picked(), None);
      return acts::acts(&self.desk, &self.chat, ours);
    }
    let skills = Skills::with(&self.chat).with_untracked(|skills| skills.all().clone());
    let picked = skills.iter().map(Skill::command).find(|skill| *id_of(skill) == *id);
    set(&self.picked(), picked);
  }

  fn lets_enter_act(&self) -> bool {
    !is_on_its_way(&self.chat)
  }

  fn hears_edit(&self, edit: &Edit<'_>) {
    picked::hears_edit(&self.chat, edit);
  }
}

/// By its file, for two can be called the same.
fn id_of(skill: &Command) -> Arc<str> {
  let (Command::Skill { file, .. } | Command::Script { file, .. }) = skill else {
    return skill.name().into();
  };
  format!("skill:{file}").into()
}

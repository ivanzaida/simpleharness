use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Ref, Signal};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Shown};
use simpleharness_link::settings::{Change, KeptSecret, Settings};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{card, folding, row};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::split_path;

use super::all::{id_in_list, of_all};
use super::fold_in;
use crate::closing::with_state;
use crate::computers::names;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Busy;
use crate::place::{Opened, Page, Place};
use crate::way::Computer;

const FIRST: usize = 3;

type Chats = Arc<[Arc<Shown>]>;

#[derive(Clone, PartialEq)]
pub struct RemoveProjectProps {
  pub opened: Opened,
  pub project: String,
}

/// A folder of the project that the dialog was opened for, and of the computer that has it.
#[derive(Clone, PartialEq)]
struct At {
  desk: Desk,
  folder: Arc<str>,
}

pub struct RemoveProject {
  desk: Desk,
  places: Vec<At>,
  chats: Signal<Chats>,
  has_all: Signal<bool>,
  was_busy: Ref<bool>,
  removing: Errand,
  before: Ref<Chats>,
}

impl Component for RemoveProject {
  type Props = RemoveProjectProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let project = ctx.props::<RemoveProjectProps>().project.clone();
    let places = places(&desk, &project);
    let chats = ctx.signal(Chats::default());
    ctx.on_effect({
      let (places, chats) = (places.clone(), chats.clone());
      move || {
        let can_be = places.iter().any(At::is_reached);
        let places = places.iter().filter(|at| at.is_reached() || !can_be);
        let own = places.flat_map(|at| at.chats().iter().cloned().collect::<Vec<_>>());
        set(&chats, own.collect());
      }
    });
    Self {
      desk,
      places,
      chats,
      has_all: ctx.signal(false),
      was_busy: ctx.create_ref(false),
      removing: Errand::default(),
      before: ctx.create_ref(Chats::default()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RemoveProjectProps { opened, project } = ctx.props::<RemoveProjectProps>().clone();
    let words = Words::of(ctx);
    let (chats, is_removing) = (self.chats.get(), self.removing.is_busy());
    // Its chats are stopped before the runner answers, and the question would change under the eyes of the person.
    let chats = if is_removing { self.before.get() } else { chats };
    let (reached, away): (Vec<&At>, Vec<&At>) = self.places.iter().partition(|at| at.is_reached());
    let is_away = reached.is_empty();
    // What ran in a runner went with it.
    let running = chats.iter().filter(|_| !is_away);
    let busy = running.filter_map(|shown| Some((Busy::of(shown)?, shown)));
    let mut busy: Vec<_> = busy.collect();
    busy.sort_by_key(|(busy, _)| *busy);
    // Once "Cancel" is the white button it stays that, or "Remove" could take its place under the pointer.
    self.was_busy.update(|was_busy| *was_busy |= !busy.is_empty());
    let is_careful = self.was_busy.get();

    let asked_about = if is_away { &away } else { &reached };
    let secrets = asked_about.iter().map(|at| at.secrets()).sum::<usize>();
    let stays = words.t("sidebar.remove.stays");
    let stays = match stops(&words, &busy) {
      Some(stops) => format!("{stops} {stays}"),
      None => stays.to_string(),
    };
    let label = match busy.is_empty() {
      true => words.t("common.remove"),
      false => words.t("sidebar.remove.stop_and_remove"),
    };
    let cancel = words.t("common.cancel");
    let (cancel, remove) = match is_careful {
      true => (main(&cancel), quiet(&label)),
      false => (quiet(&cancel), main(&label)),
    };
    let (dialogs, closes) = (self.desk.dialogs.clone(), opened.clone());
    let presses = self.desk.keys.presses();
    let cancel = cancel
      .id("cancel")
      .on_click(presses.once("cancel", move || dialogs.close(&closes)));
    let remove = remove
      .id("remove")
      .loading(is_removing)
      .disabled(is_away)
      .on_click(presses.once("remove", self.removes(&opened)));
    let card = self.card(ctx, &project, &chats, &busy);
    question(ctx, &opened, &words.t("sidebar.remove.heading"))
      .id("remove-project")
      .child(card)
      .children(
        self
          .on_which(&words, &reached, &away)
          .map(|on| says(&on).id("on-which")),
      )
      .child(says(&stays))
      .children((secrets > 0).then(|| says(&words.t_count("sidebar.remove.secrets_go", secrets)).id("secrets-go")))
      .children(self.removing.refused().map(|why| refused(&words.told(&why.told))))
      .footer(buttons(match is_careful {
        true => [remove, cancel],
        false => [cancel, remove],
      }))
  }
}

impl RemoveProject {
  fn card(&self, ctx: &mut Ctx, project: &str, chats: &[Arc<Shown>], busy: &[(Busy, &Arc<Shown>)]) -> Column {
    let (words, (name, folder)) = (Words::of(ctx), split_path(project));
    let heading = row(&written_out(name)).symbol("folder").note(&*many(&words, chats));
    let heading = match folder.is_empty() {
      true => heading,
      false => heading.detail(&*written_out(folder)),
    };
    let busy = busy.iter().map(|(busy, shown)| {
      let row = row(&words.chat_name(&shown.chat)).key(shown.chat.id.to_string());
      Element::from(with_state(row, *busy, &words))
    });
    let busy: Vec<_> = busy.collect();
    let busy = (!busy.is_empty()).then(|| folding(ctx, "remove-project-more", &self.has_all, FIRST, busy));
    card()
      .spacing(Space::Xxs)
      .child(heading)
      .with_children(busy.map(|busy| busy.spacing(Space::Xxs)))
  }

  /// `None` if nobody could think of another computer.
  fn on_which(&self, words: &Words, reached: &[&At], away: &[&At]) -> Option<String> {
    let is_only_here = self.places.iter().all(|at| at.desk.computer == Computer::THIS);
    if is_only_here {
      return None;
    }
    let names = |places: &[&At]| names::names(words, places.iter().map(|at| &at.desk));
    let goes = match reached {
      [] => None,
      [_] => Some("computers.remove.only_there"),
      _ => Some("computers.remove.from"),
    };
    let goes = goes.map(|key| words.t_args(key, [("computers", names(reached))]));
    let stays = (!away.is_empty()).then(|| words.t_args("computers.remove.stays_on", [("computers", names(away))]));
    let both: Vec<_> = goes.into_iter().chain(stays).collect();
    Some(both.join(" "))
  }

  fn removes(&self, opened: &Opened) -> impl Fn() + Send + Sync + use<> {
    let (desk, removing) = (self.desk.clone(), self.removing.clone());
    let (chats, before) = (self.chats.clone(), self.before.clone());
    let (opened, places) = (opened.clone(), self.places.clone());
    move || {
      before.set(chats.get_untracked());
      let reached: Vec<At> = places.iter().filter(|at| at.is_reached()).cloned().collect();
      let removes = async move {
        for At { desk, folder } in reached {
          // The one before can have been the last that it worked on.
          let is_gone = |settings: &Arc<Settings>| settings.project(&folder).is_none();
          if desk.known.settings().with_untracked(is_gone) {
            continue;
          }
          let id = id_in_list(&desk, &folder);
          let remove = Ask::Change(Change::RemoveProject(folder.to_string()));
          desk.known.ask(remove).await?;
          forget(&desk, &folder, &id);
        }
        Ok(())
      };
      let (shows, opened) = (desk.clone(), opened.clone());
      removing.run(&desk, removes, move |()| shows.dialogs.close(&opened));
    }
  }
}

impl At {
  fn is_reached(&self) -> bool {
    self.desk.known.has_begun().get() && !self.desk.known.is_away()
  }

  fn chats(&self) -> Chats {
    let all = self.desk.known.chats().get();
    let own = all.iter().filter(|shown| *shown.chat.project == *self.folder);
    own.map(|shown| self.desk.known.with_its_terminal(shown)).collect()
  }

  fn secrets(&self) -> usize {
    self.desk.known.settings().with(|settings| {
      let own = |secret: &&KeptSecret| secret.project.as_deref() == Some(&self.folder);
      settings.secrets.iter().filter(own).count()
    })
  }
}

fn places(desk: &Desk, folder: &str) -> Vec<At> {
  let desks = desk.all();
  let projects = of_all(&desks);
  let Some(project) = projects.iter().find(|own| own.is_at(desk.computer, folder)) else {
    let (desk, folder) = (desk.clone(), folder.into());
    return vec![At { desk, folder }];
  };
  let places = project.places.iter().filter_map(|place| {
    let desk = desks.iter().find(|desk| desk.computer == place.on)?.clone();
    let folder = place.folder.clone();
    Some(At { desk, folder })
  });
  places.collect()
}

fn forget(desk: &Desk, removed: &str, id: &str) {
  let chats = desk.known.chats().get_untracked();
  let own = chats.iter().filter(|shown| shown.chat.project == removed);
  let own: BTreeSet<ChatId> = own.map(|shown| shown.chat.id).collect();
  desk.places.forget(|place| match place {
    Place::Chat(chat) => own.contains(chat),
    Place::NewChat { project } => project.as_deref() == Some(removed),
    Place::Settings(Page::Project(project)) => project == removed,
    Place::Settings(_) => false,
  });
  fold_in(&desk.all()[0].known.remembered().folded, id, false);
}

fn many(words: &Words, chats: &[Arc<Shown>]) -> Arc<str> {
  let archived = chats.iter().filter(|shown| shown.chat.put_away).count();
  match (chats.len() - archived, archived) {
    (0, 0) => words.t("sidebar.remove.no_chats"),
    (0, archived) => words.t_count("sidebar.remove.only_archived", archived),
    (chats, 0) => words.t_count("sidebar.remove.chats", chats),
    (chats, archived) => {
      let archived = [("archived", words.number(archived))];
      words.t_count_args("sidebar.remove.chats_and_archived", chats, archived)
    }
  }
}

fn stops(words: &Words, busy: &[(Busy, &Arc<Shown>)]) -> Option<Arc<str>> {
  match busy {
    [] => None,
    [(Busy::Runs(commands), _)] => {
      let commands = usize::try_from(*commands).unwrap_or(usize::MAX);
      Some(words.t_count("sidebar.remove.stops_commands", commands))
    }
    [_] => Some(words.t("sidebar.remove.stops_agent")),
    _ => Some(words.t("sidebar.remove.stops_all")),
  }
}

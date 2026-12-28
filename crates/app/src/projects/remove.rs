use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref, Signal};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Shown};
use simpleharness_link::settings::{Change, KeptSecret};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{card, folding, row};
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::split_path;

use super::fold;
use crate::closing::with_state;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Busy;
use crate::place::{Opened, Page, Place};

const FIRST: usize = 3;

type Chats = Arc<[Arc<Shown>]>;

#[derive(Clone, PartialEq)]
pub struct RemoveProjectProps {
  pub opened: Opened,
  pub project: String,
}

pub struct RemoveProject {
  desk: Desk,
  chats: Memo<Chats>,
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
    let all = desk.known.chats().clone();
    Self {
      desk,
      chats: ctx.memo(move || {
        all.with(|all| {
          all
            .iter()
            .filter(|shown| shown.chat.project == project)
            .cloned()
            .collect()
        })
      }),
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
    let is_away = self.desk.known.is_away();
    // What ran in a runner went with it.
    let running = chats.iter().filter(|_| !is_away);
    let busy = running.filter_map(|shown| Some((Busy::of(shown)?, shown)));
    let mut busy: Vec<_> = busy.collect();
    busy.sort_by_key(|(busy, _)| *busy);
    // Once "Cancel" is the white button it stays that, or "Remove" could take its place under the pointer.
    self.was_busy.update(|was_busy| *was_busy |= !busy.is_empty());
    let is_careful = self.was_busy.get();

    let secrets = self.desk.known.settings().with(|settings| {
      let own = |secret: &&KeptSecret| secret.project.as_deref() == Some(&project);
      settings.secrets.iter().filter(own).count()
    });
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
      .on_click(presses.once("remove", self.removes(&opened, &project)));
    let card = self.card(ctx, &project, &chats, &busy);
    question(ctx, &opened, &words.t("sidebar.remove.heading"))
      .id("remove-project")
      .child(card)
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

  fn removes(&self, opened: &Opened, project: &str) -> impl Fn() + Send + Sync + use<> {
    let (desk, removing) = (self.desk.clone(), self.removing.clone());
    let (chats, before) = (self.chats.clone(), self.before.clone());
    let (opened, project) = (opened.clone(), project.to_owned());
    move || {
      before.set(chats.get());
      let remove = Ask::Change(Change::RemoveProject(project.clone()));
      let (shows, opened, project) = (desk.clone(), opened.clone(), project.clone());
      removing.ask(&desk, remove, move |_| {
        forget(&shows, &project);
        shows.dialogs.close(&opened);
      });
    }
  }
}

fn forget(desk: &Desk, removed: &str) {
  let chats = desk.known.chats().get_untracked();
  let own = chats.iter().filter(|shown| shown.chat.project == removed);
  let own: BTreeSet<ChatId> = own.map(|shown| shown.chat.id).collect();
  desk.places.forget(|place| match place {
    Place::Chat(chat) => own.contains(chat),
    Place::NewChat { project } => project.as_deref() == Some(removed),
    Place::Settings(Page::Project(project)) => project == removed,
    Place::Settings(_) => false,
  });
  fold(desk, removed, false);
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

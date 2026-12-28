mod proposed;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Ref;
use lurq::node::Element;
use simpleharness_link::approval::FileChange;
use simpleharness_link::changes::{Edited, Lines};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::visible::written_out;
use simpleharness_ui::diff::{Diff, Shown};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{File, Item, List, Picked, Room, Says, nothing, pane};
use simpleharness_ui::words::split_path;

pub use self::proposed::Proposed;
use crate::chat::asking::asked_by;
use crate::desk::Desk;
use crate::known::{OpenChat, Opening};
use crate::place::Pane;
use crate::side::panes::{Following, Got, OnePaneProps, Top};
use crate::side::worktree::folder_within;

type OnPress = Arc<dyn Fn(Picked<Arc<str>>) + Send + Sync>;

fn all_lines(lines: impl Iterator<Item = Lines>) -> Lines {
  lines.fold(Lines::default(), |all, lines| Lines {
    added: all.added + lines.added,
    removed: all.removed + lines.removed,
  })
}

/// A path is there as long as it is chosen, also if its file has moved on since.
fn now_at<'a>(files: &'a [Arc<Edited>], path: &str) -> Option<&'a Arc<Edited>> {
  let is_there = files.iter().find(|file| file.path == path);
  is_there.or_else(|| files.iter().find(|file| file.from.as_deref() == Some(path)))
}

pub struct Changes {
  top: Top,
  /// It stays also when it is no longer in the list.
  chosen_by_itself: Ref<Option<String>>,
  on_press: OnPress,
}

impl Changes {
  fn chosen(&self, wanted: Option<String>, files: &[Arc<Edited>]) -> Option<String> {
    if wanted.is_some() {
      self.chosen_by_itself.set(None);
      return wanted;
    }
    let before = self.chosen_by_itself.get();
    let chosen = before.or_else(|| files.first().map(|file| file.path.clone()));
    self.chosen_by_itself.set(chosen.clone());
    chosen
  }
}

impl Component for Changes {
  type Props = OnePaneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let number = ctx.props::<OnePaneProps>().chat.number.clone();
    let known = desk.known.clone();
    ctx.on_effect(move || {
      if let Some(chat) = number.get() {
        let runner = known.clone();
        known.spawn(async move {
          let _ = runner.ask(Ask::RefreshChanges(chat)).await;
        });
      }
    });
    Self {
      top: Top::new(&desk, &ctx.props::<OnePaneProps>().open.pane),
      chosen_by_itself: ctx.create_ref(None),
      on_press: Arc::new(move |picked| {
        if let Picked::Chosen(path) = picked {
          let file = Some(path.to_string());
          desk.side.open(Pane::Changes { file });
        }
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePaneProps>().clone();
    let words = Words::of(ctx);
    let chat = &props.chat;
    let wanted = match &props.open.pane {
      Pane::Changes { file } => file.clone(),
      _ => None,
    };
    let (files, is_read) = (chat.files.get(), chat.opening.get() == Opening::There);
    let chosen = self.chosen(wanted, &files);
    let chosen = chosen.map(|path| match now_at(&files, &path) {
      Some(file) => (Arc::from(&*file.path), file.from.as_deref().map(Arc::from)),
      None => (Arc::from(path), None),
    });

    let rows: Vec<_> = files.iter().map(|file| Listed(row(&words, chat, file))).collect();
    let note = (!rows.is_empty()).then(|| words.t_count("panes.files", rows.len()).to_string());
    let lines = all_lines(files.iter().filter_map(|file| file.lines));
    let mut pane = pane(self.top.heading(&props, &words.t("panes.changes"), note, Some(lines)));
    if !rows.is_empty() {
      pane = pane.list(List {
        id: "changed-file".into(),
        label: words.t("panes.changed_files"),
        items: rows.into(),
        chosen: chosen.as_ref().map(|(path, _)| Arc::clone(path)),
        is_whole: false,
        on_press: self.on_press.clone(),
      });
    }
    match chosen {
      Some((path, moved_from)) => {
        let key = path.to_string();
        let chat = chat.clone();
        pane.below(ctx.mount_keyed::<Change>(&key, ChangeProps { chat, path, moved_from }))
      }
      None if is_read => pane.empty(&words.t("panes.no_changes")),
      None => pane,
    }
  }
}

#[derive(Clone, PartialEq)]
struct Listed(File);

impl Item for Listed {
  type Key = Arc<str>;

  fn key(&self) -> Self::Key {
    self.0.key()
  }

  fn says(&self, room: Room, words: &Words) -> Says {
    self.0.on_disk(room, words)
  }
}

fn row(words: &Words, chat: &OpenChat, edited: &Edited) -> File {
  let (agent, instead_of_folder) = (edited.who.agent.as_str(), folder_within(&edited.path));
  let by = match &instead_of_folder {
    // Two helpers of the same agent can have changed the same file, each its own.
    Some(_) => asked_by(words, chat, &edited.who).map(Into::into),
    None => words.asked_by(&edited.who),
  };
  File {
    path: edited.path.as_str().into(),
    instead_of_folder,
    from: edited.from.as_deref().map(Arc::from),
    how: edited.how,
    lines: edited.lines,
    applied_by: (!agent.is_empty()).then(|| by.unwrap_or_else(|| agent.into())),
  }
}

#[derive(Clone, PartialEq)]
struct ChangeProps {
  chat: OpenChat,
  path: Arc<str>,
  moved_from: Option<Arc<str>>,
}

struct Change {
  following: Following<Option<Arc<FileChange>>>,
  shown: Shown,
}

impl Component for Change {
  type Props = ChangeProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, ChangeProps { chat, path, .. }) = (Desk::of(ctx), ctx.props::<ChangeProps>().clone());
    let ask = {
      let chat = chat.clone();
      move || {
        let (chat, path) = (chat.number.get_untracked()?, path.to_string());
        Some(Ask::FileChange { chat, path })
      }
    };
    let read = |reply| match reply {
      Reply::FileChange(change) => Some(change.map(Arc::new)),
      _ => None,
    };
    Self {
      following: Following::begin(ctx, &desk, &chat, ask, read),
      shown: Shown::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ChangeProps { path, moved_from, .. } = ctx.props::<ChangeProps>().clone();
    match self.following.got.get() {
      Got::NotYet => Column::new().into(),
      Got::Is(Some(change)) => Element::from(Diff {
        id: "chosen-change".into(),
        label: written_out(&path).into(),
        change,
        moved_from,
        is_proposed: false,
        shown: self.shown.clone(),
      }),
      Got::Is(None) => {
        let file = written_out(split_path(&path).0);
        nothing(&Words::of(ctx).t_args("panes.as_it_was", [("file", &*file)]))
      }
      Got::No(why) => nothing(&Words::of(ctx).told(&why)),
    }
  }
}

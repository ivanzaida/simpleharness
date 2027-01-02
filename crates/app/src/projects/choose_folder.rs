use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::folders::join;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::project::name_of;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, plain, quiet};
use simpleharness_ui::dialog::{buttons, dialog, refused};
use simpleharness_ui::folders::{Folders, Opened as InFolder, WIDTH};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::words::in_one_line;

use super::{Chosen, Wanted, checked, is_chosen};
use crate::computers::names;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;

const LONGEST_NAME: usize = 32;

#[derive(Clone, PartialEq)]
pub struct ChooseFolderProps {
  pub opened: Opened,
  pub trusted_by: Option<String>,
  pub takes_draft: bool,
}

/// For a computer whose system cannot show its own dialog here.
pub struct ChooseFolder {
  desk: Desk,
  folders: Folders,
  takes: Errand,
  why_not: Signal<Option<Refusal>>,
}

impl Component for ChooseFolder {
  type Props = ChooseFolderProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let opens = Opens {
      desk: desk.clone(),
      words: Words::of(ctx),
      path: Signal::new(String::new()),
      opened: Signal::new(None),
      is_opening: ctx.signal(false),
      chosen: Signal::new(None),
      why_not: Signal::new(None),
      asked: Arc::default(),
    };
    let begins = opens.clone();
    let is_there = {
      let known = desk.known.clone();
      ctx.memo(move || known.is_there())
    };
    ctx.on_effect(move || {
      if is_there.get() && begins.opened.with_untracked(Option::is_none) {
        begins.open(None);
      }
    });
    let takes = Errand::default();
    let (goes, clears) = (opens.clone(), takes.clone());
    Self {
      desk,
      takes,
      why_not: opens.why_not.clone(),
      folders: Folders {
        id: "choose-folder".into(),
        path: opens.path,
        opened: opens.opened,
        is_opening: opens.is_opening,
        chosen: opens.chosen,
        is_making: Signal::new(false),
        new_name: Signal::new(String::new()),
        on_open: Arc::new(move |path: &str| {
          clears.forget();
          goes.open(Some(path));
        }),
      },
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ChooseFolderProps {
      opened,
      trusted_by,
      takes_draft,
    } = ctx.props::<ChooseFolderProps>().clone();
    let words = Words::of(ctx);
    let folders = &self.folders;
    let now = folders.opened.get();
    let is_making = folders.is_making.get();
    let new_name = folders.new_name.with(|name| name.trim().to_owned());
    let chosen = folders.chosen.get();
    let can_be_used = now.as_ref().is_some_and(|now| now.trouble.is_none());
    let name = match (&now, is_making, &chosen) {
      (_, true, _) => new_name.clone(),
      (_, _, Some(chosen)) => chosen.to_string(),
      (Some(now), ..) => name_of(&now.path).to_owned(),
      (None, ..) => String::new(),
    };
    let name = shortened(&in_one_line(&name));
    let label = match (name.is_empty(), &trusted_by) {
      (true, None) => words.t("sidebar.choose.add"),
      (true, Some(_)) => words.t("sidebar.choose.trust"),
      (false, None) => words.t_args("sidebar.choose.add_named", [("name", &*name)]),
      (false, Some(_)) => words.t_args("sidebar.choose.trust_named", [("name", &*name)]),
    };
    let (is_busy, is_away) = (self.takes.is_busy(), self.desk.known.is_away());
    let can_take = can_be_used && !name.is_empty() && !folders.is_opening.get() && !is_busy && !is_away;
    let take = {
      let (desk, takes, folders) = (self.desk.clone(), self.takes.clone(), folders.clone());
      let (opened, wanted) = (
        opened.clone(),
        Wanted {
          trusted_by,
          takes_draft,
        },
      );
      Arc::new(move || {
        let Some(now) = folders.opened.get_untracked().filter(|_| can_take) else {
          return;
        };
        takes.forget();
        let asks = match (is_making, &chosen) {
          (true, _) => Ask::NewFolder {
            within: now.path.clone(),
            name: new_name.clone(),
          },
          (_, Some(chosen)) => Ask::Folder(join(&now.path, chosen)),
          _ => Ask::Folder(now.path.clone()),
        };
        let (known, trusted_by) = (desk.known.clone(), wanted.trusted_by.clone());
        let taking = async move {
          let Reply::Folder(folder) = known.ask(asks).await? else {
            return Ok(Chosen::Nothing);
          };
          checked(&known, folder, trusted_by).await
        };
        let (shows, opened, wanted) = (desk.clone(), opened.clone(), wanted.clone());
        takes.run(&desk, taking, move |chosen| {
          is_chosen(&shows, chosen, wanted, Some(opened))
        });
      })
    };
    let enters = take.clone();
    opened.on_enter(move || enters());
    let (makes, names_it, closes, this) = (
      folders.is_making.clone(),
      folders.new_name.clone(),
      self.desk.dialogs.clone(),
      opened.clone(),
    );
    let new = plain(&words.t("sidebar.choose.new_folder"))
      .id("choose-folder-new-folder")
      .icon("folder-plus")
      .disabled(!can_be_used || is_busy || is_away || is_making)
      .on_click(move |_| {
        set(&names_it, String::new());
        set(&makes, true);
      });
    let cancel = quiet(&words.t("common.cancel"))
      .id("choose-folder-cancel")
      .on_click(move |_| closes.close(&this));
    let take = main(&label)
      .id("choose-folder-take")
      .loading(is_busy)
      .disabled(!can_take && !is_busy)
      .on_click(move |_| take());
    let why = self.takes.refused().or_else(|| self.why_not.get());
    // A window of another computer alone has no other desk.
    let computer = match self.desk.known.elsewhere() {
      Some(name) => written_out(name).into(),
      None => names::this(&words),
    };
    let footer = Row::new()
      .width(Dimension::Pct(100.0))
      .align_items(Alignment::Center)
      .child(new)
      .child(Row::new().flex(1.0))
      .child(buttons([cancel, take]));
    dialog(
      ctx,
      &opened,
      &words.t_args("sidebar.choose.heading", [("computer", &*computer)]),
    )
    .id("choose-folder-dialog")
    .width(WIDTH)
    .child(folders.clone())
    .children(why.map(|why| refused(&words.told(&why.told))))
    .footer(footer)
  }
}

/// A button does not cut what it says.
fn shortened(name: &str) -> String {
  match name.char_indices().nth(LONGEST_NAME) {
    Some((end, _)) => format!("{}…", name[..end].trim_end()),
    None => name.to_owned(),
  }
}

#[derive(Clone)]
struct Opens {
  desk: Desk,
  words: Words,
  path: Signal<String>,
  opened: Signal<Option<Arc<InFolder>>>,
  is_opening: Signal<bool>,
  chosen: Signal<Option<Arc<str>>>,
  why_not: Signal<Option<Refusal>>,
  asked: Arc<AtomicU64>,
}

impl Opens {
  /// Whoever asks for another one meanwhile sees only that.
  fn open(&self, path: Option<&str>) {
    let number = self.asked.fetch_add(1, Ordering::Relaxed) + 1;
    if let Some(path) = path {
      set(&self.path, path.to_owned());
    }
    let asked = self.path.get_untracked();
    set(&self.is_opening, true);
    set(&self.why_not, None);
    let (this, path) = (self.clone(), path.map(str::to_owned));
    self.desk.spawn(async move {
      let reply = this.desk.known.ask(Ask::Folders(path)).await;
      if this.asked.load(Ordering::Relaxed) != number {
        return;
      }
      match reply {
        Ok(Reply::Folders(folders)) => {
          let came_from = this.opened.get_untracked();
          let now = InFolder::new(&this.words, *folders);
          let below = came_from.filter(|from| from.above.as_ref() == Some(&now.path));
          set(&this.chosen, below.map(|from| name_of(&from.path).into()));
          if this.path.with_untracked(|typed| *typed == asked) {
            set(&this.path, now.path.clone());
          }
          this.opened.set(Some(Arc::new(now)));
        }
        Ok(_) => {}
        Err(refusal) => set(&this.why_not, Some(refusal)),
      }
      set(&this.is_opening, false);
    });
  }
}

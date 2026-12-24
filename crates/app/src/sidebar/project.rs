use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::ChatId;
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Menu, item, menu};
use simpleharness_ui::rows::{Mark, ProjectRow, button, sidebar_link};
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::split_path;

use super::chat::ListedChat;
use super::filed::{Files, most_urgent};
use crate::desk::Desk;
use crate::place::{Dialog, Page, Place};
use crate::projects;

const ALL: Dimension = Dimension::Pct(100.0);
const MENU_WIDTH: f32 = 200.0;
const FIRST: usize = 10;
/// Thousands of rows at once would let the window stand still for a moment.
const MORE: usize = 100;

#[derive(Clone, PartialEq)]
pub struct ProjectProps {
  pub folder: String,
  pub is_archive: bool,
}

pub struct ListedProject {
  desk: Desk,
  folded: Memo<Option<(usize, Option<Mark>)>>,
  menu: Handle,
  was_menu_open: Ref<bool>,
  on_click: Arc<dyn Fn() + Send + Sync>,
}

impl Component for ListedProject {
  type Props = ProjectProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ProjectProps { folder, is_archive } = ctx.props::<ProjectProps>().clone();
    let files = ctx.use_context::<Files>().expect("the sidebar provides them");
    let is_folded_in_archive = Signal::new(false);
    let folded = {
      let (known, folder, in_archive) = (desk.known.clone(), folder.clone(), is_folded_in_archive.clone());
      ctx.memo(move || {
        let is_folded = known.remembered().folded.with(|folded| folded.contains(&folder));
        let is_folded = [is_folded, in_archive.get()][usize::from(is_archive)];
        files.with(|files| {
          let chats = files.in_project(&folder, is_archive);
          let hidden = chats.iter().filter(|_| is_folded).filter_map(|id| files.chat(*id));
          let mark = most_urgent(&known, hidden);
          is_folded.then_some((chats.len(), mark))
        })
      })
    };
    let on_click = {
      let (desk, folded) = (desk.clone(), folded.clone());
      Arc::new(move || {
        let folds = folded.with(Option::is_none);
        match is_archive {
          true => is_folded_in_archive.set(folds),
          false => projects::fold(&desk, &folder, folds),
        }
      })
    };
    Self {
      desk,
      folded,
      menu: Handle::new(ctx),
      was_menu_open: ctx.create_ref(false),
      on_click,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let props = ctx.props::<ProjectProps>().clone();
    let id = format!("project-{}", props.folder);
    let (folded, is_menu_open) = (self.folded.get(), self.menu.is_open());
    let more = button("ellipsis", &words.t("sidebar.more")).id(format!("{id}-more"));
    let mut buttons = vec![self.menu.on(more).mount(ctx)];
    if !props.is_archive {
      let new_chat = button("square-pen", &words.t("sidebar.new_chat"))
        .id(format!("{id}-new-chat"))
        .on_click({
          let begins = self.new_chat(&props.folder);
          move |_| begins()
        });
      buttons.push(new_chat.mount(ctx));
    }
    let heading = ProjectRow {
      id: id.as_str().into(),
      name: written_out(split_path(&props.folder).0).into_owned(),
      folded,
      buttons,
      on_click: self.on_click.clone(),
    };
    self.was_menu_open.update(|was_open| *was_open |= is_menu_open);
    let menu = self.was_menu_open.get().then(|| self.menu(&words, &id, &props.folder));
    let chats = folded
      .is_none()
      .then(|| ctx.mount_keyed::<ChatsOfProject>("chats", props));
    Column::new()
      .width(ALL)
      .child(heading.with_open_menu(is_menu_open))
      .with_children(chats)
      .with_children(menu)
  }
}

impl ListedProject {
  fn new_chat(&self, folder: &str) -> impl Fn() + Send + Sync + 'static {
    let (desk, folder) = (self.desk.clone(), folder.to_owned());
    move || projects::begin_chat(&desk, &folder)
  }

  fn menu(&self, words: &Words, id: &str, folder: &str) -> Menu {
    let (settings, remove) = (self.desk.clone(), self.desk.clone());
    let (page, removed) = (Page::Project(folder.to_owned()), folder.to_owned());
    menu(&self.menu)
      .id(format!("{id}-menu"))
      .width(MENU_WIDTH)
      .offset(Space::Sm.px(), Space::Sm.px())
      .item(
        item(&words.t("sidebar.new_chat"))
          .id(format!("{id}-menu-new-chat"))
          .on_select(self.new_chat(folder)),
      )
      .item(
        item(&words.t("sidebar.project_settings"))
          .id(format!("{id}-settings"))
          .on_select(move || settings.places.go(Place::Settings(page.clone()))),
      )
      .separator()
      .item(
        item(&words.t("sidebar.remove_from_list"))
          .id(format!("{id}-remove"))
          .on_select(move || {
            remove.dialogs.open(Dialog::RemoveProject {
              project: removed.clone(),
            });
          }),
      )
  }
}

struct ChatsOfProject {
  chats: Memo<Arc<[ChatId]>>,
  most: Signal<usize>,
}

impl Component for ChatsOfProject {
  type Props = ProjectProps;

  fn create(ctx: &mut Ctx) -> Self {
    let ProjectProps { folder, is_archive } = ctx.props::<ProjectProps>().clone();
    let files = ctx.use_context::<Files>().expect("the sidebar provides them");
    Self {
      chats: ctx.memo(move || files.with(|files| files.in_project(&folder, is_archive))),
      most: ctx.signal(FIRST),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let folder = ctx.props::<ProjectProps>().folder.clone();
    let (chats, most) = (self.chats.get(), self.most.get());
    let hidden = chats.len().saturating_sub(most);
    let more = (hidden > 0).then(|| {
      let most = self.most.clone();
      sidebar_link("chevron-down", &words.t("common.show_more"))
        .detail(&*words.number(hidden))
        .id(format!("project-{folder}-show-more"))
        .on_click(move |_| most.update(|most| *most += MORE))
    });
    let chats = chats
      .iter()
      .take(most)
      .map(|chat| ctx.mount_keyed::<ListedChat>(&chat.to_string(), *chat));
    Column::new().width(ALL).with_children(chats).with_children(more)
  }
}

use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::ChatId;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::menu::{Handle, Menu, item, menu};
use simpleharness_ui::rows::{Mark, ProjectRow, button, sidebar_link};
use simpleharness_ui::sidebar::Near;
use simpleharness_ui::theme::Space;

use super::chat::{ListedChat, WithFocusOrName};
use super::filed::{Files, most_urgent};
use super::here::{Asked, Here, Row};
use super::onward::{Lists, Onward};
use crate::desk::Desk;
use crate::frame::room::{Layout, Part};
use crate::place::{Dialog, Page, Place};
use crate::projects;

const ALL: Dimension = Dimension::Pct(100.0);
const MENU_WIDTH: f32 = 200.0;
pub(super) const FIRST: usize = 10;
const MORE: usize = 100;

#[derive(Clone, PartialEq)]
pub struct ProjectProps {
  pub folder: String,
  pub differs_in: Option<String>,
  pub is_archive: bool,
}

#[derive(Clone)]
struct ProjectWithChats(ElementRef);

pub struct ListedProject {
  desk: Desk,
  layout: Option<Layout>,
  folded: Memo<Option<(usize, Option<Mark>)>>,
  hides_open: Memo<bool>,
  place: ElementRef,
  menu: Handle,
  was_menu_open: Ref<bool>,
  on_click: Arc<dyn Fn() + Send + Sync>,
}

impl Component for ListedProject {
  type Props = ProjectProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ProjectProps { folder, is_archive, .. } = ctx.props::<ProjectProps>().clone();
    let files = ctx.use_context::<Files>().expect("the sidebar provides them");
    let here = ctx.use_context::<Here>().expect("the sidebar provides it");
    let folds = folds(&desk, &here, is_archive);
    let folded = {
      let (known, folder, folds) = (desk.known.clone(), folder.clone(), folds.clone());
      ctx.memo(move || {
        let is_folded = folds.with(|folded| folded.contains(&folder));
        files.with(|files| {
          let chats = files.in_project(&folder, is_archive);
          let hidden = chats.iter().filter(|_| is_folded).filter_map(|id| files.chat(*id));
          let mark = most_urgent(&known, hidden);
          is_folded.then_some((chats.len(), mark))
        })
      })
    };
    let hides_open = {
      let (folder, folded) = (folder.clone(), folded.clone());
      ctx.memo(move || {
        let is_folded = folded.with(Option::is_some);
        let is_in = |row: &Arc<Row>| row.project == folder && row.is_archived == is_archive;
        here.row.with(|row| row.as_ref().is_some_and(is_in)) && is_folded
      })
    };
    let on_click = {
      let folded = folded.clone();
      Arc::new(move || projects::fold_in(&folds, &folder, folded.with(Option::is_none)))
    };
    let place = ElementRef::new();
    ctx.provide(ProjectWithChats(place.clone()));
    Self {
      layout: ctx.use_context::<Layout>(),
      desk,
      folded,
      hides_open,
      place,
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
    let more = button(ctx, "ellipsis", &words.t("sidebar.more")).id(format!("{id}-more"));
    let mut buttons = vec![self.menu.on(more).mount(ctx)];
    if !props.is_archive {
      let (keys, id) = (Keys::of(ctx), format!("{id}-new-chat"));
      let begins = keys.presses().once(&id, self.new_chat(&props.folder));
      let new_chat = button(ctx, "square-pen", &words.t("sidebar.new_chat"))
        .id(id)
        .on_click(begins);
      buttons.push(new_chat.mount(ctx));
    }
    let heading = ProjectRow {
      id: id.as_str().into(),
      folder: props.folder.clone(),
      differs_in: props.differs_in.clone(),
      folded,
      is_selected: self.hides_open.get(),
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
      .ref_element(self.place.clone())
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

  fn leaves_over_the_page(&self, does: impl Fn(&Desk) + Send + Sync + 'static) -> impl Fn() + Send + Sync + 'static {
    let (desk, layout) = (self.desk.clone(), self.layout.clone());
    move || {
      if let Some(layout) = layout.as_ref().filter(|_| desk.keys.were_pressed_last()) {
        layout.focus().is_in_a_menu_of(Part::Sidebar);
      }
      does(&desk);
    }
  }

  fn menu(&self, words: &Words, id: &str, folder: &str) -> Menu {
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
          .on_select(self.leaves_over_the_page(move |desk| desk.places.go(Place::Settings(page.clone())))),
      )
      .separator()
      .item(
        item(&words.t("sidebar.remove_from_list"))
          .id(format!("{id}-remove"))
          .on_select(self.leaves_over_the_page(move |desk| {
            desk.dialogs.open(Dialog::RemoveProject {
              project: removed.clone(),
            });
          })),
      )
  }
}

fn folds(desk: &Desk, here: &Here, is_archive: bool) -> Signal<Arc<BTreeSet<String>>> {
  match is_archive {
    true => here.folded_in_archive.clone(),
    false => desk.known.remembered().folded.clone(),
  }
}

struct ChatsOfProject {
  chats: Memo<Arc<[ChatId]>>,
  least_with_shown: Memo<usize>,
  most: Signal<usize>,
  near: Near,
  has_shrunk: Ref<bool>,
  first_of_shrunk: Asked,
  onward: Onward,
  whole: ProjectWithChats,
  more: ElementRef,
}

impl Component for ChatsOfProject {
  type Props = ProjectProps;

  fn create(ctx: &mut Ctx) -> Self {
    let ProjectProps { folder, is_archive, .. } = ctx.props::<ProjectProps>().clone();
    let files = ctx.use_context::<Files>().expect("the sidebar provides them");
    let here = ctx.use_context::<Here>().expect("the sidebar provides it");
    let chats = {
      let (files, folder) = (files.clone(), folder.clone());
      ctx.memo(move || files.with(|files| files.in_project(&folder, is_archive)))
    };
    let least_with_shown = {
      let (chats, here) = (chats.clone(), here.clone());
      ctx.memo(move || {
        let open = here.row.with(|row| row.as_ref().map(|row| row.chat));
        let at = chats.with(|chats| chats.iter().position(|chat| Some(*chat) == open));
        at.map_or(FIRST, |at| FIRST.max(at + 1))
      })
    };
    let onward = ctx.use_context::<Onward>().expect("the sidebar provides it");
    let with_focus_or_name = WithFocusOrName(Signal::new(BTreeSet::new()));
    ctx.provide(with_focus_or_name.clone());
    let most = Signal::new(FIRST);
    let first_of_shrunk = here.first_of_shrunk().clone();
    let scrolls_to = {
      let asked = [here.asked(), onward.asked(), &first_of_shrunk].map(Asked::clone);
      let (folds, most) = (folds(&Desk::of(ctx), &here, is_archive), most.clone());
      move || {
        let asked = asked.each_ref().map(Asked::waits_for);
        let (folded, most) = (folds.get(), most.get());
        files.with(|files| {
          let own = files.projects.iter().position(|own| own.folder == folder)?;
          let lists = Lists::of(&files.projects, is_archive, &folded);
          let mut asked = asked.into_iter().flatten();
          asked.find_map(|chat| lists.rows_to(chat, own, most))
        })
      }
    };
    let are_kept = {
      let (chats, onward) = (chats.clone(), onward.clone());
      move || {
        let open = here.row.with(|row| row.as_ref().map(|row| row.chat));
        let (led_to, others) = (onward.asked().waits_for(), with_focus_or_name.0.get());
        let is_kept = |chat: &ChatId| [open, led_to].contains(&Some(*chat)) || others.contains(chat);
        chats.with(|chats| (0..chats.len()).filter(|place| is_kept(&chats[*place])).collect())
      }
    };
    let near = Near::keeping_out_of_view(ctx, are_kept, scrolls_to);
    ctx.on_effect({
      let (least_with_shown, most) = (least_with_shown.clone(), most.clone());
      move || {
        let least_with_shown = least_with_shown.get();
        if most.with_untracked(|most| *most < least_with_shown) {
          most.set(least_with_shown);
        }
      }
    });
    Self {
      chats,
      least_with_shown,
      most,
      near,
      has_shrunk: Ref::new(false),
      first_of_shrunk,
      onward,
      whole: ctx.use_context::<ProjectWithChats>().expect("the project provides it"),
      more: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let folder = ctx.props::<ProjectProps>().folder.clone();
    let (chats, least_with_shown, most) = (self.chats.get(), self.least_with_shown.get(), self.most.get());
    if self.has_shrunk.get() {
      ctx.scroll_into_view(&self.whole.0);
      ctx.focus(&self.more);
    }
    let hidden = chats.len().saturating_sub(most);
    let more = (hidden > 0).then(|| {
      let (shown, onward, first_new) = (self.most.clone(), self.onward.clone(), chats[most]);
      sidebar_link("chevron-down", &words.t("common.show_more"))
        .detail(&*words.number(hidden))
        .id(format!("project-{folder}-show-more"))
        .key("more")
        .ref_element(self.more.clone())
        .on_click(move |_| {
          onward.leads_to(first_new);
          shown.update(|most| *most += MORE);
        })
    });
    let less = (chats.len().min(most) > least_with_shown).then(|| {
      let (most, has_shrunk) = (self.most.clone(), self.has_shrunk.clone());
      let (first_of_shrunk, first) = (self.first_of_shrunk.clone(), chats[0]);
      sidebar_link("chevron-up", &words.t("common.show_less"))
        .id(format!("project-{folder}-show-less"))
        .key("less")
        .on_click(move |_| {
          has_shrunk.set(true);
          first_of_shrunk.asks_for(first);
          most.set(least_with_shown);
        })
    });
    let list = self.near.list(chats.len().min(most), |place| {
      let chat = chats[place];
      ctx.mount_keyed::<ListedChat>(&chat.to_string(), chat)
    });
    Column::new()
      .width(ALL)
      .child(list)
      .with_children(more)
      .with_children(less)
  }

  fn after_layout(&self) {
    if self.has_shrunk.get() {
      self.has_shrunk.set(false);
      self.first_of_shrunk.answers_all();
    }
  }
}

use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::menu::{ByKey, Handle, Menu, item, menu};
use simpleharness_ui::motion::{Fades, reaches, unfolds};
use simpleharness_ui::rows::{Elsewhere, Mark, ProjectRow, button, sidebar_link};
use simpleharness_ui::sidebar::Near;
use simpleharness_ui::theme::{Space, height};

use super::chat::{ListedChat, WithFocusOrName};
use super::filed::Files;
use super::here::{Here, Row};
use super::onward::Onward;
use crate::computers::{ChatAt, Computers};
use crate::desk::Desk;
use crate::frame::room::{Layout, Part};
use crate::other_version::reached;
use crate::place::{Dialog, Page, Place};
use crate::projects;
use crate::projects::all::Project;
use crate::way::Computer;

const ALL: Dimension = Dimension::Pct(100.0);
const MENU_WIDTH: f32 = 200.0;
pub(super) const FIRST: usize = 10;
const MORE: usize = 100;

#[derive(Clone, PartialEq)]
pub struct ProjectProps {
  pub project: Project,
  pub is_archive: bool,
}

pub struct ListedProject {
  desk: Desk,
  computers: Computers,
  layout: Option<Layout>,
  folded: Memo<Option<(usize, Option<Mark>)>>,
  hides_open: Memo<bool>,
  menu: Handle,
  was_menu_open: Ref<bool>,
  on_click: Arc<dyn Fn() + Send + Sync>,
  here: Here,
}

impl Component for ListedProject {
  type Props = ProjectProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ProjectProps { project, is_archive } = ctx.props::<ProjectProps>().clone();
    let id = project.id.to_string();
    let files = ctx.use_context::<Files>().expect("the sidebar provides them");
    let here = ctx.use_context::<Here>().expect("the sidebar provides it");
    let folds = folds(&desk, &here, is_archive);
    let folded = {
      let (id, folds) = (id.clone(), folds.clone());
      ctx.memo(move || {
        let is_folded = folds.with(|folded| folded.contains(&id));
        files.with(|files| {
          let chats = files.in_project(&id, is_archive);
          let mark = files.most_urgent(chats.iter().copied().filter(|_| is_folded));
          is_folded.then_some((chats.len(), mark))
        })
      })
    };
    let hides_open = {
      let (here, id, folded) = (here.clone(), id.clone(), folded.clone());
      ctx.memo(move || {
        let is_folded = folded.with(Option::is_some);
        let is_in = |row: &Arc<Row>| *row.project == *id && row.is_archived == is_archive;
        here.row.with(|row| row.as_ref().is_some_and(is_in)) && is_folded
      })
    };
    let on_click = {
      let (folded, asked) = (folded.clone(), here.asked().clone());
      Arc::new(move || {
        // A chat that was folded away as the window began still waits to be scrolled to.
        asked.answers_all();
        projects::fold_in(&folds, &id, folded.with(Option::is_none));
      })
    };
    Self {
      layout: ctx.use_context::<Layout>(),
      computers: Computers::of_window(ctx),
      desk,
      folded,
      hides_open,
      menu: Handle::new(ctx),
      was_menu_open: ctx.create_ref(false),
      on_click,
      here,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let props = ctx.props::<ProjectProps>().clone();
    let project = &props.project;
    let id = format!("project-{}", project.id);
    let (folded, is_menu_open) = (self.folded.get(), self.menu.is_open());
    let more = button(ctx, "ellipsis", &words.t("sidebar.more")).id(format!("{id}-more"));
    let mut buttons = vec![self.menu.on(more).mount(ctx)];
    if !props.is_archive {
      let (keys, id) = (Keys::of(ctx), format!("{id}-new-chat"));
      let begins = keys.presses().once(&id, self.new_chat(project));
      let new_chat = button(ctx, "square-pen", &words.t("sidebar.new_chat"))
        .id(id)
        .on_click(begins);
      buttons.push(new_chat.mount(ctx));
    }
    let heading = ProjectRow {
      id: id.as_str().into(),
      name: Some(project.name.to_string()),
      folder: project.first().folder.to_string(),
      differs_in: project.differs_in.as_deref().map(str::to_owned),
      elsewhere: self.elsewhere(project),
      folded,
      is_selected: self.hides_open.get(),
      buttons,
      on_click: self.on_click.clone(),
    };
    self.was_menu_open.update(|was_open| *was_open |= is_menu_open);
    let menu = self.was_menu_open.get().then(|| self.menu(&words, &id, project));
    let opens_by_itself = !self.here.is_opening(&project.id);
    let chats = folded
      .is_none()
      .then(|| ctx.mount_keyed::<ChatsOfProject>("chats", props));
    // Whoever is led to a chat needs its row where it will be: nothing scrolls to what is still folded.
    let chats = unfolds("unfolds", chats).moves(opens_by_itself);
    Column::new()
      .width(ALL)
      .child(heading.with_open_menu(is_menu_open))
      .child(chats)
      .with_children(menu)
  }
}

impl ListedProject {
  /// `None` if it is on this computer as well. Of several others the first that can be reached is named.
  fn elsewhere(&self, project: &Project) -> Option<Elsewhere> {
    if project.on(Computer::THIS).is_some() {
      return None;
    }
    let desks = project.places.iter().filter_map(|place| self.computers.of(place.on));
    let named = desks.filter_map(|desk| {
      Some(Elsewhere {
        computer: desk.known.elsewhere()?.into(),
        reached: reached(&desk.known),
      })
    });
    named.min_by_key(|there| there.reached)
  }

  fn new_chat(&self, project: &Project) -> impl Fn() + Send + Sync + 'static {
    let (desk, project) = (self.desk.clone(), project.clone());
    move || projects::begin_chat_in(&desk, &project)
  }

  /// Where it is set and removed: on the first computer that has it.
  fn desk_of(&self, project: &Project) -> Desk {
    let first = self.computers.of_untracked(project.first().on);
    first.unwrap_or_else(|| self.desk.clone())
  }

  fn leaves_over_the_page(
    &self,
    desk: Desk,
    does: impl Fn(&Desk) + Send + Sync + 'static,
  ) -> impl Fn() + Send + Sync + 'static {
    let layout = self.layout.clone();
    move || {
      if let Some(layout) = layout.as_ref().filter(|_| desk.keys.were_pressed_last()) {
        layout.focus().is_in_a_menu_of(Part::Sidebar);
      }
      does(&desk);
    }
  }

  fn menu(&self, words: &Words, id: &str, project: &Project) -> Menu {
    let removed = project.first().folder.to_string();
    let (desk, page) = (self.desk_of(project), Page::Project(removed.clone()));
    let settings = self.leaves_over_the_page(desk.clone(), move |desk| desk.places.go(Place::Settings(page.clone())));
    menu(&self.menu)
      .id(format!("{id}-menu"))
      .width(MENU_WIDTH)
      .offset(Space::Sm.px(), Space::Sm.px())
      .by_key(ByKey {
        item: item(&words.t("sidebar.new_chat"))
          .id(format!("{id}-menu-new-chat"))
          .icon("square-pen"),
        key: "N",
        can_be: true,
        keeps_open: false,
        does: Arc::new(self.new_chat(project)),
      })
      .by_key(ByKey {
        item: item(&words.t("sidebar.project_settings"))
          .id(format!("{id}-settings"))
          .icon("settings-2"),
        key: "S",
        can_be: true,
        keeps_open: false,
        does: Arc::new(settings),
      })
      .separator()
      .item(
        item(&words.t("sidebar.remove_from_list"))
          .id(format!("{id}-remove"))
          .icon("x")
          .on_select(self.leaves_over_the_page(desk, move |desk| {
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
  chats: Memo<Arc<[ChatAt]>>,
  least_with_shown: Memo<usize>,
  extent: Arc<Extent>,
  on_there: Arc<dyn Fn() + Send + Sync>,
  near: Near,
  /// As high as the project will be, for it folds only from now on.
  folded: ElementRef,
}

struct Extent {
  most: Signal<usize>,
  /// So many are there until the list has folded.
  folds_from: Signal<usize>,
  fades_from: Signal<usize>,
  fades: Fades,
  turns: Signal<u64>,
  first_new: Ref<Option<ChatAt>>,
  has_shrunk: Ref<bool>,
  more: ElementRef,
  onward: Onward,
}

impl Extent {
  fn shows_more(&self, first_new: ChatAt) {
    self.onward.leads_to(first_new);
    self.first_new.set(Some(first_new));
    let goes_on = !self.fades.is_over();
    self.fades.turns(true, goes_on);
    if !goes_on {
      self.fades_from.set(self.most.get_untracked());
    }
    self.most.update(|most| *most += MORE);
    self.turns.update(|turns| *turns += 1);
  }

  fn shows_less(&self, least: usize) {
    self.has_shrunk.set(true);
    self.first_new.set(None);
    self.folds_from.set(self.most.get_untracked());
    self.fades.turns(false, self.fades_from.get_untracked() == least);
    self.fades_from.set(least);
    self.most.set(least);
    self.turns.update(|turns| *turns += 1);
  }

  fn is_there(&self) {
    if self.folds_from.get_untracked() != 0 {
      self.folds_from.set(0);
      // Those that a chat opened from elsewhere brings are not to come into what has just faded.
      self.fades_from.set(usize::MAX);
    }
  }
}

impl Component for ChatsOfProject {
  type Props = ProjectProps;

  fn create(ctx: &mut Ctx) -> Self {
    let ProjectProps { project, is_archive } = ctx.props::<ProjectProps>().clone();
    let files = ctx.use_context::<Files>().expect("the sidebar provides them");
    let here = ctx.use_context::<Here>().expect("the sidebar provides it");
    let chats = {
      let files = files.clone();
      ctx.memo(move || files.with(|files| files.in_project(&project.id, is_archive)))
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
    let extent = Arc::new(Extent {
      most: Signal::new(FIRST),
      folds_from: Signal::new(0),
      fades_from: Signal::new(usize::MAX),
      fades: Fades::of(ctx),
      turns: Signal::new(0),
      first_new: Ref::new(None),
      has_shrunk: Ref::new(false),
      more: ElementRef::new(),
      onward: onward.clone(),
    });
    let on_there = {
      let (extent, asked) = (extent.clone(), here.asked().clone());
      Arc::new(move || {
        extent.is_there();
        let led_to = extent.first_new.get();
        extent.first_new.set(None);
        if let Some(first_new) = led_to {
          asked.asks_for(first_new);
        }
      })
    };
    let are_kept = {
      let chats = chats.clone();
      move || {
        let open = here.row.with(|row| row.as_ref().map(|row| row.chat));
        let (led_to, others) = (onward.asked().waits_for(), with_focus_or_name.0.get());
        let is_kept = |chat: &ChatAt| [open, led_to].contains(&Some(*chat)) || others.contains(chat);
        chats.with(|chats| (0..chats.len()).filter(|place| is_kept(&chats[*place])).collect())
      }
    };
    let near = Near::keeping_out_of_view(ctx, are_kept);
    ctx.on_effect({
      let (least_with_shown, most) = (least_with_shown.clone(), extent.most.clone());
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
      extent,
      on_there,
      near,
      folded: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let extent = &self.extent;
    let (chats, least, most) = (self.chats.get(), self.least_with_shown.get(), extent.most.get());
    if extent.has_shrunk.get() {
      ctx.scroll_into_view(&self.folded);
      ctx.focus(&extent.more);
    }
    let shown = chats.len().min(most);
    let links = Links {
      project: ctx.props::<ProjectProps>().project.id.clone(),
      hidden: chats.get(most).map(|first| (*first, chats.len() - most)),
      shows_less: (shown > least).then_some(least),
      extent: extent.clone(),
    };
    let fading = Some((extent.fades_from.get(), &extent.fades));
    let until_folded = most.max(extent.folds_from.get());
    let rows: Vec<u64> = chats.iter().map(|chat| chat.row()).collect();
    let list = self.near.list_that_fades(&rows, until_folded, fading, |row| {
      Element::component_keyed::<ListedChat>(row.to_string(), ChatAt::of_row(row))
    });
    if let Some(chat) = extent.onward.asked().waits_for() {
      self.near.scrolls_to(ctx, chat.row());
    }
    let high = shown as f32 * height::LINE;
    let list = reaches("list", extent.turns.get(), high, list, self.on_there.clone());
    let with_its_lines = height::LINE + high + if links.hidden.is_some() { height::LINE } else { 0.0 };
    let folded = Column::new()
      .absolute_position(0.0, -height::LINE)
      .size(0.0, with_its_lines)
      .pointer_events_none()
      .ref_element(self.folded.clone());
    Column::new()
      .width(ALL)
      .overflow_visible()
      .child(folded)
      .child(list)
      .child(Element::component_keyed::<BelowChats>("links", links))
  }

  fn after_layout(&self) {
    self.extent.has_shrunk.set(false);
  }
}

#[derive(Clone)]
struct Links {
  project: Arc<str>,
  hidden: Option<(ChatAt, usize)>,
  shows_less: Option<usize>,
  extent: Arc<Extent>,
}

impl PartialEq for Links {
  fn eq(&self, other: &Self) -> bool {
    (&self.project, self.hidden, self.shows_less) == (&other.project, other.hidden, other.shows_less)
      && Arc::ptr_eq(&self.extent, &other.extent)
  }
}

struct BelowChats;

impl Component for BelowChats {
  type Props = Links;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let Links {
      project,
      hidden,
      shows_less,
      extent,
    } = ctx.props::<Links>().clone();
    let more = hidden.map(|(first, hidden)| {
      let own = extent.clone();
      let more = sidebar_link("chevron-down", &words.t("common.show_more"))
        .detail(&*words.number(hidden))
        .id(format!("project-{project}-show-more"))
        .ref_element(extent.more.clone())
        .on_click(move |_| own.shows_more(first));
      more.into()
    });
    let less = shows_less.map(|least| {
      let less = sidebar_link("chevron-up", &words.t("common.show_less"))
        .id(format!("project-{project}-show-less"))
        .on_click(move |_| extent.shows_less(least));
      less.into()
    });
    Column::new()
      .width(ALL)
      .overflow_visible()
      .child(unfolds("more", more))
      .child(unfolds("less", less))
  }
}

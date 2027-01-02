use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::controls::Rename;
use simpleharness_ui::dialogs::Own;
use simpleharness_ui::dot::Dot;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::title_bar::{Button, Press, State, Title, TitleBar, WindowButtons};

use crate::pages::Page;
use crate::show::{Shown, all, component, from_the_start};

pub const PAGE: Page = Page::of("title_bar", "Title bar", draw);

const FERRIES: &str = "ferry-times";
const CSV: &str = "Last CSV row missing";
const LITTLE: f32 = 640.0;
const FIELD: f32 = 320.0;

fn draw(ctx: &mut Ctx) -> Element {
  all([bars(ctx), window_buttons()])
}

fn window_buttons() -> Shown {
  let buttons = |id: &str, is_maximized, are_lights| WindowButtons {
    id: id.into(),
    is_maximized,
    are_lights,
    on_press: Arc::new(|_| {}),
  };
  component("title_bar::WindowButtons")
    .on(Shade::Frame)
    .state("Of a window", buttons("window", false, false))
    .state(
      "Of one that is as large as the screen",
      buttons("window-large", true, false),
    )
    .state(
      "Of a window on a Mac: room for the lights, which the system draws",
      buttons("window-lights", false, true),
    )
}

fn bars(ctx: &mut Ctx) -> Shown {
  let mut chats = |id, chats, begins: fn(&mut Begins)| {
    let mut props = Begins {
      id,
      chats,
      is_archived: false,
      has_sidebar: true,
      is_restarting: false,
    };
    begins(&mut props);
    ctx.mount_keyed::<Chats>(id, props)
  };
  let name = Rename {
    id: "title-renaming-field".into(),
    label: "Name of the chat".into(),
    name: CSV.into(),
    width: FIELD,
    refused: None,
    beside: false,
    save: Arc::new(|_| {}),
    cancel: Arc::new(|| {}),
  };
  let renaming = with_both(still("title-renaming"))
    .title(Title::of(CSV).in_project(FERRIES))
    .renaming(Some(from_the_start(name)));
  let led = |bar: TitleBar<Own>| bar.button(Button::Back, State::AtRest);
  let dotted = |id, dot| {
    with_both(still(id))
      .dot(Some(dot))
      .title(Title::of(CSV).in_project(FERRIES))
  };
  component("title_bar::TitleBar")
    .on(Shade::Frame)
    .wide(
      "A chat, with its menu, its buttons and the way back",
      chats("title-chat", &SOME, |_| {}),
    )
    .wide(
      "A change waits in the side pane, which is put away",
      dotted("title-needs", Dot::Needs),
    )
    .wide(
      "A page is new in the side pane, which is put away",
      dotted("title-new-page", Dot::New),
    )
    .wide(
      "The sidebar is closed",
      chats("title-wide", &SOME, |begins| begins.has_sidebar = false),
    )
    .wide(
      "Beside the lights of a Mac",
      led(still("title-lights"))
        .beside_lights(true)
        .title(Title::of("New chat").in_project(FERRIES)),
    )
    .wide(
      "Archived",
      chats("title-archived", &OLD, |begins| begins.is_archived = true),
    )
    .wide("Its name is being changed", renaming)
    .wide(
      "Long names",
      chats("title-long", &LONG, |begins| begins.is_archived = true),
    )
    .within(
      LITTLE,
      "Long names with little room",
      chats("title-little", &LONG, |begins| begins.is_archived = true),
    )
    .wide("From right to left", chats("title-right", &RIGHT_TO_LEFT, |_| {}))
    .wide(
      "A new chat",
      led(still("title-new")).title(Title::of("New chat").in_project(FERRIES)),
    )
    .wide(
      "The settings",
      led(still("title-settings")).title(Title::of("Settings").symbol("settings")),
    )
    .wide(
      "No projects yet",
      still("title-first").title(Title::of("simpleharness")),
    )
    .wide("Nothing runs yet that knows of a chat", still("title-nothing"))
    .wide(
      "What knows of the chat is starting again",
      chats("title-again", &SOME, |begins| begins.is_restarting = true),
    )
}

const SOME: [(&str, &str); 3] = [
  (FERRIES, CSV),
  ("photo-sorter", "Read HEIC photo dates"),
  ("notes-site", "Broken links on mobile"),
];
const OLD: [(&str, &str); 2] = [
  (FERRIES, "Summer timetable of 2024"),
  ("notes-site", "Try another font"),
];
const LONG: [(&str, &str); 2] = [
  (
    "timetables-of-the-harbour-office-and-of-its-northern-branch",
    "Read the winter timetable again, compare it with the one that the harbour office has sent last week, and write down each crossing that has moved by more than five minutes or that is gone",
  ),
  (
    FERRIES,
    "Tell all that the northern line has another harbour in winter and why",
  ),
];
const RIGHT_TO_LEFT: [(&str, &str); 2] = [
  (FERRIES, "جداول العبارات الشتوية لميناء الشمال"),
  ("notes-site", "קישורים שבורים בטלפון"),
];

fn still(id: &str) -> TitleBar<Own> {
  TitleBar::new(id, Arc::new(|_| {}))
}

fn with_both(bar: TitleBar<Own>) -> TitleBar<Own> {
  bar
    .button(Button::Back, State::AtRest)
    .button(Button::Details, State::AtRest)
    .button(Button::Panes, State::AtRest)
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  chats: &'static [(&'static str, &'static str)],
  is_archived: bool,
  has_sidebar: bool,
  is_restarting: bool,
}

struct Chats {
  handle: Handle,
  open: Signal<usize>,
  names: Signal<Vec<String>>,
  is_archived: Signal<bool>,
  is_renaming: Signal<bool>,
  has_sidebar: Signal<bool>,
  marked: Signal<Option<Button>>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Chats {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Begins>().clone();
    let open = ctx.signal(0);
    let names = ctx.signal(
      begins
        .chats
        .iter()
        .map(|(_, name)| (*name).to_owned())
        .collect::<Vec<_>>(),
    );
    let has_sidebar = ctx.signal(begins.has_sidebar);
    let marked = ctx.signal(Some(Button::Details));
    let is_renaming = ctx.signal(false);
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (open, has_sidebar, marked) = (open.clone(), has_sidebar.clone(), marked.clone());
      Arc::new(move |Press { button, .. }| match button {
        Button::Sidebar => has_sidebar.update(|is_open| *is_open = !*is_open),
        Button::Back => open.update(|open| *open += 1),
        Button::Forward => open.update(|open| *open -= 1),
        Button::Details | Button::Panes => {
          let is_marked = marked.get_untracked() == Some(button);
          marked.set((!is_marked).then_some(button));
        }
      })
    };
    let save: Arc<dyn Fn(String) + Send + Sync> = {
      let (open, names, is_renaming) = (open.clone(), names.clone(), is_renaming.clone());
      Arc::new(move |name| {
        names.update(|names| names[open.get_untracked()] = name);
        set(&is_renaming, false);
      })
    };
    let cancels = is_renaming.clone();
    Self {
      handle: Handle::new(ctx),
      open,
      names,
      is_archived: ctx.signal(begins.is_archived),
      is_renaming,
      has_sidebar,
      marked,
      on_press,
      save,
      cancel: Arc::new(move || set(&cancels, false)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Begins {
      id,
      chats,
      is_restarting,
      ..
    } = ctx.props::<Begins>().clone();
    let (open, is_archived) = (self.open.get(), self.is_archived.get());
    let names = self.names.get();
    let leads = |is_there: bool| match is_there && !is_restarting {
      true => State::AtRest,
      false => State::Dimmed,
    };
    let pane = |button| match self.marked.get() == Some(button) {
      true => State::Marked,
      false => State::AtRest,
    };
    let title = Title::of(&names[open])
      .in_project(chats[open].0)
      .archived(is_archived)
      .menu(&self.handle)
      .menu_disabled(is_restarting);
    let field = self.is_renaming.get().then(|| {
      Element::from(Rename {
        id: format!("{id}-field").into(),
        label: "Name of the chat".into(),
        name: names[open].as_str().into(),
        width: FIELD,
        refused: None,
        beside: false,
        save: self.save.clone(),
        cancel: self.cancel.clone(),
      })
    });
    let (renames, archives) = (self.is_renaming.clone(), self.is_archived.clone());
    let archive = match is_archived {
      true => item("Bring back").icon("archive-restore"),
      false => item("Archive").icon("archive"),
    };
    let menu = menu(&self.handle)
      .width(200.0)
      .item(
        item("Rename")
          .id(format!("{id}-rename"))
          .icon("pencil")
          .on_select(move || set(&renames, true)),
      )
      .item(archive.on_select(move || set(&archives, !is_archived)))
      .separator()
      .item(item("Delete").icon("trash-2"));
    let bar = TitleBar::<Own>::new(id, self.on_press.clone())
      .beside_sidebar(self.has_sidebar.get())
      .button(Button::Back, leads(open + 1 < chats.len()))
      .button(Button::Forward, leads(open > 0))
      .button(Button::Details, pane(Button::Details))
      .button(Button::Panes, pane(Button::Panes))
      .title(title)
      .renaming(field);
    Column::new().width(Dimension::Pct(100.0)).child(bar).child(menu)
  }
}

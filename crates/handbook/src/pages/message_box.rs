use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Timeout};
use lurq::components::{Column, Placement, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::approval::Mode;
use simpleharness_link::later::Times;
use simpleharness_link::turn::Image;
use simpleharness_ui::chat::byline;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::file_menu::Names;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::message_box::{Edits, MessageBox, Press, SameBox, Slash, State, add_account, agent_picker};
use simpleharness_ui::notice::{refused, stopped};
use simpleharness_ui::picture::{Attached, Got, Picture, Whose};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::words;

use crate::pages::chat::message;
use crate::pages::command_menu::Practice;
use crate::pages::pictures::{all_large, open, opens};
use crate::pages::{Page, file_menu, under_box};
use crate::show::{Shown, all, component, note};

pub const PAGE: Page = Page::of("message_box", "Message box", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const COLUMN: f32 = 656.0;
const FROM_14_20_TO_18_30: u64 = 250 * 60_000;
const NARROWEST: f32 = 320.0;

const PREPARES: Duration = Duration::from_secs(4);
const WORKS: Duration = Duration::from_secs(8);

const AGENTS: [(&str, &str); 3] = [
  ("Codex", "GPT-6.3-Astra Medium"),
  ("Claude Code", "Opus 5.6 High"),
  ("Ollama in the studio", "qwen3-coder:30b"),
];
const BLIND: usize = 2;

const KINDS: [(&str, &str); 5] = [
  ("png", "image/png"),
  ("jpg", "image/jpeg"),
  ("jpeg", "image/jpeg"),
  ("gif", "image/gif"),
  ("webp", "image/webp"),
];

static OWN: LazyLock<[(&str, Image); 2]> = LazyLock::new(|| {
  let page = include_bytes!("../../../../designs/pictures/timetable-page-after.png");
  let printed = include_bytes!("../../../../designs/pictures/timetable-printed.jpg");
  [
    ("timetable.png", image("image/png", page.as_slice())),
    ("timetable.jpg", image("image/jpeg", printed.as_slice())),
  ]
});

fn image(media_type: &str, bytes: impl Into<Arc<[u8]>>) -> Image {
  Image {
    media_type: media_type.to_owned(),
    bytes: bytes.into(),
  }
}

fn draw(ctx: &mut Ctx) -> Element {
  all([boxes(), pickers(ctx), without_accounts(ctx)])
}

fn boxes() -> Shown {
  let first = Begins {
    id: "message",
    text: "",
    pictures: 0,
    suggestion: None,
    is_last_refused: false,
    is_last_awaited: false,
    is_edited: false,
    is_waiting: false,
    is_sent: false,
    is_planned: false,
    agent: 0,
    state: State::Ready,
    works: false,
    has_row: true,
  };
  let of = |id, text, pictures| Begins {
    id,
    text,
    pictures,
    has_row: false,
    ..first
  };
  let lost = "The page still ends at 17:20, but the printed timetable has a ferry at 19:05. Where does it get lost?";
  let names = "Skip such a line as well, and test it in @tests/csv_rows.rs with @\"docs/two words.md\"";
  let earlier = "Run all tests, not only the new ones, and review the change.";
  let waits = "Review the change and run all tests, also those of the nightly import.";
  let which = "These are all pages of the winter timetable. Which ones miss the last ferry?";
  component("message_box::MessageBox")
    .within(COLUMN, "With the row under it, to try as in a chat", tried(first))
    .within(
      COLUMN,
      "With the next message suggested, which Tab takes",
      tried(Begins {
        suggestion: Some("Commit this and push"),
        ..of("message-suggested", "", 0)
      }),
    )
    .within(
      COLUMN,
      "With files that are named",
      tried(of("message-names", names, 0)),
    )
    .within(
      COLUMN,
      "With a command that goes with it",
      tried(of(
        "message-command",
        "/plan Skip blank lines in the nightly import as well",
        0,
      )),
    )
    .within(
      COLUMN,
      "With a command that needs words after it",
      tried(of("message-command-alone", "/plan", 0)),
    )
    .within(
      COLUMN,
      "With a web address",
      tried(of(
        "message-web",
        "/plan Check https://ferries.example/ in @src/import.rs",
        0,
      )),
    )
    .within(COLUMN, "With pictures", tried(of("message-pictures", lost, 2)))
    .within(
      COLUMN,
      "While they are prepared",
      tried(Begins {
        state: State::OnItsWay,
        ..of("message-prepared", lost, 2)
      }),
    )
    .within(
      COLUMN,
      "While one is still being read",
      tried(Begins {
        is_last_awaited: true,
        state: State::AwaitsPictures,
        ..of("message-awaited", lost, 2)
      }),
    )
    .within(
      COLUMN,
      "While pictures are being chosen",
      tried(Begins {
        state: State::AwaitsPictures,
        ..of("message-choosing", lost, 0)
      }),
    )
    .within(
      COLUMN,
      "While an agent works",
      tried(Begins {
        agent: 1,
        works: true,
        ..of("message-works", "", 0)
      }),
    )
    .within(
      COLUMN,
      "While an agent works, with something to send",
      tried(Begins {
        agent: 1,
        works: true,
        ..of("message-meanwhile", "Keep the old test for CRLF files as well.", 0)
      }),
    )
    .within(
      COLUMN,
      "A message that waits being changed",
      tried(Begins {
        is_waiting: true,
        works: true,
        ..of("message-changed", waits, 0)
      }),
    )
    .within(
      COLUMN,
      "A copy of a message that was sent before",
      tried(Begins {
        is_sent: true,
        works: true,
        ..of("message-sent-before", waits, 0)
      }),
    )
    .within(
      NARROWEST,
      "A message that waits being changed with the least room",
      tried(Begins {
        is_waiting: true,
        works: true,
        ..of("message-changed-narrow", waits, 0)
      }),
    )
    .within(
      COLUMN,
      "An earlier message being edited",
      tried(Begins {
        is_edited: true,
        ..of("message-edited", earlier, 0)
      }),
    )
    .within(
      COLUMN,
      "One with pictures being edited",
      tried(Begins {
        is_edited: true,
        ..of("message-edited-pictures", lost, 2)
      }),
    )
    .within(
      COLUMN,
      "A planned message being changed",
      tried(Begins {
        is_planned: true,
        ..of(
          "message-planned",
          "Review the change and run all tests, also those of the nightly import.",
          0,
        )
      }),
    )
    .within(COLUMN, "With many pictures", tried(of("message-many", which, 14)))
    .within(
      COLUMN,
      "After three rows they scroll",
      tried(of("message-scrolls", which, 40)),
    )
    .within(
      COLUMN,
      "The model sees none",
      tried(Begins {
        agent: BLIND,
        ..of("message-blind", "What is wrong on this page?", 1)
      }),
    )
    .within(
      COLUMN,
      "One was refused",
      tried(Begins {
        is_last_refused: true,
        ..of("message-refused", lost, 2)
      }),
    )
    .within(
      COLUMN,
      "Nobody would take it now",
      tried(Begins {
        state: State::CannotSend,
        ..of("message-cannot-send", "Add the night bus.", 0)
      }),
    )
    .within(
      COLUMN,
      "Without any account Enter leads to where one is added",
      tried(Begins {
        state: State::NoAccount,
        ..of("message-no-account", "Add the night bus.", 0)
      }),
    )
    .within(
      COLUMN,
      "While it is not known yet who would take it",
      tried(Begins {
        state: State::NotYet,
        ..of("message-not-yet", "Add the night bus.", 0)
      }),
    )
    .within(
      COLUMN,
      "More text than it shows",
      tried(of("message-long", LONG.as_str(), 0)),
    )
    .within(
      NARROWEST,
      "With the least room",
      tried(Begins {
        agent: BLIND,
        has_row: true,
        ..of("message-narrow", "", 6)
      }),
    )
    .within(
      NARROWEST,
      "The longest suggestion with the least room",
      tried(Begins {
        suggestion: Some(LONGEST_SUGGESTION),
        ..of("message-suggested-narrow", "", 0)
      }),
    )
    .within(
      NARROWEST,
      "Being edited with the least room",
      tried(Begins {
        is_edited: true,
        ..of("message-edited-narrow", earlier, 0)
      }),
    )
}

const LONGEST_SUGGESTION: &str = "Skip blank lines in the nightly import as well, add a test for a file that begins with one, \
                                  run all tests again, and then commit this with a message that names the ferry at 19:05 and \
                                  push the branch.";

static LONG: LazyLock<String> = LazyLock::new(|| {
  let lines: Vec<String> = (1..=14)
    .map(|line| format!("{line}. The ferry at {}:05 is missing.", line + 5))
    .collect();
  lines.join("\n")
});

fn pickers(ctx: &mut Ctx) -> Shown {
  let mut of = |id: &'static str, agent, model| {
    let picker = agent_picker(agent, model, false).id(id).on_click(|_| {});
    Row::new().max_width(ALL).child(picker.mount(ctx))
  };
  component("message_box::agent_picker")
    .state("An agent and its model", of("picker", AGENTS[0].0, AGENTS[0].1))
    .state(
      "An API of one’s own",
      of("picker-api", AGENTS[BLIND].0, AGENTS[BLIND].1),
    )
    .state("Without a model", of("picker-alone", "DeepSeek", ""))
    .state(
      "A long name",
      of("picker-long", "Ollama on the workstation in the studio", "gpt-5"),
    )
    .within(
      180.0,
      "With less room",
      of("picker-narrow", "OpenRouter", "anthropic/claude-opus-5.6 Extra high"),
    )
}

fn without_accounts(ctx: &mut Ctx) -> Shown {
  let mut of = |id: &'static str, is_needed| add_account(ctx, is_needed).id(id).on_click(|_| {}).mount(ctx);
  component("message_box::add_account")
    .state("In place of the agent, without any account", of("add-account", false))
    .state("Once somebody wanted to send", of("add-account-needed", true))
}

fn tried(begins: Begins) -> Element {
  Element::component_keyed::<Tried>(begins.id, begins)
}

#[derive(Clone, Copy, PartialEq)]
struct Begins {
  id: &'static str,
  text: &'static str,
  pictures: usize,
  suggestion: Option<&'static str>,
  is_last_refused: bool,
  is_last_awaited: bool,
  is_edited: bool,
  is_waiting: bool,
  is_sent: bool,
  is_planned: bool,
  agent: usize,
  state: State,
  works: bool,
  has_row: bool,
}

#[derive(Clone, PartialEq)]
struct Held {
  attached: Attached,
  /// One that was pasted has none.
  name: Option<String>,
}

#[derive(Clone, PartialEq)]
enum Said {
  Yours { text: String, pictures: Vec<Picture> },
  Answered { agent: usize },
  Stopped { agent: usize },
}

#[derive(Clone)]
struct Chat {
  id: &'static str,
  text: Signal<String>,
  taken: Signal<u64>,
  edits: Signal<Option<Edits>>,
  held: Signal<Vec<Held>>,
  said: Signal<Vec<Said>>,
  left_out: Signal<Option<String>>,
  state: Signal<State>,
  works: Signal<bool>,
  chosen: Signal<usize>,
  at_work: Signal<usize>,
  names: Signal<Option<Names>>,
  next: Arc<AtomicU64>,
  dialogs: Dialogs<Own>,
  add: ElementRef,
  is_account_needed: Signal<bool>,
  focus: FocusHandle,
}

struct Tried {
  chat: Chat,
  focus: Signal<u64>,
  agent: Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

fn in_the_evening(clock: &Clock) -> Edits {
  Edits::Planned(Times {
    next: clock.now() + FROM_14_20_TO_18_30,
    every: None,
    clock: "18:30".to_owned(),
    end: None,
  })
}

impl Component for Tried {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = *ctx.props::<Begins>();
    let chat = Chat {
      id: begins.id,
      text: Signal::new(begins.text.to_owned()),
      taken: Signal::new(0),
      edits: Signal::new(match begins {
        Begins { is_edited: true, .. } => Some(Edits::Earlier),
        Begins { is_waiting: true, .. } => Some(Edits::Waiting),
        Begins { is_sent: true, .. } => Some(Edits::Sent),
        Begins { is_planned: true, .. } => Some(in_the_evening(&Clock::of(ctx))),
        _ => None,
      }),
      held: Signal::new(Vec::new()),
      said: Signal::new(Vec::new()),
      left_out: Signal::new(None),
      state: Signal::new(begins.state),
      works: Signal::new(begins.works),
      chosen: Signal::new(begins.agent),
      at_work: Signal::new(begins.agent),
      names: Signal::new(None),
      next: Arc::default(),
      dialogs: Dialogs::of(ctx),
      add: ElementRef::new(),
      is_account_needed: Signal::new(false),
      focus: ctx.focus_handle(),
    };
    for _ in 0..begins.pictures {
      chat.attach_own();
    }
    if begins.is_last_refused {
      chat.held.update(|held| {
        if let Some(last) = held.last_mut() {
          last.attached.is_refused = true;
        }
      });
    }
    if begins.is_last_awaited {
      chat.held.update(|held| {
        if let Some(last) = held.last_mut() {
          last.attached.is_being_prepared = true;
          last.attached.image.bytes = Arc::default();
        }
      });
    }
    let works = ctx.create_timeout(WORKS, {
      let chat = chat.clone();
      move || chat.ends(|agent| Said::Answered { agent })
    });
    let prepares = ctx.create_timeout(PREPARES, {
      let (chat, works) = (chat.clone(), works.clone());
      move || chat.is_taken(&works)
    });
    ctx.provide(Slash(Arc::new(Practice)));
    ctx.provide(SameBox::new(chat.taken.clone()));
    let agent = match begins.state {
      State::NoAccount => adds(&chat),
      _ => picks(&chat, Handle::new(ctx)),
    };
    let on_press = {
      let chat = chat.clone();
      Arc::new(move |press| chat.hears(press, &prepares, &works))
    };
    Self {
      chat,
      focus: Signal::new(0),
      agent,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let begins = *ctx.props::<Begins>();
    let (works, said) = (self.chat.works.get(), self.chat.said.get());
    let at_work = AGENTS[self.chat.at_work.get()].0;
    let message = MessageBox {
      id: begins.id.into(),
      text: self.chat.text.clone(),
      hint: match works {
        true => format!("{at_work} is working"),
        _ if said.is_empty() => "Describe a task, / for commands, @ for files".to_owned(),
        _ => "Ask for a follow-up".to_owned(),
      },
      suggestion: begins.suggestion.map(Into::into),
      edits: self.chat.edits.get(),
      pictures: labelled(&self.chat.held.get()),
      sees_no_pictures: self.chat.chosen.get() == BLIND,
      state: self.chat.state.get(),
      agent_works: works,
      delivery: simpleharness_ui::message_box::Delivery {
        queue_after: works.then(|| at_work.to_owned()),
        can_steer: works && self.chat.chosen.get() == self.chat.at_work.get(),
        card_has_enter: false,
      },
      focus: self.focus.clone(),
      caret: Signal::new(None),
      names_files: true,
      names: self.chat.names.clone(),
      agent: self.agent.clone(),
      on_press: self.on_press.clone(),
    };
    let left_out = self.chat.left_out.get().map(|why| {
      let left_out = self.chat.left_out.clone();
      refused(ctx, &format!("{}-close", begins.id), &why, move || set(&left_out, None))
    });
    let row = begins.has_row.then(|| {
      under_box::tried(under_box::Begins {
        id: if begins.id == "message" { "row" } else { "row-of-narrow" },
        project: "ferry-times",
        is_new: true,
        computer: None,
        works: None,
        account: "Personal",
        trouble: None,
        mode: Mode::Write,
        plans_first: false,
      })
    });
    let writes = Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .with_children(left_out)
      .child(message)
      .with_children(row);
    Column::new()
      .width(ALL)
      .spacing(Space::Lg)
      .with_children(said.iter().enumerate().flat_map(|(at, said)| {
        let id = format!("{}-said-{at}", begins.id);
        shown(ctx, &id, said)
      }))
      .child(writes)
  }
}

fn adds(chat: &Chat) -> Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync> {
  let chat = chat.clone();
  Arc::new(move |ctx| {
    let add = add_account(ctx, chat.is_account_needed.get()).id(format!("{}-add-account", chat.id));
    add.ref_element(chat.add.clone()).on_click(|_| {}).mount(ctx)
  })
}

fn picks(chat: &Chat, handle: Handle) -> Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync> {
  let (id, chosen) = (format!("{}-agent", chat.id), chat.chosen.clone());
  Arc::new(move |ctx| {
    let now = chosen.get();
    let (agent, model) = AGENTS[now];
    let agents = AGENTS.iter().enumerate().map(|(at, (agent, model))| {
      let chosen = chosen.clone();
      item(agent)
        .id(format!("{id}-{at}"))
        .icon(words::agent_symbol(agent))
        .detail(model)
        .checked(at == now)
        .on_select(move || set(&chosen, at))
    });
    let picker = handle.on(agent_picker(agent, model, handle.is_open())).id(id.clone());
    let agents = menu(&handle)
      .id(format!("{id}-menu"))
      .width(300.0)
      .placement(Placement::TopEnd)
      .offset(-Space::Xxs.px(), Space::Md.px() + Space::Xxs.px())
      .items(agents);
    Column::new().child(picker.mount(ctx)).child(agents).into()
  })
}

fn labelled(held: &[Held]) -> Arc<[Attached]> {
  let of = held.len();
  let labelled = held.iter().enumerate().map(|(at, Held { attached, name })| {
    let name = name.as_deref().map(|name| format!(" · {name}")).unwrap_or_default();
    Attached {
      label: format!("{} of {of}{name}", at + 1),
      ..attached.clone()
    }
  });
  labelled.collect()
}

fn shown(ctx: &mut Ctx, id: &str, said: &Said) -> Vec<Element> {
  match said {
    Said::Yours { text, pictures } => {
      let has_text = !text.trim().is_empty();
      let pictures = (!pictures.is_empty()).then(|| {
        let pictures = Row::new()
          .width(ALL)
          .wrap()
          .spacing(Space::Sm)
          .justify(Justify::End)
          .with_children(pictures.iter().cloned());
        pictures.into()
      });
      pictures
        .into_iter()
        .chain(has_text.then(|| message(id, text).key(id.to_owned())))
        .collect()
    }
    Said::Answered { agent } => {
      let (agent, model) = AGENTS[*agent];
      let answer = note("Nobody reads the handbook, so this is all there is to say.");
      vec![byline(agent, model), answer.into()]
    }
    Said::Stopped { agent } => vec![stopped(ctx, id, &format!("You stopped {} here.", AGENTS[*agent].0), [])],
  }
}

impl Chat {
  fn hears(&self, press: Press, prepares: &Timeout, works: &Timeout) {
    match press {
      Press::Send | Press::Steer => {
        self.held.update(|held| {
          for one in held {
            one.attached.is_refused = false;
          }
        });
        set(&self.left_out, None);
        if self.held.with_untracked(Vec::is_empty) {
          self.is_taken(works);
        } else {
          set(&self.state, State::OnItsWay);
          prepares.restart();
        }
      }
      Press::TakeBack => {
        prepares.cancel();
        set(&self.state, State::Ready);
      }
      Press::Stop => {
        works.cancel();
        self.ends(|agent| Said::Stopped { agent });
      }
      Press::Attach => self.attach_own(),
      Press::Pasted(picture) => match picture.to_png() {
        Ok(png) => self.attach(None, image("image/png", png)),
        Err(why) => set(&self.left_out, Some(format!("The picture was left out: {why}"))),
      },
      Press::Files(files) => self.attach_files(&files),
      Press::SendWithoutAccount => {
        set(&self.is_account_needed, true);
        self.focus.focus(&self.add);
      }
      Press::StopsEditing | Press::DoesNotSend | Press::SendLater(_) => self.is_emptied(),
      Press::GoesBack(_) | Press::GoesForward(_) | Press::SendWaiting => {}
      Press::LooksFor(letters) => set(&self.names, letters.map(|letters| file_menu::found(&letters))),
    }
  }

  fn is_taken(&self, works: &Timeout) {
    let held = labelled(&self.held.get_untracked());
    let (of, large) = (held.len(), all_large(&held));
    let pictures = held.iter().enumerate().map(|(at, attached)| Picture {
      id: format!("{}-sent", attached.id).into(),
      label: format!("Picture {} of {of}", at + 1),
      got: Got::There(attached.image.clone()),
      whose: Whose::Yours,
      on_open: opens(&self.dialogs, &large, at),
    });
    let yours = Said::Yours {
      text: self.text.get_untracked().trim().to_owned(),
      pictures: pictures.collect(),
    };
    self.said.update(|said| said.push(yours));
    self.taken.update(|taken| *taken += 1);
    self.is_emptied();
    set(&self.at_work, self.chosen.get_untracked());
    set(&self.state, State::Ready);
    set(&self.works, true);
    works.restart();
  }

  fn is_emptied(&self) {
    self.held.set(Vec::new());
    self.text.set(String::new());
    set(&self.edits, None);
  }

  fn ends(&self, how: impl Fn(usize) -> Said) {
    let agent = self.at_work.get_untracked();
    self.said.update(|said| said.push(how(agent)));
    set(&self.works, false);
  }

  fn attach_own(&self) {
    let at = self.held.with_untracked(Vec::len) % OWN.len();
    let (name, image) = &OWN[at];
    self.attach(Some((*name).to_owned()), image.clone());
  }

  fn attach(&self, name: Option<String>, image: Image) {
    let number = self.next.fetch_add(1, Ordering::Relaxed);
    let id: Arc<str> = format!("{}-picture-{number}", self.id).into();
    let on_remove = {
      let (held, id) = (self.held.clone(), id.clone());
      Arc::new(move || held.update(|held| held.retain(|one| one.attached.id != id)))
    };
    let on_open = {
      let (held, dialogs, id) = (self.held.clone(), self.dialogs.clone(), id.clone());
      Arc::new(move || {
        let held = labelled(&held.get_untracked());
        if let Some(at) = held.iter().position(|one| one.id == id) {
          open(&dialogs, all_large(&held), at);
        }
      })
    };
    let attached = Attached {
      id,
      image,
      label: String::new(),
      is_refused: false,
      is_being_prepared: false,
      on_open,
      on_remove,
    };
    self.held.update(|held| held.push(Held { attached, name }));
  }

  fn attach_files(&self, files: &[impl AsRef<Path>]) {
    let mut left_out = Vec::new();
    for file in files.iter().map(AsRef::as_ref) {
      let ending = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
      let kind = KINDS.iter().find(|(of, _)| *of == ending);
      let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
      match kind.and_then(|(_, kind)| Some((kind, fs::read(file).ok()?))) {
        Some((kind, bytes)) => self.attach(Some(name), image(kind, bytes)),
        None => left_out.push(name),
      }
    }
    let why = (!left_out.is_empty()).then(|| {
      let (names, was) = (left_out.join(", "), if left_out.len() == 1 { "was" } else { "were" });
      format!("{names} {was} left out. Only pictures can be sent: PNG, JPEG, GIF and WebP.")
    });
    set(&self.left_out, why);
  }
}

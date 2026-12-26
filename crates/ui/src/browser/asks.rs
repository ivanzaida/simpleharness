use std::fmt;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Row, Text};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::{Button, ButtonSize};
use simpleharness_link::visible::written_out;

use super::ALL;
use super::instead::Fault;
use super::small_box::{buttons, card, over_the_page};
use crate::controls::{input, main, quiet, scroll, secret, switch};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::signals::set;
use crate::theme::{Shade, Space, Type, height};
use crate::words::{in_lines, in_one_line};

const WIDE: f32 = 300.0;
/// A page can say more than anybody reads, or a computer draws.
const MOST_LETTERS: usize = 10_000;
const MOST_IN_A_LABEL: usize = 200;
/// The box without its text, and what each field and a switch add to it.
const BESIDE_THE_TEXT: f32 = 132.0;
const FIELD: f32 = height::FIELD + Space::Md.px();
const SWITCH: f32 = height::LINE;
const LOWEST: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
  Location,
  Camera,
  Microphone,
  Notifications,
  Sensors,
  ReadClipboard,
  ManyDownloads,
  Files,
  Autoplay,
  LocalFonts,
  Midi,
  PlaceWindows,
  SomethingElse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
  Says { text: Arc<str> },
  Confirm { text: Arc<str> },
  Prompt { text: Arc<str>, suggested: Arc<str> },
  Leave,
  SignIn,
  Certificate { fault: Fault, to: Arc<str>, by: Arc<str> },
  Wishes(Wish),
}

#[derive(Clone, PartialEq, Eq)]
pub enum Given {
  No,
  Yes,
  Text(String),
  SignIn { name: String, password: String },
}

impl fmt::Debug for Given {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::No => "No",
      Self::Yes => "Yes",
      Self::Text(_) => "Text",
      Self::SignIn { .. } => "SignIn",
    })
  }
}

/// It needs what it fills to have a height.
#[derive(Clone)]
pub struct PageAsks {
  pub number: u64,
  /// Empty for a page that a script has written.
  pub site: Arc<str>,
  pub asks: Question,
  pub can_be_hushed: bool,
  /// The focus goes into it when this is another number than before, also as it comes, unless that is 0.
  pub asks_for_focus: u64,
  /// Also told whether the answer is to last. Made once, in `create`.
  pub on_press: Arc<dyn Fn(u64, Given, bool) + Send + Sync>,
}

impl PartialEq for PageAsks {
  fn eq(&self, other: &Self) -> bool {
    (self.number, &self.site, &self.asks) == (other.number, &other.site, &other.asks)
      && (self.can_be_hushed, self.asks_for_focus) == (other.can_be_hushed, other.asks_for_focus)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<PageAsks> for Element {
  fn from(asks: PageAsks) -> Self {
    Element::component_keyed::<Drawn>(format!("browser-asks-{}", asks.number), asks)
  }
}

struct Drawn {
  keys: Keys,
  begins: ElementRef,
  asked: Ref<u64>,
  around: ElementRef,
  room: Signal<f32>,
  text: Signal<String>,
  password: Signal<String>,
  lasts: Signal<bool>,
}

impl Component for Drawn {
  type Props = PageAsks;

  fn create(ctx: &mut Ctx) -> Self {
    let suggested = match &ctx.props::<PageAsks>().asks {
      Question::Prompt { suggested, .. } => suggested.to_string(),
      _ => String::new(),
    };
    let (around, room) = (ElementRef::new(), ctx.signal(0.0));
    around.observe_rect_before_paint({
      let room = room.clone();
      move |rect| set(&room, rect.height)
    });
    Self {
      keys: Keys::of(ctx),
      begins: ElementRef::new(),
      asked: ctx.create_ref(0),
      around,
      room,
      text: Signal::new(suggested),
      password: Signal::new(String::new()),
      lasts: Signal::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PageAsks {
      number,
      site,
      asks,
      can_be_hushed,
      asks_for_focus,
      on_press,
    } = ctx.props::<PageAsks>().clone();
    if self.asked.get() != asks_for_focus {
      self.asked.set(asks_for_focus);
      if asks_for_focus != 0 {
        ctx.focus(&self.begins);
      }
    }
    let (words, room) = (Words::of(ctx), self.room.get());
    let gives = {
      let lasts = self.lasts.clone();
      Arc::new(move |given: Given| on_press(number, given, lasts.get_untracked()))
    };
    let main_answer = self.main_answer(&asks);
    let on_key = {
      let (keys, gives, answer, asks) = (self.keys.clone(), gives.clone(), main_answer.clone(), asks.clone());
      move |event: KeyboardEvent| {
        if !event.focus_within || event.composing || event.default_prevented() || keys.is_held() {
          return;
        }
        let is_plain = !(event.ctrl || event.alt || event.shift || event.meta);
        match event.key.as_str() {
          "Escape" => gives(asks.given_up()),
          "Enter" if is_plain && !event.focus_takes_enter => gives(answer()),
          // With any other Enter lurq takes the focus out of a field, and the next key would be for the window.
          "Enter" if !event.focus_takes_enter => {}
          _ => return,
        }
        event.stop_propagation();
        event.prevent_default();
      }
    };
    let button = |button: Button, id: &'static str, answer: Arc<dyn Fn() -> Given + Send + Sync>| {
      let gives = gives.clone();
      let gives = self.keys.presses().once(id, move || gives(answer()));
      button.size(ButtonSize::Sm).id(id).on_click(gives)
    };
    let Labels { other, main: label } = asks.labels(&words);
    let other = other.map(|(label, given)| {
      let answer = Arc::new(move || given.clone());
      button(quiet(&label), "browser-asks-other", answer)
    });
    let title = asks.title(&words, &site);
    let fields = self.fields(&words, &asks);
    let main = button(main(&label), "browser-asks-main", main_answer);
    let main = match fields {
      Some(_) => Row::new().child(main),
      None => Row::new().ref_element(self.begins.clone()).child(main),
    };
    let lasts = asks.lasts(&words, can_be_hushed);
    let texts = asks.says(&words).into_iter().map(|(text, shade)| {
      let text = Text::new(&text).variant(Type::Label.wrapped()).color(shade);
      Element::from(text.width(ALL))
    });
    let texts: Vec<_> = texts.collect();
    let texts = (!texts.is_empty()).then(|| {
      let texts = Column::new().width(ALL).spacing(Space::Xxs).with_children(texts);
      let takes = |is_there: bool, height: f32| if is_there { height } else { 0.0 };
      let beside = BESIDE_THE_TEXT + takes(fields.is_some(), FIELD) + takes(lasts.is_some(), SWITCH);
      let highest = (room - beside).max(LOWEST);
      scroll(texts).id("browser-asks-text").max_height(highest)
    });
    let says = Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .child(
        Text::new(&title)
          .variant(Type::Label.wrapped())
          .color(Shade::Soft)
          .width(ALL),
      )
      .with_children(texts);
    let lasts = lasts.map(|label| {
      let switch = switch(&label).bind(self.lasts.clone()).id("browser-asks-lasts");
      let label = Text::new(&label).variant(Type::Label.wrapped());
      Row::new()
        .width(ALL)
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .child(Column::new().flex(1.0).min_width(0.0).child(label))
        .child(switch)
    });
    let card = card("browser-asks", title)
      .width(WIDE)
      .child(says)
      .with_children(fields)
      .with_children(lasts)
      .child(buttons(other.map(Element::from).into_iter().chain([main.into()])));
    let holds = Column::new()
      .width(ALL)
      .min_height(room)
      .padding(Space::Lg)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(card);
    // Wherever one presses in it, it has the keys from then on.
    over_the_page()
      .focusable(true)
      .ref_element(self.around.clone())
      .on_key_down(on_key)
      .child(scroll(holds).focusable(false).height(ALL))
  }
}

impl Drawn {
  fn main_answer(&self, asks: &Question) -> Arc<dyn Fn() -> Given + Send + Sync> {
    let (text, password) = (self.text.clone(), self.password.clone());
    match asks {
      Question::Says { .. } | Question::Confirm { .. } => Arc::new(|| Given::Yes),
      Question::Prompt { .. } => Arc::new(move || Given::Text(text.get_untracked())),
      Question::SignIn => Arc::new(move || Given::SignIn {
        name: text.get_untracked(),
        password: password.get_untracked(),
      }),
      Question::Leave | Question::Certificate { .. } | Question::Wishes(_) => Arc::new(|| Given::No),
    }
  }

  fn fields(&self, words: &Words, asks: &Question) -> Option<Column> {
    let fields = Column::new().width(ALL).spacing(Space::Md);
    let begins = |field: Element| Row::new().width(ALL).ref_element(self.begins.clone()).child(field);
    match asks {
      Question::Prompt { text, .. } => {
        let label: String = in_one_line(text).chars().take(MOST_IN_A_LABEL).collect();
        let field = input(&label, &self.text).id("browser-asks-answer");
        Some(fields.child(begins(field.into())))
      }
      Question::SignIn => {
        let (name, password) = (words.t("browser.web.user"), words.t("browser.web.password"));
        let field = input(&name, &self.text).placeholder(&name).id("browser-asks-name");
        let secret = secret(&password, &self.password)
          .placeholder(&password)
          .id("browser-asks-password");
        Some(fields.child(begins(field.into())).child(secret))
      }
      _ => None,
    }
  }
}

struct Labels {
  other: Option<(Arc<str>, Given)>,
  main: Arc<str>,
}

impl Question {
  fn given_up(&self) -> Given {
    match self {
      Self::Says { .. } => Given::Yes,
      _ => Given::No,
    }
  }

  fn title(&self, words: &Words, site: &str) -> Arc<str> {
    let site = written_out(site);
    let (of_a_site, of_none) = match self {
      Self::Says { .. } => ("browser.asks.site_says", "browser.asks.page_says"),
      Self::Confirm { .. } | Self::Prompt { .. } => ("browser.asks.site_asks", "browser.asks.page_asks"),
      Self::SignIn => ("browser.asks.site_wants_a_name", "browser.asks.page_wants_a_name"),
      Self::Leave | Self::Certificate { .. } | Self::Wishes(_) if site.is_empty() => {
        return words.t("browser.asks.page_asks");
      }
      Self::Leave | Self::Certificate { .. } | Self::Wishes(_) => return site.into(),
    };
    match site.is_empty() {
      true => words.t(of_none),
      false => words.t_args(of_a_site, [("site", site)]),
    }
  }

  fn says(&self, words: &Words) -> Vec<(Arc<str>, Shade)> {
    let own = |text: &str| -> Arc<str> {
      let text = match text.char_indices().nth(MOST_LETTERS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
      };
      in_lines(&text).into()
    };
    match self {
      Self::Says { text } | Self::Confirm { text } | Self::Prompt { text, .. } => Some((own(text), Shade::Text))
        .filter(|(text, _)| !text.is_empty())
        .into_iter()
        .collect(),
      Self::SignIn => Vec::new(),
      Self::Leave => vec![
        (words.t("browser.web.leave_title"), Shade::Text),
        (words.t("browser.web.leave_text"), Shade::Soft),
      ],
      Self::Certificate { fault, to, by } => {
        let short = |name: &str| in_one_line(name).chars().take(MOST_IN_A_LABEL).collect::<String>();
        let given = [("to", short(to)), ("by", short(by))];
        vec![
          (words.t("browser.instead.certificate.title"), Shade::Text),
          (fault.says(words), Shade::Soft),
          (words.t_args("browser.asks.certificate", given), Shade::Soft),
          (words.t("browser.web.risk"), Shade::Soft),
        ]
      }
      Self::Wishes(wish) => vec![(words.t(wish.says()), Shade::Text)],
    }
  }

  fn lasts(&self, words: &Words, can_be_hushed: bool) -> Option<Arc<str>> {
    match self {
      Self::Wishes(_) => Some(words.t("browser.web.remember")),
      Self::Says { .. } | Self::Confirm { .. } | Self::Prompt { .. } if can_be_hushed => {
        Some(words.t("browser.web.no_more"))
      }
      _ => None,
    }
  }

  fn labels(&self, words: &Words) -> Labels {
    let (other, main) = match self {
      Self::Says { .. } => (None, "browser.web.ok"),
      Self::Confirm { .. } | Self::Prompt { .. } => (Some(("common.cancel", Given::No)), "browser.web.ok"),
      Self::SignIn => (Some(("common.cancel", Given::No)), "browser.web.sign_in"),
      Self::Leave => (Some(("browser.web.leave", Given::Yes)), "browser.web.stay"),
      Self::Certificate { .. } => (
        Some(("browser.instead.open_anyway", Given::Yes)),
        "browser.instead.back",
      ),
      Self::Wishes(_) => (Some(("browser.web.allow", Given::Yes)), "browser.web.deny"),
    };
    Labels {
      other: other.map(|(label, given)| (words.t(label), given)),
      main: words.t(main),
    }
  }
}

impl Wish {
  fn says(self) -> &'static str {
    match self {
      Self::Location => "browser.asks.wishes.location",
      Self::Camera => "browser.asks.wishes.camera",
      Self::Microphone => "browser.asks.wishes.microphone",
      Self::Notifications => "browser.asks.wishes.notifications",
      Self::Sensors => "browser.asks.wishes.sensors",
      Self::ReadClipboard => "browser.asks.wishes.read_clipboard",
      Self::ManyDownloads => "browser.asks.wishes.many_downloads",
      Self::Files => "browser.asks.wishes.files",
      Self::Autoplay => "browser.asks.wishes.autoplay",
      Self::LocalFonts => "browser.asks.wishes.local_fonts",
      Self::Midi => "browser.asks.wishes.midi",
      Self::PlaceWindows => "browser.asks.wishes.place_windows",
      Self::SomethingElse => "browser.asks.wishes.something_else",
    }
  }
}

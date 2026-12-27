use std::mem;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use lurq::core::Signal;
use lurq_browser::{
  Dialog, Fault, ListItem, MenuItem, MenuKind, Permission, PickerFor, PickerKind, Reply, Request, Right, Rule, Rules,
  SignIn, Site, Sites, WebPage,
};
use simpleharness_ui::browser::{
  self, Choice, Chosen, Command, Given, Opens, Picker, Picks, PlaceInPage, Question, Wish,
};
use simpleharness_ui::signals::{Truth, set};
use simpleharness_ui::words::site;
use url::Url;

use crate::web::{Asked, Opened, Saved};

/// A page can ask for each picture in it who one is.
const MOST: usize = 20;

pub struct Asking {
  asks: Signal<Option<Asked>>,
  opens: Signal<Option<Opened>>,
  saves: Signal<Option<Saved>>,
  waiting: Truth<Waiting, Shown>,
  rules: Rules,
  has_the_keyboard: AtomicBool,
  is_left: AtomicBool,
  is_hushed: AtomicBool,
  dialogs: AtomicU64,
}

#[derive(Default)]
struct Waiting {
  asks: Vec<(Asked, Answers)>,
  opens: Option<(Opened, Chooses)>,
  saves: Vec<(Saved, PathBuf, Reply<PathBuf>)>,
  not_opened: Option<Shows>,
}

type Shown = (Option<Asked>, Option<Opened>, Option<Saved>);

enum Answers {
  Dialog(Dialog, Reply<String>),
  SignIn(Option<Site>, String, Vec<Reply<SignIn>>),
  Certificate(Shows, Vec<Reply<()>>),
  Permission(String, Permission, Vec<Reply<()>>),
}

/// The address, the fault, and to whom and by whom it was given.
type Shows = (String, Fault, String, String);

enum Chooses {
  Command(Reply<i32>),
  Choice(Reply<usize>),
  Value(Reply<String>),
}

fn next_number() -> u64 {
  static NEXT: AtomicU64 = AtomicU64::new(1);
  NEXT.fetch_add(1, Ordering::Relaxed)
}

fn site_of(address: &str) -> Arc<str> {
  let address = Url::parse(address).ok();
  address.map(|address| site(&address)).unwrap_or_default().into()
}

impl Asking {
  pub fn new(rules: Rules) -> Self {
    let (asks, opens, saves) = (Signal::new(None), Signal::new(None), Signal::new(None));
    let show = {
      let (asks, opens, saves) = (asks.clone(), opens.clone(), saves.clone());
      move |(asked, opened, saved): Shown| {
        set(&asks, asked);
        set(&opens, opened);
        set(&saves, saved);
      }
    };
    Self {
      asks,
      opens,
      saves,
      waiting: Truth::new(Waiting::default(), Waiting::says, show),
      rules,
      has_the_keyboard: AtomicBool::new(false),
      is_left: AtomicBool::new(false),
      is_hushed: AtomicBool::new(false),
      dialogs: AtomicU64::new(0),
    }
  }

  pub fn asks(&self) -> &Signal<Option<Asked>> {
    &self.asks
  }

  pub fn opens(&self) -> &Signal<Option<Opened>> {
    &self.opens
  }

  pub fn saves(&self) -> &Signal<Option<Saved>> {
    &self.saves
  }

  pub fn rules(&self) -> &Rules {
    &self.rules
  }

  pub fn has_the_keyboard(&self, has: bool) {
    self.has_the_keyboard.store(has, Ordering::Relaxed);
  }

  pub fn takes(&self, request: Request, page: Option<&WebPage>) -> Option<Request> {
    let has_the_keyboard = self.has_the_keyboard.load(Ordering::Relaxed);
    match request {
      Request::Dialog { kind, .. } if kind != Dialog::Leave && self.hushes() => {
        request.by_default();
      }
      Request::Dialog {
        address,
        kind,
        text,
        suggested,
        reply,
      } => {
        let text = text.into();
        let asks = match kind {
          Dialog::Alert => Question::Says { text },
          Dialog::Confirm => Question::Confirm { text },
          Dialog::Prompt => Question::Prompt {
            text,
            suggested: suggested.into(),
          },
          Dialog::Leave => Question::Leave,
        };
        let can_be_hushed = kind != Dialog::Leave && self.dialogs.fetch_add(1, Ordering::Relaxed) > 0;
        self.asks_one_more(&address, asks, can_be_hushed, Answers::Dialog(kind, reply));
      }
      Request::SignIn { address, realm, reply } => {
        let site = Site::of(&address).ok();
        // Each picture behind it asks for the same.
        let reply = self.joins(
          |answers| match answers {
            Answers::SignIn(own, of, replies) if site.is_some() && (&*own, &*of) == (&site, &realm) => Some(replies),
            _ => None,
          },
          reply,
        );
        if let Some(reply) = reply {
          let answers = Answers::SignIn(site, realm, vec![reply]);
          self.asks_one_more(&address, Question::SignIn, false, answers);
        }
      }
      Request::BadCertificate {
        address,
        fault,
        issued_to,
        issued_by,
        reply,
      } => {
        let shows = (address, fault, issued_to, issued_by);
        // WebKit asks for each connection that it opens, and tries another one after a no.
        if self
          .waiting
          .change(|waiting| waiting.not_opened.as_ref() == Some(&shows))
        {
          return None;
        }
        let reply = self.joins(
          |answers| match answers {
            Answers::Certificate(own, replies) if *own == shows => Some(replies),
            _ => None,
          },
          reply,
        );
        if let Some(reply) = reply {
          let (address, _, to, by) = &shows;
          let asks = Question::Certificate {
            fault: of_certificate(fault),
            to: to.as_str().into(),
            by: by.as_str().into(),
          };
          self.asks_one_more(&address.clone(), asks, false, Answers::Certificate(shows, vec![reply]));
        }
      }
      Request::Permission { site, what, reply } => match self.rules.decide(&site, &Right::Permission(what)) {
        Some(true) => reply.allow(),
        Some(false) => reply.refuse(),
        None => {
          let reply = self.joins(
            |answers| match answers {
              Answers::Permission(own, wish, replies) if (&*own, *wish) == (&site, what) => Some(replies),
              _ => None,
            },
            reply,
          );
          if let Some(reply) = reply {
            let answers = Answers::Permission(site.clone(), what, vec![reply]);
            self.asks_one_more(&site, Question::Wishes(wish(what)), false, answers);
          }
        }
      },
      Request::Download {
        address,
        suggested,
        size,
        reply,
      } => {
        let file = suggested.file_name().map(|name| name.to_string_lossy().into_owned());
        let saved = Saved {
          number: next_number(),
          site: site_of(&address),
          file: file.unwrap_or_default().into(),
          bytes: size,
        };
        let refused = self.waiting.change(|waiting| {
          if waiting.saves.len() < MOST {
            waiting.saves.push((saved, suggested, reply));
            return None;
          }
          Some(reply)
        });
        drop(refused);
      }
      // A page can ask for these some seconds after it was pressed, and the person may be writing elsewhere by then.
      Request::Menu { .. } | Request::List { .. } | Request::Picker { .. } | Request::Files { .. }
        if !has_the_keyboard => {}
      Request::Menu { of, items, reply } => {
        let at = page.map(|page| place(page, [f64::from(of.at.0), f64::from(of.at.1), 0.0, 0.0]));
        let commands: Vec<_> = items.into_iter().filter_map(command).collect();
        if !commands.is_empty() {
          self.opens_one(at, Opens::Menu(commands.into()), Chooses::Command(reply));
        }
      }
      Request::List {
        at,
        items,
        chosen,
        reply,
      } => {
        if !items.is_empty() {
          let choices: Vec<_> = items.into_iter().map(choice).collect();
          let list = Opens::List {
            choices: choices.into(),
            chosen,
          };
          self.opens_one(page.map(|page| place(page, at)), list, Chooses::Choice(reply));
        }
      }
      Request::Picker { of, reply } => {
        let at = page.map(|page| place(page, of.at));
        self.opens_one(at, Opens::Picker(picker(of)), Chooses::Value(reply));
      }
      other => return Some(other),
    }
    None
  }

  /// One that is left behind asks no more: else a page that asks again and again would never be left.
  fn hushes(&self) -> bool {
    self.is_hushed.load(Ordering::Relaxed) || self.is_left.load(Ordering::Relaxed)
  }

  fn asks_one_more(&self, address: &str, asks: Question, can_be_hushed: bool, answers: Answers) {
    let asked = Asked {
      number: next_number(),
      site: site_of(address),
      asks,
      can_be_hushed,
    };
    let refused = self.waiting.change(|waiting| match waiting.asks.len() < MOST {
      true => {
        waiting.asks.push((asked, answers));
        // The page stands still behind it.
        (None, waiting.opens.take())
      }
      false => (Some(answers), None),
    });
    drop(refused);
  }

  fn joins<T>(&self, same: impl Fn(&mut Answers) -> Option<&mut Vec<Reply<T>>>, reply: Reply<T>) -> Option<Reply<T>> {
    self.waiting.change(|waiting| {
      let replies = waiting.asks.iter_mut().find_map(|(_, answers)| same(answers));
      match replies {
        Some(replies) => {
          replies.push(reply);
          None
        }
        None => Some(reply),
      }
    })
  }

  fn opens_one(&self, at: Option<PlaceInPage>, opens: Opens, chooses: Chooses) {
    let opened = at.map(|at| Opened {
      number: next_number(),
      at,
      opens,
    });
    let refused = self
      .waiting
      .change(|waiting| mem::replace(&mut waiting.opens, opened.map(|opened| (opened, chooses))));
    drop(refused);
  }

  /// Says whether the page stays although somebody has sent it away.
  pub fn answers(&self, number: u64, given: Given, lasts: bool) -> bool {
    let answered = self.waiting.change(|waiting| {
      let at = waiting.asks.iter().position(|(asked, _)| asked.number == number)?;
      Some(waiting.asks.remove(at).1)
    });
    let Some(answers) = answered else { return false };
    match (answers, given) {
      (Answers::Dialog(kind, reply), given) => {
        if lasts {
          self.is_hushed.store(true, Ordering::Relaxed);
        }
        let stays = kind == Dialog::Leave && given == Given::No;
        if stays {
          self.is_left.store(false, Ordering::Relaxed);
        }
        match given {
          Given::Yes => reply.give(String::new()),
          Given::Text(text) => reply.give(text),
          Given::No | Given::SignIn { .. } => reply.refuse(),
        }
        return stays;
      }
      (Answers::SignIn(_, _, replies), Given::SignIn { name, password }) => {
        for reply in replies {
          reply.give(SignIn {
            user: name.clone(),
            password: password.clone(),
          });
        }
      }
      (Answers::Certificate(_, replies), Given::Yes) => replies.into_iter().for_each(Reply::allow),
      (Answers::Permission(address, what, replies), given) => {
        let allowed = given == Given::Yes;
        if let (true, Ok(site)) = (lasts, Site::of(&address)) {
          self.rules.set(Rule {
            sites: Sites::Site(site),
            right: Right::Permission(what),
            allowed,
            always: true,
          });
        }
        for reply in replies {
          match allowed {
            true => reply.allow(),
            false => reply.refuse(),
          }
        }
      }
      // What is let go of is refused.
      (Answers::Certificate(shows, replies), _) => {
        self.waiting.change(|waiting| waiting.not_opened = Some(shows));
        drop(replies);
      }
      (Answers::SignIn(..), _) => {}
    }
    false
  }

  /// Says whether something else stands in the field now.
  pub fn chooses(&self, number: u64, chosen: Option<Chosen>) -> bool {
    let opened = self.waiting.change(|waiting| {
      let is_it = |(opened, _): &mut (Opened, Chooses)| opened.number == number;
      waiting.opens.take_if(is_it)
    });
    let (Some((Opened { opens, .. }, chooses)), Some(chosen)) = (opened, chosen) else {
      return false;
    };
    let is_another = match (&opens, &chosen) {
      (Opens::List { chosen: before, .. }, Chosen::Choice(choice)) => *before != Some(*choice),
      (Opens::Picker(picker), Chosen::Value(value)) => picker.value != *value,
      _ => false,
    };
    match (chooses, chosen) {
      (Chooses::Command(reply), Chosen::Command(command)) => reply.give(command),
      (Chooses::Choice(reply), Chosen::Choice(choice)) => reply.give(choice),
      (Chooses::Value(reply), Chosen::Value(value)) => reply.give(value),
      _ => {}
    }
    is_another
  }

  pub fn allows_to_save(&self, number: u64, may: bool) {
    let saved = self.waiting.change(|waiting| {
      let at = waiting.saves.iter().position(|(saved, ..)| saved.number == number)?;
      Some(waiting.saves.remove(at))
    });
    if let Some((_, path, reply)) = saved.filter(|_| may) {
      reply.give(path);
    }
  }

  /// Who comes back to a site that was refused is asked about it again.
  pub fn goes_somewhere(&self) {
    self.waiting.change(|waiting| waiting.not_opened = None);
  }

  /// The engine refuses all that a page has asked, also to save a file, once somebody sends it away.
  pub fn is_left(&self) {
    self.forgets_all();
    self.is_left.store(true, Ordering::Relaxed);
  }

  /// What it has asked while it was loading waits on.
  pub fn has_come_or_stays(&self) {
    self.is_left.store(false, Ordering::Relaxed);
  }

  pub fn is_over(&self) {
    self.forgets_all();
    self.is_left.store(false, Ordering::Relaxed);
  }

  /// Who one is, and whether a site is the one that it says, is asked before another page is there.
  pub fn is_another_page(&self) {
    let gone = self.waiting.change(|waiting| {
      let asked_before =
        |(_, answers): &(Asked, Answers)| matches!(answers, Answers::SignIn(..) | Answers::Certificate(..));
      let (stay, go) = mem::take(&mut waiting.asks)
        .into_iter()
        .partition::<Vec<_>, _>(asked_before);
      waiting.asks = stay;
      (go, waiting.opens.take())
    });
    drop(gone);
    self.is_left.store(false, Ordering::Relaxed);
    self.is_hushed.store(false, Ordering::Relaxed);
    self.dialogs.store(0, Ordering::Relaxed);
  }

  fn forgets_all(&self) {
    let gone = self.waiting.change(mem::take);
    drop(gone);
  }
}

impl Waiting {
  fn says(&self) -> Shown {
    (
      self.asks.first().map(|(asked, _)| asked.clone()),
      self.opens.as_ref().map(|(opened, _)| opened.clone()),
      self.saves.first().map(|(saved, ..)| saved.clone()),
    )
  }
}

fn of_certificate(fault: Fault) -> browser::Fault {
  match fault {
    Fault::Expired => browser::Fault::Expired,
    Fault::WrongName => browser::Fault::OtherSite,
    Fault::Untrusted => browser::Fault::Unknown,
    Fault::Revoked => browser::Fault::TakenBack,
    _ => browser::Fault::Other,
  }
}

fn wish(what: Permission) -> Wish {
  match what {
    Permission::Location => Wish::Location,
    Permission::Camera => Wish::Camera,
    Permission::Microphone => Wish::Microphone,
    Permission::Notifications => Wish::Notifications,
    Permission::Sensors => Wish::Sensors,
    Permission::ReadClipboard => Wish::ReadClipboard,
    Permission::ManyDownloads => Wish::ManyDownloads,
    Permission::Files => Wish::Files,
    Permission::Autoplay => Wish::Autoplay,
    Permission::LocalFonts => Wish::LocalFonts,
    Permission::Midi => Wish::Midi,
    Permission::WindowManagement => Wish::PlaceWindows,
    _ => Wish::SomethingElse,
  }
}

fn place(page: &WebPage, in_pixels: [f64; 4]) -> PlaceInPage {
  let [x, y, width, height] = in_pixels;
  let at = |x: f64, y: f64| page.in_window((x.round() as i32, y.round() as i32));
  let (origin, begin, end) = (at(0.0, 0.0), at(x, y), at(x + width, y + height));
  PlaceInPage {
    x: begin.0 - origin.0,
    y: begin.1 - origin.1,
    width: end.0 - begin.0,
    height: end.1 - begin.1,
  }
}

fn command(item: MenuItem) -> Option<Command> {
  match item.kind {
    MenuKind::Separator => Some(Command::Line),
    MenuKind::Command => Some(Command::Does {
      number: item.id,
      label: item.label.into(),
      shortcut: item.shortcut.into(),
      can_be: item.enabled,
    }),
    MenuKind::Checked(_) | MenuKind::Submenu(_) => None,
  }
}

fn choice(item: ListItem) -> Choice {
  Choice {
    number: item.number,
    label: item.label.into(),
    group: item.group.map(Arc::from),
    can_be: item.enabled,
  }
}

fn picker(of: PickerFor) -> Picker {
  Picker {
    picks: match of.kind {
      PickerKind::Date => Picks::Date,
      PickerKind::Month => Picks::Month,
      PickerKind::Week => Picks::Week,
      PickerKind::Time => Picks::Time,
      PickerKind::DateTime => Picks::DateTime,
      PickerKind::Color => Picks::Color,
    },
    value: of.value,
    min: of.min,
    max: of.max,
    step: of.step,
    suggested: of.suggested.into(),
    can_be_empty: !of.required,
  }
}

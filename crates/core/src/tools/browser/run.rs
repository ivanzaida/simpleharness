use std::collections::{BTreeMap, HashMap};
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use super::calls::Hands;
use super::guard::Guard;
use super::pages::Pages;
use crate::browser::{BrowserError, Fault, Host, Said, Script, Tab, Wrong};
use crate::tools::door::Asks;
use crate::tools::tool::Answer;
use crate::tools::web_fetch::from_outside;

/// Codex cuts what its scripts return at about 40,000 characters.
const LONGEST: usize = 39_500;
const MOST_SHOWN: usize = 37_000;
const MOST_KEPT: usize = 4 * 1024 * 1024;
const MOST_VALUES: usize = 2_000;
const LONGEST_LINE: usize = 120;
const LONGEST_FAULT: usize = 3_000;

enum End {
  Done,
  Failed { fault: Fault, line: Option<u32> },
  TooLong { line: Option<u32> },
}

struct Talk<'a> {
  script: Script,
  limit: Duration,
  guard: &'a Guard,
  shown: BTreeMap<u64, String>,
  letters: usize,
  took: Vec<(u64, u64)>,
  /// By call, so that the page's words in them do not get out as ours.
  faults: HashMap<u64, Fault>,
  line: Option<u32>,
}

impl Talk<'_> {
  async fn along<T>(&mut self, work: impl Future<Output = T>) -> Result<T, End> {
    let mut work = pin!(work);
    let guard = self.guard;
    let mut over = pin!(guard.clock().reaches(self.limit));
    loop {
      tokio::select! {
        done = &mut work => return Ok(done),
        said = self.script.next() => drop(self.hear(said)?),
        () = &mut over => return Err(End::TooLong { line: self.line }),
      }
    }
  }

  async fn next(&mut self) -> Result<Said, End> {
    let guard = self.guard;
    let mut over = pin!(guard.clock().reaches(self.limit));
    loop {
      tokio::select! {
        said = self.script.next() => if let Some(call) = self.hear(said)? {
          return Ok(call);
        },
        () = &mut over => return Err(End::TooLong { line: None }),
      }
    }
  }

  fn hear(&mut self, said: Result<Said, BrowserError>) -> Result<Option<Said>, End> {
    let failed = |fault: Fault, line| Err(End::Failed { fault, line });
    match said {
      Err(error) => failed(error.into(), self.line),
      Ok(Said::Show { show, text, cut }) => {
        self.letters += text.len();
        if self.letters > MOST_KEPT || self.shown.len() >= MOST_VALUES {
          return failed(Fault::new("It shows more and more without an end."), None);
        }
        let more = if cut { " [and more]" } else { "" };
        self.shown.insert(show, text + more);
        Ok(None)
      }
      Ok(Said::Took { took, upto }) => {
        self.took.push((took, upto));
        Ok(None)
      }
      Ok(Said::Failed { failed: of, text, line }) => {
        let fault = of.and_then(|call| self.faults.remove(&call));
        failed(fault.unwrap_or_else(|| Fault::with("The script failed.", text)), line)
      }
      Ok(Said::Done { .. }) => Err(End::Done),
      Ok(call) => Ok(Some(call)),
    }
  }
}

/// A page is only asked about while a script is there that can wait for the answer.
struct Attended<'a>(&'a mut super::pages::Kept);

impl<'a> Attended<'a> {
  fn begin(kept: &'a mut super::pages::Kept) -> Self {
    kept.tabs.iter().for_each(|tab| tab.attend(true));
    Self(kept)
  }
}

impl Drop for Attended<'_> {
  fn drop(&mut self) {
    self.0.tabs.iter().for_each(|tab| tab.attend(false));
  }
}

impl Pages {
  pub async fn run(self: Arc<Self>, code: String, asks: Asks) -> Result<Answer, String> {
    let mut kept = self.of(asks.who().helper).await;
    let script = Script::open(&self.browser).await.map_err(|error| error.to_string())?;
    if kept.tabs.iter().any(Tab::is_gone) {
      kept.lose("the browser itself has ended since");
    }
    if kept.tabs.is_empty() {
      let id = kept.next();
      kept.tabs.push(Tab::new(self.browser.clone(), id));
    }
    let ids: Vec<_> = kept.tabs.iter().map(|tab| tab.id).collect();
    match script.start(&self.browser, &code, &ids).await {
      Ok(()) => {}
      Err(Wrong::Browser(error)) => return Err(error),
      Err(Wrong::Syntax { line, text }) => {
        let place = place(&code, line)
          .map(|place| format!(" It is in {place}."))
          .unwrap_or_default();
        return Err(format!(
          "The script is no JavaScript, so nothing of it was run: {text}.{place}"
        ));
      }
    }
    let why_gone = kept.why_gone.take();
    let guard = Guard::new(asks, code.clone(), kept.given.clone(), kept.named.clone());
    let mut talk = Talk {
      script,
      limit: self.limit,
      guard: &guard,
      shown: BTreeMap::new(),
      letters: 0,
      took: Vec::new(),
      faults: HashMap::new(),
      line: None,
    };
    let attended = Attended::begin(&mut kept);
    let mut hands = Hands::new(self.browser.clone(), &self.pane, attended.0, &guard);
    let end = work(&mut talk, &mut hands).await;
    answer(&code, why_gone, end, talk, hands).await
  }
}

async fn work(talk: &mut Talk<'_>, hands: &mut Hands<'_>) -> End {
  match call_by_call(talk, hands).await {
    Err(End::Done) => {}
    Err(end) => return end,
    Ok(never) => match never {},
  }
  // A page can still be on its way when the script is over.
  let limit = talk.guard.clock().reaches(talk.limit);
  tokio::select! {
    rested = hands.rest() => match rested {
      Ok(()) => End::Done,
      Err(fault) => End::Failed { fault, line: None },
    },
    () = limit => End::TooLong { line: None },
  }
}

async fn call_by_call(talk: &mut Talk<'_>, hands: &mut Hands<'_>) -> Result<std::convert::Infallible, End> {
  loop {
    let Said::Call {
      call,
      page,
      name,
      args,
      line,
    } = talk.next().await?
    else {
      continue;
    };
    talk.line = line;
    let done = talk.along(hands.call(page, &name, args)).await?;
    for (page, upto) in talk.took.drain(..) {
      hands.heard(page, upto);
    }
    let answer = done.map_err(|fault| {
      let words = fault.to_string();
      talk.faults.insert(call, fault);
      words
    });
    let answered = talk.script.answer(call, answer, &hands.new_problems());
    if let Err(error) = talk.along(answered).await? {
      return Err(End::Failed {
        fault: error.into(),
        line,
      });
    }
    talk.script.goes_on();
    talk.line = None;
  }
}

fn place(code: &str, line: Option<u32>) -> Option<String> {
  let line = line?;
  let text = code.lines().nth(line.checked_sub(1)? as usize)?.trim();
  let end = text.floor_char_boundary(LONGEST_LINE);
  let more = if end < text.len() { "..." } else { "" };
  Some(format!("line {line}, `{}{more}`", &text[..end]))
}

fn cut(text: &str, most: usize) -> String {
  let end = text.floor_char_boundary(most);
  match text.len() - end {
    0 => text.into(),
    more => format!("{}\n[{more} more letters are left out.]", &text[..end]),
  }
}

async fn answer(
  code: &str,
  why_gone: Option<&str>,
  end: End,
  talk: Talk<'_>,
  mut hands: Hands<'_>,
) -> Result<Answer, String> {
  for (page, upto) in talk.took {
    hands.heard(page, upto);
  }
  let (from, last_line) = from_where(&hands);
  let mut shown = talk.shown;
  shown.append(&mut hands.words_for_pictures);
  let shown = shown.into_values().collect::<Vec<_>>().join("\n\n");
  let mut shown = match shown.len() > MOST_SHOWN {
    true => format!("{}\n\nShow less at a time.", cut(&shown, MOST_SHOWN)),
    false => shown,
  };

  let at = |line| place(code, line).map_or(String::new(), |place| format!(" at {place}"));
  let mut ours = Vec::new();
  if let Some(why) = why_gone {
    ours.push(format!(
      "What was open before is gone, for {why}. The script began with an empty page."
    ));
  }
  let mut theirs = String::new();
  let failed = !matches!(end, End::Done);
  match end {
    End::Done => {}
    End::Failed { fault, line } => {
      ours.push(format!(
        "The script ended{}. {}",
        at(line),
        cut(&fault.ours, LONGEST_FAULT)
      ));
      theirs = cut(&fault.theirs, LONGEST_FAULT);
    }
    End::TooLong { line } => {
      ours.push(format!(
        "The script was stopped{}: it has {} seconds, and they were over. The page is as it is now; go on from there in \
         another call.",
        at(line),
        talk.limit.as_secs()
      ));
      ours.extend(hands.shown.unanswered());
    }
  }
  if failed && !theirs.is_empty() {
    if !shown.is_empty() {
      shown += "\n\n";
    }
    shown += &format!("What was there instead:\n{theirs}");
  }

  let around = from.len() + last_line.len() + ours.iter().map(String::len).sum::<usize>() + 1_000;
  let mut left = LONGEST.saturating_sub(shown.len() + around);
  let many = hands.kept.tabs.len() > 1;
  for (turn, tab) in hands.kept.tabs.iter().enumerate() {
    let name = if many {
      format!("Page {}", turn + 1)
    } else {
      "The page".into()
    };
    let about = cut(&about(tab, &name, left).await, left);
    left = left.saturating_sub(about.len() + 2);
    if !about.is_empty() {
      if !shown.is_empty() {
        shown += "\n\n";
      }
      shown += &about;
    }
  }
  let beside = hands.about_shown(left);
  if !beside.is_empty() {
    if !shown.is_empty() {
      shown += "\n\n";
    }
    shown += &beside;
  }
  let mut text = match shown.is_empty() {
    true => String::new(),
    false => from_outside(&from, &(shown + &last_line))?,
  };
  for sentence in ours {
    if !text.is_empty() {
      text += "\n\n";
    }
    text += &sentence;
  }
  if text.is_empty() {
    text = "The script has shown nothing and opened no page.".into();
  }
  Ok(Answer {
    text,
    images: hands.album.images,
    failed,
    ..Answer::default()
  })
}

/// The sentence before the two lines gets the first. The second is the last line between them, behind all that a page can
/// say. The window finds the sites by these words.
fn from_where(hands: &Hands<'_>) -> (String, String) {
  let (mut all, mut named) = (Vec::new(), Vec::new());
  for url in hands.sites() {
    let site = url.origin().ascii_serialization();
    if all.contains(&site) {
      continue;
    }
    if hands.guard.has_named(&url) {
      named.push(site.clone());
    }
    all.push(site);
  }
  if all.is_empty() {
    return ("the browser".into(), String::new());
  }
  let mut last_line = String::new();
  if named.len() < all.len() {
    named.push("a site that a page led to".into());
    last_line = format!("\n\nSites: {}", all.join(" and "));
  }
  (named.join(" and "), last_line)
}

/// What finds no room is told the next time.
async fn about(tab: &Tab, name: &str, room: usize) -> String {
  let mut lines = Vec::new();
  if let Some(address) = tab.address() {
    let now = tab.now().await;
    let address = now.as_ref().map_or(&address, |now| &now.address);
    let loads = match tab.goes_to() {
      Some(to) => format!(", and on its way to {}, where nothing has answered yet", cut(&to, 500)),
      None if tab.is_loading() => ", and is still loading".into(),
      None => String::new(),
    };
    lines.push(format!("{name} is at {}{loads}", cut(address, 500)));
    if let Some(title) = now.map(|now| now.title).filter(|title| !title.trim().is_empty()) {
      lines.push(format!("Title: {}", cut(title.trim(), 200)));
    }
  }
  lines.extend(tab.take_notes());
  let mut left = room.saturating_sub(lines.iter().map(|line| line.len() + 1).sum::<usize>() + 100);
  let problems = tab.problems(0);
  let mut told = 0;
  for problem in &problems {
    if problem.text.len() + 3 > left {
      break;
    }
    left -= problem.text.len() + 3;
    if told == 0 {
      lines.push("New problems:".into());
    }
    lines.push(format!("- {}", problem.text));
    tab.heard(problem.number);
    told += 1;
  }
  let more = problems.len() - told + tab.left_out();
  if more > 0 {
    lines.push(format!("and {more} more problems"));
  }
  lines.join("\n")
}

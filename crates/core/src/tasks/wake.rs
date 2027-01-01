use std::future::pending;
use std::io;
use std::sync::{Arc, Weak};
use std::time::Duration;

use grep_matcher::Matcher;
use grep_regex::RegexMatcher;
use simpleharness_link::chat::Begun;
use simpleharness_link::woken::{OfTask, TaskEnd};
use tokio::sync::{mpsc, watch};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_util::task::AbortOnDropHandle;

use super::output::Output;
use super::{Inner, MOMENT, Task, TaskState, find, reader};
use crate::question::Who;

pub(crate) const MOST_LINES: usize = 20;
const PAUSE: Duration = Duration::from_millis(200);
const PIECE: usize = 64 * 1024;
const MOST_BYTES_OF_A_LINE: usize = 4 * 1024;
const LONGEST_TOLD: usize = 500;

pub enum Wake {
  AtItsEnd,
  Never,
  With(RegexMatcher),
}

pub trait Listener: Send + Sync + 'static {
  /// Never a helper, but the one that it works for: that hears of the rest once the helper is done.
  fn hears_of_tasks_of(&self, who: &Who) -> Option<Begun>;

  /// A helper only as long as it works.
  fn reader(&self, who: &Who, to: &Begun) -> Who;

  fn tell(&self, to: &Begun, of: OfTask);

  /// Without `who` nobody is to be told any more.
  fn needs_no_word(&self, task: &Task, who: Option<&Who>);
}

pub(super) struct Pace {
  gathers_for: Duration,
  at_most_every: Duration,
  last_look: Duration,
}

impl Default for Pace {
  fn default() -> Self {
    Self {
      gathers_for: Duration::from_secs(1),
      at_most_every: Duration::from_secs(30),
      last_look: Duration::from_secs(5),
    }
  }
}

pub(super) struct Waker {
  pub task: Task,
  pub to: Begun,
  pub output: Arc<Output>,
  pub list: watch::Receiver<Vec<Task>>,
  pub chat: Weak<Inner>,
  pub listener: Arc<dyn Listener>,
  pub pace: Pace,
}

impl Waker {
  pub async fn wake(mut self, pattern: Option<RegexMatcher>, from: u64) {
    let mut looking = pattern.map(|pattern| Looking::begin(self.output.clone(), pattern, from));
    let mut found = Found::default();
    let mut last_told: Option<Instant> = None;
    let mut knows_end = self.heard().end;
    loop {
      let due = found.first.map(|first| {
        let gathered = first + self.pace.gathers_for;
        last_told.map_or(gathered, |last| gathered.max(last + self.pace.at_most_every))
      });
      tokio::select! {
        biased;
        () = self.settled(knows_end) => {
          let Some(state) = self.state_at_rest(knows_end).await else { return };
          if let Some(looking) = &mut looking {
            // It can have printed faster than it was looked through.
            let _ = timeout(self.pace.last_look, looking.reaches(self.output.printed(), &mut found)).await;
          }
          match knows_end {
            true => self.tell_lines(&mut found),
            false => self.tell_end(&state, &mut found).await,
          }
          if state.is_over() || looking.is_none() {
            return;
          }
          knows_end = true;
        }
        () = until(due) => {
          self.tell_lines(&mut found);
          last_told = Some(Instant::now());
        }
        () = next(&mut looking, &mut found) => {}
      }
    }
  }

  async fn settled(&mut self, knows_end: bool) {
    let id = self.task.id;
    let settled = |state: &TaskState| match knows_end {
      true => state.is_over(),
      false => *state != TaskState::Running,
    };
    // Without a sender the chat is gone, and this with it.
    let _ = self
      .list
      .wait_for(|list| find(list, id).is_none_or(|task| settled(&task.state)))
      .await;
  }

  /// What only seems to be left running is mostly over a moment later.
  async fn state_at_rest(&mut self, knows_end: bool) -> Option<TaskState> {
    if !knows_end {
      let _ = timeout(MOMENT, self.settled(true)).await;
    }
    let state = find(&self.list.borrow(), self.task.id).map(|task| task.state.clone());
    match state {
      None | Some(TaskState::Running) => None,
      Some(TaskState::Stopped { .. }) => {
        self.listener.needs_no_word(&self.task, None);
        None
      }
      state => state,
    }
  }

  async fn tell_end(&self, state: &TaskState, found: &mut Found) {
    let (TaskState::Ended { code, at } | TaskState::LeftRunning { code, at }) = *state else {
      return;
    };
    let heard = self.heard();
    if heard.end {
      // Then only what came behind it can be new.
      if state.is_over() {
        self.tell_lines(found);
      }
      return;
    }
    let output = self.output.clone();
    let printed = spawn_blocking(move || output.told(heard.by_reader)).await;
    let printed = printed.map_err(io::Error::other).and_then(|printed| printed);
    let (printed, _) = printed.unwrap_or_else(|error| (format!("[It cannot be read: {error}.]"), 0));
    let ended = TaskEnd {
      code,
      at,
      left_running: !state.is_over(),
    };
    let of = OfTask {
      ended: Some(ended),
      printed,
      ..self.of_task(found, heard.by_anyone)
    };
    self.listener.tell(&self.to, of);
    // Whoever has read it in the meantime could not know of this yet.
    if self.heard().end {
      self.listener.needs_no_word(&self.task, None);
    }
  }

  fn tell_lines(&self, found: &mut Found) {
    let last = found.lines.last().map_or(0, |line| line.end);
    let of = self.of_task(found, self.heard().by_anyone);
    if of.lines.is_empty() {
      return;
    }
    self.listener.tell(&self.to, of);
    if self.heard().by_anyone >= last {
      self.listener.needs_no_word(&self.task, None);
    }
  }

  fn of_task(&self, found: &mut Found, read: u64) -> OfTask {
    let Found { lines, more, .. } = std::mem::take(found);
    let new = lines.into_iter().filter(|line| line.end > read);
    OfTask {
      task: self.task.id,
      who: self.task.who.clone(),
      call: self.task.call.clone(),
      command: self.task.command.clone(),
      description: self.task.description.clone(),
      begun: self.task.begun,
      ended: None,
      lines: new.map(|line| line.text).collect(),
      more_lines: more,
      printed: String::new(),
    }
  }

  fn heard(&self) -> ReadUpTo {
    let own = self.listener.reader(&self.task.who, &self.to);
    let mut heard = ReadUpTo::default();
    if let Some(chat) = self.chat.upgrade()
      && let Some(entry) = chat.known().entries.get(&self.task.id)
    {
      let of = |who: &Who| entry.heard.get(&reader(who)).copied().unwrap_or_default();
      let (own, starter) = (of(&own), of(&self.task.who));
      heard = ReadUpTo {
        by_reader: own.next,
        by_anyone: own.next.max(starter.next),
        end: own.end || starter.end,
      };
    }
    heard
  }
}

#[derive(Default)]
struct ReadUpTo {
  by_reader: u64,
  by_anyone: u64,
  end: bool,
}

async fn until(due: Option<Instant>) {
  match due {
    Some(due) => sleep_until(due).await,
    None => pending().await,
  }
}

async fn next(looking: &mut Option<Looking>, found: &mut Found) {
  match looking {
    Some(looking) => looking.finds(found).await,
    None => pending().await,
  }
}

#[derive(Debug, PartialEq)]
struct Line {
  end: u64,
  text: String,
}

#[derive(Default)]
struct Found {
  lines: Vec<Line>,
  more: u64,
  first: Option<Instant>,
}

struct Looking {
  looks: mpsc::UnboundedReceiver<Look>,
  at: u64,
  _looks: AbortOnDropHandle<()>,
}

#[derive(Default)]
struct Look {
  lines: Vec<Line>,
  more: u64,
  at: u64,
  has_more: bool,
}

impl Looking {
  fn begin(output: Arc<Output>, pattern: RegexMatcher, from: u64) -> Self {
    let (found, looks) = mpsc::unbounded_channel();
    let lines = Lines::new(output, pattern, from);
    Self {
      looks,
      at: from,
      _looks: AbortOnDropHandle::new(tokio::spawn(look_through(lines, found))),
    }
  }

  async fn finds(&mut self, found: &mut Found) {
    let Some(look) = self.looks.recv().await else {
      return pending().await;
    };
    self.at = look.at;
    if found.first.is_none() && !look.lines.is_empty() {
      found.first = Some(Instant::now());
    }
    found.more += look.more;
    for line in look.lines {
      match found.lines.len() < MOST_LINES {
        true => found.lines.push(line),
        false => found.more += 1,
      }
    }
  }

  async fn reaches(&mut self, printed: u64, found: &mut Found) {
    while self.at < printed {
      self.finds(found).await;
    }
  }
}

async fn look_through(mut lines: Lines, found: mpsc::UnboundedSender<Look>) {
  loop {
    lines.output.more(lines.at).await;
    let begun = Instant::now();
    let looked = spawn_blocking(move || {
      let look = lines.look();
      (lines, look)
    });
    let Ok((back, look)) = looked.await else { return };
    let look = match look {
      Ok(look) => look,
      Err(error) => return tracing::error!(%error, "what a command prints cannot be looked through"),
    };
    // A pattern can take long, and must not take a whole core for as long as the command prints.
    let pause = if look.has_more { begun.elapsed() } else { PAUSE };
    if found.send(look).is_err() {
      return;
    }
    lines = back;
    if lines.is_over {
      return;
    }
    sleep(pause).await;
  }
}

struct Lines {
  output: Arc<Output>,
  pattern: RegexMatcher,
  at: u64,
  line: Vec<u8>,
  goes_back: bool,
  is_over: bool,
}

impl Lines {
  fn new(output: Arc<Output>, pattern: RegexMatcher, at: u64) -> Self {
    Self {
      output,
      pattern,
      at,
      line: Vec::new(),
      goes_back: false,
      is_over: false,
    }
  }

  /// Blocks.
  fn look(&mut self) -> io::Result<Look> {
    let part = self.output.read(self.at, PIECE)?;
    if part.from > self.at {
      self.line.clear();
    }
    let mut look = Look::default();
    let mut at = part.from;
    for piece in part.bytes.split_inclusive(|byte| *byte == b'\n') {
      at += piece.len() as u64;
      let line = piece.strip_suffix(b"\n");
      self.add(line.unwrap_or(piece));
      if line.is_some() {
        self.judge(at, &mut look);
      }
    }
    self.at = part.end();
    self.is_over = part.is_last();
    if self.is_over {
      self.judge(at, &mut look);
    }
    look.at = self.at;
    look.has_more = self.at < part.progress.printed;
    Ok(look)
  }

  /// A line that is written over, like a progress bar, counts as it is at last.
  fn add(&mut self, piece: &[u8]) {
    let end = piece.iter().rposition(|byte| *byte != b'\r').map_or(0, |last| last + 1);
    let (mut text, back) = piece.split_at(end);
    let begins = text.iter().rposition(|byte| *byte == b'\r').map(|back| back + 1);
    if let Some(begins) = begins {
      text = &text[begins..];
    }
    if begins.is_some() || self.goes_back && !text.is_empty() {
      self.line.clear();
      self.goes_back = false;
    }
    self.goes_back |= !back.is_empty();
    let room = MOST_BYTES_OF_A_LINE - self.line.len();
    self.line.extend(&text[..text.len().min(room)]);
  }

  fn judge(&mut self, end: u64, look: &mut Look) {
    self.goes_back = false;
    let line = self
      .output
      .clean(&String::from_utf8_lossy(&std::mem::take(&mut self.line)));
    let line = line.trim_end();
    if line.is_empty() || !self.pattern.is_match(line.as_bytes()).unwrap_or(false) {
      return;
    }
    match look.lines.len() < MOST_LINES {
      true => look.lines.push(Line {
        end,
        text: shortened(line.trim_start()),
      }),
      false => look.more += 1,
    }
  }
}

fn shortened(line: &str) -> String {
  match line.len() <= LONGEST_TOLD {
    true => line.to_owned(),
    false => format!("{}…", &line[..line.floor_char_boundary(LONGEST_TOLD)]),
  }
}

#[cfg(test)]
mod tests {
  use std::collections::HashMap;
  use std::sync::Mutex;

  use grep_regex::RegexMatcherBuilder;
  use tokio_util::sync::CancellationToken;

  use super::super::{Entry, Heard, change};
  use super::*;
  use crate::hidden::Hidden;

  const SOON: Duration = Duration::from_secs(60);

  fn pattern(pattern: &str) -> RegexMatcher {
    RegexMatcherBuilder::new().build(pattern).unwrap()
  }

  fn texts(look: &Look) -> Vec<&str> {
    look.lines.iter().map(|line| &*line.text).collect()
  }

  #[test]
  fn waking_line_is_looked_at_as_it_stands_in_a_terminal() {
    for (pieces, wanted, found) in [
      (&["one\ntwo\r\nthree"][..], "t", &["two"][..]),
      (&["\u{1b}[31merror\u{1b}[0m: a\n"], "^error: a$", &["error: a"]),
      (&["   10%\r   50%\r   100% done\n"], "%", &["100% done"]),
      (&["10%", "\r50%\r", "\r", "100%", "\r", "\n"], "%", &["100%"]),
      (
        &["Listen", "ing on 80", "80\r", "\nnext"],
        "Listening on",
        &["Listening on 8080"],
      ),
      (&["\n\n  \n"], ".*", &[]),
      (&["gr\u{fc}n\n"], "gr.n", &["gr\u{fc}n"]),
    ] {
      let output = Arc::new(Output::new(Hidden::default()).unwrap());
      let mut lines = Lines::new(output.clone(), pattern(wanted), 0);
      let mut all: Vec<String> = Vec::new();
      for piece in pieces {
        output.add(piece.as_bytes());
        all.extend(texts(&lines.look().unwrap()).into_iter().map(ToOwned::to_owned));
      }
      assert_eq!(all, found, "{pieces:?}");
    }
  }

  #[test]
  fn waking_line_without_an_end_counts_once_the_output_is_over() {
    let output = Arc::new(Output::new(Hidden::default()).unwrap());
    let mut lines = Lines::new(output.clone(), pattern("sure"), 0);
    output.add(b"Are you sure? ");
    assert!(texts(&lines.look().unwrap()).is_empty() && !lines.is_over);
    output.close();
    assert_eq!(texts(&lines.look().unwrap()), ["Are you sure?"]);
    assert!(lines.is_over);
  }

  #[test]
  fn waking_lines_are_only_so_long_and_so_many() {
    let output = Arc::new(Output::new(Hidden::default()).unwrap());
    let mut lines = Lines::new(output.clone(), pattern("a|z"), 0);
    let megabyte = vec![b'a'; 1024 * 1024];
    output.add(&megabyte);
    output.add(b"z\nz\n");
    let mut found = Vec::new();
    let mut looks = 0;
    loop {
      let look = lines.look().unwrap();
      assert!(lines.line.len() <= MOST_BYTES_OF_A_LINE);
      found.extend(look.lines);
      looks += 1;
      if !look.has_more {
        break;
      }
    }
    assert_eq!(looks, 17);
    let long = format!("{}…", "a".repeat(LONGEST_TOLD));
    let end = megabyte.len() as u64 + 2;
    let line = |end, text: &str| Line { end, text: text.into() };
    assert_eq!(found, [line(end, &long), line(end + 2, "z")]);

    output.add("z\n".repeat(1000).as_bytes());
    let look = lines.look().unwrap();
    assert_eq!((look.lines.len(), look.more), (MOST_LINES, 1000 - MOST_LINES as u64));
  }

  #[derive(Default)]
  struct Hears {
    told: Mutex<Vec<(Instant, OfTask)>>,
    not_needed: Mutex<usize>,
    reads_at_once: Option<Tasks>,
  }

  impl Listener for Hears {
    fn hears_of_tasks_of(&self, _: &Who) -> Option<Begun> {
      None
    }

    fn reader(&self, who: &Who, _: &Begun) -> Who {
      who.clone()
    }

    fn tell(&self, _: &Begun, of: OfTask) {
      if let Some(tasks) = &self.reads_at_once {
        let heard = Heard { next: 1000, end: true };
        tasks
          .known()
          .entries
          .get_mut(&1)
          .unwrap()
          .heard
          .insert(reader(&of.who), heard);
      }
      self.told.lock().unwrap().push((Instant::now(), of));
    }

    fn needs_no_word(&self, _: &Task, who: Option<&Who>) {
      assert_eq!(who, None);
      *self.not_needed.lock().unwrap() += 1;
    }
  }

  use super::super::Tasks;

  struct Played {
    tasks: Tasks,
    output: Arc<Output>,
    hears: Arc<Hears>,
    waker: tokio::task::JoinHandle<()>,
  }

  fn who() -> Who {
    Who {
      agent: "tester".into(),
      helper_of: None,
      helper: None,
      script: None,
    }
  }

  impl Played {
    fn begin(wanted: Option<&str>, reads_at_once: bool) -> Self {
      Self::begin_looking_at_most(wanted, reads_at_once, Duration::from_millis(500))
    }

    fn begin_looking_at_most(wanted: Option<&str>, reads_at_once: bool, last_look: Duration) -> Self {
      let tasks = Tasks::new();
      let output = Arc::new(Output::new(Hidden::default()).unwrap());
      let task = Task {
        id: 1,
        who: who(),
        call: "a".into(),
        command: "serve".into(),
        shell: "cmd".into(),
        folder: String::new(),
        description: Some("Serves the timetable".into()),
        background: true,
        begun: 1000,
        state: TaskState::Running,
        from_terminal: false,
      };
      let entry = Entry {
        output: output.clone(),
        stop: CancellationToken::new(),
        input: None,
        live: None,
        heard: HashMap::new(),
        waker: None,
        let_go_in_turn: None,
        _keeper: AbortOnDropHandle::new(tokio::spawn(pending())),
      };
      tasks.known().entries.insert(1, entry);
      tasks.0.list.send_modify(|list| list.push(task.clone()));
      let hears = Arc::new(Hears {
        reads_at_once: reads_at_once.then(|| tasks.clone()),
        ..Hears::default()
      });
      let waker = Waker {
        task,
        to: Begun {
          agent: "tester".into(),
          account: "a".into(),
          model: None,
          effort: None,
        },
        output: output.clone(),
        list: tasks.watch(),
        chat: Arc::downgrade(&tasks.0),
        listener: hears.clone(),
        pace: Pace {
          gathers_for: Duration::from_millis(300),
          at_most_every: Duration::from_secs(2),
          last_look,
        },
      };
      let waker = tokio::spawn(waker.wake(wanted.map(pattern), 0));
      Self {
        tasks,
        output,
        hears,
        waker,
      }
    }

    fn ends(&self, state: TaskState) {
      if state.is_over() {
        self.output.close();
      }
      change(&self.tasks.0.list, 1, |task| task.state = state);
    }

    fn reads(&self, next: u64, end: bool) {
      let heard = Heard { next, end };
      self
        .tasks
        .known()
        .entries
        .get_mut(&1)
        .unwrap()
        .heard
        .insert(reader(&who()), heard);
    }

    async fn told(&self, count: usize) -> Vec<(Instant, OfTask)> {
      let told = async {
        while self.hears.told.lock().unwrap().len() < count {
          sleep(Duration::from_millis(5)).await;
        }
      };
      timeout(SOON, told).await.expect("in time");
      let told = self.hears.told.lock().unwrap().clone();
      assert_eq!(told.len(), count);
      told
    }

    async fn over(self) -> Vec<OfTask> {
      timeout(SOON, self.waker).await.expect("in time").unwrap();
      let told = self.hears.told.lock().unwrap();
      told.iter().map(|(_, of)| of.clone()).collect()
    }
  }

  #[tokio::test]
  async fn waking_lines_that_come_close_together_are_told_at_once_and_not_too_often() {
    let played = Played::begin(Some("error"), false);
    played.output.add(b"error 1\nfine\nerror 2\n");
    let first = played.told(1).await;
    assert_eq!(first[0].1.lines, ["error 1", "error 2"]);
    assert_eq!((first[0].1.ended, &*first[0].1.printed), (None, ""));
    assert_eq!(first[0].1.description.as_deref(), Some("Serves the timetable"));
    played.output.add(b"error 3\n");
    sleep(Duration::from_millis(500)).await;
    played.output.add(b"error 4\nand more\n");
    let both = played.told(2).await;
    assert_eq!(both[1].1.lines, ["error 3", "error 4"]);
    assert!(both[1].0 - both[0].0 >= Duration::from_secs(2));

    played.output.add(b"error 5\n");
    played.ends(TaskState::Ended { code: 3, at: 5000 });
    let told = played.over().await;
    let end = TaskEnd {
      code: 3,
      at: 5000,
      left_running: false,
    };
    assert_eq!((told.len(), told[2].ended), (3, Some(end)));
    assert_eq!(told[2].lines, ["error 5"]);
    assert!(told[2].printed.starts_with("error 1\n") && told[2].printed.ends_with("error 5\n"));
  }

  #[tokio::test]
  async fn waking_does_not_wait_until_a_slow_pattern_has_seen_everything() {
    const SLOW: &str = "(?:[ab]?[ab]?){400}[ab]{400}$";
    const COUNT: usize = 2_000;
    let line = format!("{}\n", "ab".repeat(MOST_BYTES_OF_A_LINE / 2 - 1));
    let looking_through_all = {
      let output = Arc::new(Output::new(Hidden::default()).unwrap());
      output.add(line.repeat(COUNT).as_bytes());
      output.close();
      let mut lines = Lines::new(output, pattern(SLOW), 0);
      let begun = Instant::now();
      while !lines.is_over {
        lines.look().unwrap();
      }
      begun.elapsed()
    };
    // A last look takes a share of what looking through all of it costs on this computer now.
    let last_look = looking_through_all / 4;
    let played = Played::begin_looking_at_most(Some(SLOW), false, last_look);
    played.output.add(line.as_bytes());
    played.told(1).await;
    played.output.add(line.repeat(COUNT - 1).as_bytes());
    played.ends(TaskState::Ended { code: 0, at: 5000 });
    let told = played.over().await;
    let last = told.last().unwrap();
    assert!(last.ended.is_some() && !last.printed.is_empty());
    let fit: u64 = told.iter().map(|of| of.lines.len() as u64 + of.more_lines).sum();
    assert!(
      (1..COUNT as u64).contains(&fit),
      "{fit} of {COUNT} in a last look of {last_look:?}; looking through all took {looking_through_all:?}"
    );
  }

  #[tokio::test]
  async fn waking_tells_only_what_was_not_read() {
    let ended = TaskState::Ended { code: 0, at: 5000 };
    let played = Played::begin(None, false);
    played.output.add(b"one\ntwo\n");
    played.reads(4, false);
    played.ends(ended.clone());
    let told = played.over().await;
    assert_eq!((told.len(), &*told[0].printed), (1, "two\n"));

    let played = Played::begin(Some("o"), false);
    played.output.add(b"one\ntwo\n");
    played.reads(8, true);
    played.ends(ended.clone());
    assert!(played.over().await.is_empty());

    let reads_at_once = true;
    let played = Played::begin(None, reads_at_once);
    played.output.add(b"one\n");
    played.ends(ended);
    let hears = played.hears.clone();
    assert_eq!(played.over().await.len(), 1);
    assert_eq!(*hears.not_needed.lock().unwrap(), 1);
  }

  #[tokio::test]
  async fn waking_is_not_done_by_a_task_that_somebody_has_stopped() {
    let played = Played::begin(Some("error"), false);
    played.output.add(b"error 1\n");
    played.ends(TaskState::Stopped { at: 5000 });
    let hears = played.hears.clone();
    assert!(played.over().await.is_empty());
    assert_eq!(*hears.not_needed.lock().unwrap(), 1);
  }

  #[tokio::test]
  async fn waking_is_done_once_for_the_end_though_something_is_left_running() {
    let left = TaskState::LeftRunning { code: 0, at: 2000 };
    let played = Played::begin(Some("error"), false);
    played.output.add(b"up\n");
    played.ends(left);
    let told = played.told(1).await;
    assert!(told[0].1.ended.is_some_and(|end| end.left_running));
    assert_eq!(told[0].1.printed, "up\n");
    played.output.add(b"error 1\n");
    assert_eq!(played.told(2).await[1].1.lines, ["error 1"]);
    played.ends(TaskState::Ended { code: 0, at: 9000 });
    assert_eq!(played.over().await.len(), 2);
  }

  #[tokio::test]
  async fn waking_lines_are_told_though_the_end_was_read() {
    for reads_before_it_looks in [true, false] {
      let played = Played::begin(Some("error"), false);
      played.output.add(b"error 0\n");
      played.ends(TaskState::LeftRunning { code: 0, at: 2000 });
      if !reads_before_it_looks {
        sleep(Duration::from_millis(100)).await;
      }
      played.reads(8, true);
      if reads_before_it_looks {
        played.output.add(b"error 1\n");
        assert_eq!(played.told(1).await[0].1.lines, ["error 1"]);
      }
      played.output.add(b"error 2\n");
      played.ends(TaskState::Ended { code: 0, at: 3000 });
      let told = played.over().await;
      let last = told.last().unwrap();
      assert_eq!((last.ended, &last.lines[..]), (None, &["error 2".to_owned()][..]));
      assert_eq!(told.len(), if reads_before_it_looks { 2 } else { 1 });
    }
  }
}

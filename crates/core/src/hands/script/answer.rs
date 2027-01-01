use std::ops::Range;
use std::rc::Weak;

use serde_json::Value;

use super::known::{Framed, Last};
use super::session::{Outcome, Past, Session};
use super::words::refused;
use crate::hands::look::Tree;
use crate::hands::look::text::{difference, only_the_pixels_differ, report, what_fits};
use crate::hands::{End, Handle, Mark, Picture, Tells, Trouble, Wanted, Way, Why, Window};
use crate::tools::picture::fit_together;

/// Together a little less than the 40,000 characters at which Codex cuts.
const MOST_SHOWN: usize = 28 * 1024;
const MOST_CHANGES: usize = 6 * 1024;
const MOST_PAST: usize = 20;
/// Of those that a script takes, also if it shows none of them.
const MOST_TAKEN: usize = 20;
const LONGEST_TITLE: usize = 200;
const MOST_CAME_OUT: usize = 5;

pub struct Failure {
  pub at: Option<u32>,
  pub why: String,
  pub refusal: Option<u32>,
}

#[derive(Default)]
pub struct Shown {
  text: String,
  cut: usize,
  last_look: Option<(Handle, usize, String)>,
  looks: Vec<(Range<usize>, Displayed)>,
  taken: Vec<Taken>,
  in_answer: Vec<usize>,
}

pub(super) struct Displayed {
  pub window: Handle,
  pub tree: Option<Weak<Tree>>,
  pub full: bool,
}

pub struct Taken {
  pub picture: Picture,
  pub window: Window,
  pub mark: Mark,
  pub done_before: usize,
}

impl Shown {
  pub fn has_room(&self) -> Result<(), Trouble> {
    match self.taken.len() < MOST_TAKEN {
      true => Ok(()),
      false => Err(refused(format!(
        "One call takes no more than {MOST_TAKEN} pictures. To wait for something, use `waitFor`."
      ))),
    }
  }

  pub fn marks(&self) -> impl Iterator<Item = Mark> {
    self.taken.iter().map(|taken| taken.mark)
  }

  pub fn take(&mut self, taken: Taken) -> usize {
    self.taken.push(taken);
    self.taken.len() - 1
  }

  fn room(&self) -> usize {
    match self.cut {
      0 => MOST_SHOWN.saturating_sub(self.text.len() + 1),
      _ => 0,
    }
  }

  pub fn takes_all_or_none(&mut self, text: &str) -> bool {
    let has_room = text.len() <= self.room();
    if has_room {
      self.text(text);
    }
    has_room
  }

  pub fn text(&mut self, text: &str) {
    let kept = what_fits(text, self.room());
    self.cut += text.len() - kept.len();
    if !kept.is_empty() {
      if !self.text.is_empty() {
        self.text.push('\n');
      }
      self.text.push_str(kept);
    }
  }

  pub(super) fn show(&mut self, look: Option<Displayed>, done_before: usize, text: String, picture: Option<usize>) {
    let window = look.as_ref().map(|look| look.window);
    let repeated = self
      .last_look
      .as_ref()
      .is_some_and(|(handle, done, previous)| Some(*handle) == window && *done == done_before && previous == &text);
    if repeated {
      if let Some((_, previous)) = self.looks.last_mut() {
        previous.full |= look.is_some_and(|look| look.full);
      }
    } else {
      self.text(&text);
      if let Some(look) = look.filter(|_| self.cut == 0) {
        let end = self.text.len();
        self.looks.push((end - text.len()..end, look));
      }
      self.last_look = window
        .filter(|_| self.cut == 0)
        .map(|handle| (handle, done_before, text));
    }
    if let Some(caption) = picture.and_then(|picture| self.picture(picture)) {
      self.text(&caption);
    }
  }

  /// `None` if there is no such picture: the script says the number.
  fn picture(&mut self, at: usize) -> Option<String> {
    let new = self.taken.get(at)?;
    let title = title(&new.window);
    if let Some(number) = self.in_answer.iter().position(|shown| *shown == at) {
      return Some(format!("[Picture {}, as above]", number + 1));
    }
    let images = self.in_answer.iter().map(|&shown| &self.taken[shown].picture.image);
    if !fit_together(images.chain([&new.picture.image])) {
      return Some(format!(
        "[A picture of {title} is left out: this answer has no room for it.]"
      ));
    }
    let Picture { width, height, .. } = new.picture;
    self.in_answer.push(at);
    Some(format!(
      "[Picture {}: {title}, {width} x {height}]",
      self.in_answer.len()
    ))
  }

  /// In whole lines, for `3 button` stands in `13 button` too, or as all of a text in an object.
  pub fn has(&self, text: &str) -> bool {
    let is_whole = |(at, _): (usize, &str)| {
      let (before, after) = (&self.text[..at], &self.text[at + text.len()..]);
      (before.is_empty() || before.ends_with(char::is_whitespace)) && (after.is_empty() || after.starts_with('\n'))
    };
    let in_an_object = Value::from(text).to_string();
    self.text.match_indices(text).any(is_whole) || self.text.contains(&in_an_object)
  }

  fn has_picture(&self, window: Handle, done_before: usize) -> bool {
    let mut shown = self.in_answer.iter().map(|&shown| &self.taken[shown]);
    shown.any(|taken| taken.window.handle == window && taken.done_before == done_before)
  }
}

impl Outcome {
  fn confirmed(&self, before: &Tree, now: &Tree) -> bool {
    if before.tells(None) != Tells::All || now.tells(None) != Tells::All || !now.dialogs_before.is_empty() {
      return false;
    }
    let at = match self {
      Self::Written { field, .. } => before.find_control(*field),
      Self::State(number) => before.find(*number),
    };
    let Some(old) = at.map(|at| &before.nodes[at]) else {
      return false;
    };
    let Some(at) = now.find_control(old.control) else {
      return false;
    };
    let new = &now.nodes[at];
    if new.seen.is_none()
      || new.is_password
      || !new.shows_whole_value()
      || old.handle != new.handle
      || new.kind != old.kind
    {
      return false;
    }
    match self {
      Self::Written { text, replaces_all, .. } => {
        new.value != old.value
          && new.value.as_deref().is_some_and(|value| {
            if *replaces_all {
              value == text
            } else {
              old.value.as_deref().is_some_and(|before| inserted(before, value, text))
            }
          })
      }
      Self::State(_) => old.states_but_for_the_focus() != new.states_but_for_the_focus() || old.value != new.value,
    }
  }
}

fn inserted(before: &str, after: &str, typed: &str) -> bool {
  if typed.is_empty() || before.len() + typed.len() != after.len() {
    return false;
  }
  after.char_indices().any(|(at, _)| {
    let (prefix, rest) = after.split_at(at);
    rest
      .strip_prefix(typed)
      .is_some_and(|suffix| before.strip_prefix(prefix) == Some(suffix))
  })
}

impl Session {
  pub fn end(&mut self, failure: Option<Failure>, memory: Result<Option<Value>, String>) -> End {
    // What was done in time and is late only now has not failed.
    let can_be_late = failure.is_some();
    let failure = self.judged(failure, can_be_late);
    self.let_go();
    // Once the call is stopped there is no time left for this, or nobody who waits for it.
    let (changes, picture) = match self.stopped {
      None => {
        let (changes, confirmed) = self.changes(failure.as_ref());
        (changes, self.last_picture(confirmed, failure.is_none()))
      }
      Some(_) => (None, None),
    };
    self.keep_what_is_left_to_tell();
    // Whoever has failed in time has to read why.
    let failure = self.judged(failure, false);
    let mut parts = Vec::new();
    let failed = failure.is_some();
    let refusal = failure.as_ref().and_then(|failure| failure.refusal);
    parts.extend(failure.map(|failure| self.failed(failure)));
    let text = self.shown_text(failed);
    let shown = &self.shown;
    if !text.is_empty() {
      parts.push(text);
    }
    if shown.cut > 0 {
      parts.push(format!(
        "[Here {} KB more were shown than an answer can have. Look inside of one control, or show less at once.]",
        shown.cut.div_ceil(1024)
      ));
    }
    parts.extend(changes);
    parts.extend(self.ways());
    parts.extend(self.typed_otherwise());
    parts.extend(picture);
    let memory = memory.unwrap_or_else(|why| {
      parts.push(why);
      None
    });
    if parts.is_empty() {
      parts.push("Done. Nothing was shown.".into());
    }
    let framed = self.shown.in_answer.iter().map(|&at| {
      let Taken {
        picture, window, mark, ..
      } = &self.shown.taken[at];
      let framed = Framed {
        mark: *mark,
        width: picture.width,
        height: picture.height,
      };
      (window.handle, framed)
    });
    for (window, framed) in framed.collect::<Vec<_>>() {
      self.known(window).picture = Some(framed);
    }
    if let Some(&at) = self.shown.in_answer.last() {
      let last = &self.shown.taken[at];
      self.kept.last_picture = Some((last.mark, last.picture.clone()));
    }
    let pictures = self.shown.in_answer.iter();
    End {
      text: parts.join("\n\n"),
      pictures: pictures.map(|&at| self.shown.taken[at].picture.image.clone()).collect(),
      failed,
      refusal,
      by_esc: self.stopped == Some(Why::Esc),
      memory,
    }
  }

  // Only after checking actions and pictures against the complete text that the script saw.
  fn shown_text(&mut self, failed: bool) -> String {
    let mut text = std::mem::take(&mut self.shown.text);
    let complete = !failed && self.shown.cut == 0;
    if complete {
      let mut replacements = Vec::new();
      for (range, look) in std::mem::take(&mut self.shown.looks) {
        let previous = &mut self.known(look.window).shown;
        let now = &text[range.clone()];
        let Some(tree) = look
          .tree
          .and_then(|tree| tree.upgrade())
          .filter(|tree| tree.tells(None) == Tells::All && tree.dialogs_before.is_empty() && !tree.is_minimized)
        else {
          *previous = None;
          continue;
        };
        if !look.full
          && let Some(before) = previous
          && let Some(short) = difference(before, now, &tree)
        {
          replacements.push((range, short));
        }
        *previous = Some(now.to_owned());
      }
      for (range, short) in replacements.into_iter().rev() {
        text.replace_range(range, &short);
      }
    }
    for at in 0..self.windows.len() {
      let opened = &self.windows[at];
      if opened.is_used && (!complete || opened.reported) {
        self.known(opened.window.handle).shown = None;
      }
    }
    text
  }

  /// Also of a script that has caught the error, or did not come to another function after it.
  fn judged(&mut self, failure: Option<Failure>, can_be_late: bool) -> Option<Failure> {
    if self.stopped.is_none()
      && let Err(Trouble::Stopped(why)) = self.call.stop.check()
      && (can_be_late || why != Why::Late)
    {
      self.stopped = Some(why);
    }
    let Some(why) = self.stopped else { return failure };
    Some(Failure {
      refusal: None,
      at: failure.and_then(|failure| failure.at),
      why: why.to_string(),
    })
  }

  fn failed(&self, Failure { at, why, .. }: Failure) -> String {
    let mut said = match at {
      Some(at) => format!("Failed in {} {at}: {why}", self.counts_in),
      None => format!("Failed: {why}"),
    };
    if self.stopped == Some(Why::Late) {
      said += " Do less in one call, or give it a longer `timeout`.";
    }
    said += &match self.past.is_empty() {
      true => " Nothing was done before that.".into(),
      false => format!(" Done before that: {}.", self.listed(self.past.iter())),
    };
    said
  }

  fn listed<'a>(&self, past: impl Iterator<Item = &'a Past>) -> String {
    let mut told: Vec<(String, usize)> = Vec::new();
    for Past { at, what, .. } in past {
      let place = at.map(|at| format!("{} {at} ", self.counts_in)).unwrap_or_default();
      let one = format!("{place}{what}");
      match told.last_mut() {
        Some((last, times)) if *last == one => *times += 1,
        _ => told.push((one, 1)),
      }
    }
    let more = told.len().saturating_sub(MOST_PAST);
    let last = told.into_iter().skip(more).map(|(one, times)| match times {
      1 => one,
      times => format!("{one} ({times} times)"),
    });
    let last = last.collect::<Vec<_>>().join(", ");
    match more {
      0 => last,
      more => format!("{more} others and then {last}"),
    }
  }

  fn typed_otherwise(&self) -> Option<String> {
    let told = self.came_out.iter().take(MOST_CAME_OUT).map(|(at, text)| {
      let place = at.map(|at| format!(" in {} {at}", self.counts_in)).unwrap_or_default();
      let [meant, is] = [&text.meant, &text.is].map(|text| Value::from(text.as_str()));
      format!("What was typed{place} came out differently. Typed: {meant}. In the field: {is}.")
    });
    let mut told: Vec<_> = told.collect();
    let more = self.came_out.len().saturating_sub(MOST_CAME_OUT);
    if more > 0 {
      told.push(format!("So did {more} more texts."));
    }
    let advice = "The app may have changed that by itself, or may have mixed up what was typed. Nothing was typed again: \
                  look, and mend it if it is wrong.";
    (!told.is_empty()).then(|| [&told[..], &[advice.into()]].concat().join("\n"))
  }

  fn ways(&self) -> Option<String> {
    let done = |is_so: fn(&crate::hands::Done) -> bool| {
      let mut past = self
        .past
        .iter()
        .filter(move |past| past.done.as_ref().is_some_and(is_so))
        .peekable();
      past.peek().is_some().then(|| self.listed(past))
    };
    let real =
      done(|done| done.way == Way::Real).map(|real| format!("With the mouse and keyboard of the user: {real}."));
    let unknown = done(|done| !done.arrived).map(|unknown| {
      format!("Not known whether it has arrived: {unknown}. Look before you do it again, for twice can be too much.")
    });
    let said: Vec<_> = real.into_iter().chain(unknown).collect();
    (!said.is_empty()).then(|| said.join("\n"))
  }

  fn changes(&mut self, failure: Option<&Failure>) -> (Option<String>, Option<Handle>) {
    let mut said = Vec::new();
    let mut confirmed = None;
    let mut room = MOST_CHANGES;
    for at in 0..self.windows.len() {
      let opened = &self.windows[at];
      let app = &self.apps[opened.app].app.name;
      let Some(before) = opened
        .before
        .clone()
        .filter(|_| opened.is_used && !self.hang.contains(app))
      else {
        continue;
      };
      let (window, title) = (opened.window.clone(), title(&opened.window));
      let is_act_untold = opened.is_act_untold(&self.shown);
      self.windows[at].reported = true;
      match self.look().and_then(|look| look.since(&window, Some(before.mark))) {
        Ok(since) => {
          let lines = self.windows[at].lines_in_the_answer(&self.shown, failure);
          let (mut text, complete) = report(&before.tree, &since.tree, &lines, room);
          self.windows[at].reported = !text.is_empty();
          if Some(at) == self.acted_in_last
            && failure.is_none()
            && complete
            && (!text.is_empty() || !is_act_untold)
            && self.shown.cut == 0
            && self.came_out.is_empty()
            && self.past.iter().filter_map(|past| past.done).all(|done| done.arrived)
            && self
              .outcome
              .as_ref()
              .is_some_and(|outcome| outcome.confirmed(&before.tree, &since.tree))
          {
            confirmed = Some(window.handle);
          }
          room = room.saturating_sub(text.len());
          if text.is_empty() && since.looks_different {
            text = only_the_pixels_differ(self.sees.is_some());
          }
          self.windows[at].before = Some(Last::from(since));
          if !text.is_empty() {
            said.push(format!("Changed in {title}:\n{}", text.trim_end()));
          } else if is_act_untold {
            said.push(format!("No control of {title} has a new number."));
          }
        }
        Err(Trouble::Closed) => said.push(format!("{title} is closed.")),
        Err(Trouble::Stopped(why)) => {
          if why == Why::Late {
            said.push("There was no time left to tell all that has changed. Look before you go on.".into());
          }
          break;
        }
        Err(trouble) => {
          self.heed(&trouble);
          said.push(format!("What has changed in {title} cannot be told: {trouble}"));
        }
      }
    }
    said.extend(self.new_windows());
    ((!said.is_empty()).then(|| said.join("\n\n")), confirmed)
  }

  /// Also of a call that was stopped: then the next answer says what is new since its first look.
  fn keep_what_is_left_to_tell(&mut self) {
    for at in 0..self.windows.len() {
      let (window, before) = (self.windows[at].window.handle, self.windows[at].before.clone());
      self.known(window).last = before;
    }
  }

  fn new_windows(&mut self) -> Option<String> {
    let app = self.windows[self.acted_in_last?].app;
    let new = self
      .now_open(app)?
      .into_iter()
      .filter(|window| self.is_new(app, window));
    let new: Vec<_> = new.map(|window| title(&window)).collect();
    (!new.is_empty()).then(|| format!("Now open as well: {}.", new.join(", ")))
  }

  /// Menus and tooltips have no title, and stand in the look at their window.
  fn is_new(&self, app: usize, window: &Window) -> bool {
    let handle = window.handle;
    let is_used = |opened: &super::session::Opened| opened.is_used && opened.window.handle == handle;
    !window.title.is_empty() && !self.apps[app].windows_before.contains(&handle) && !self.windows.iter().any(is_used)
  }

  fn now_open(&mut self, app: usize) -> Option<Vec<Window>> {
    let app = self.apps[app].app.clone();
    if self.hang.contains(&app.name) {
      return None;
    }
    self.look().and_then(|look| look.windows(&app)).ok()
  }

  fn repeats_picture(&mut self, now: &Taken) -> bool {
    let window = now.window.handle;
    let before = if let Some(&at) = self.shown.in_answer.last() {
      let last = &self.shown.taken[at];
      if last.window.handle != window || last.picture != now.picture {
        return false;
      }
      last.mark
    } else {
      let Some(shown) = self.known(window).picture else {
        return false;
      };
      let Some((mark, picture)) = &self.kept.last_picture else {
        return false;
      };
      if shown.mark != *mark || *picture != now.picture {
        return false;
      }
      shown.mark
    };
    // The same small image can hide a change at the original scale or under a point.
    self
      .kept
      .look
      .as_ref()
      .is_some_and(|look| look.same_view(before, now.mark))
  }

  fn last_picture(&mut self, confirmed: Option<Handle>, may_skip_repeat: bool) -> Option<String> {
    let sees = self.overview()?;
    let last = match self.acted_in_last {
      Some(at) => &self.windows[at],
      None if self.shown.in_answer.is_empty() => {
        self.windows.iter().rfind(|opened| opened.needs_picture(&self.shown))?
      }
      None => return None,
    };
    let (app, handle) = (last.app, last.window.handle);
    let open = self.now_open(app)?;
    let new = open.iter().find(|window| self.is_new(app, window));
    let same = || open.iter().find(|window| window.handle == handle);
    let window = match self.acted_in_last {
      Some(_) => new.or_else(same).or(open.first()),
      None => same(),
    }
    .filter(|window| !window.minimized)?;
    let done_before = self.past.len();
    if confirmed == Some(window.handle)
      || self.shown.has_picture(window.handle, done_before)
      || self.shown.has_room().is_err()
    {
      return None;
    }
    let wanted = Wanted {
      picture: Some(sees),
      ..Wanted::default()
    };
    match self.look().and_then(|look| look.look(window, &wanted)) {
      Ok(seen) => {
        let taken = Taken {
          picture: seen.picture?,
          window: seen.window,
          mark: seen.mark,
          done_before,
        };
        if may_skip_repeat && self.repeats_picture(&taken) {
          return Some(format!("[Picture of {} unchanged]", title(&taken.window)));
        }
        let at = self.shown.take(taken);
        self.shown.picture(at)
      }
      Err(Trouble::Stopped(_)) => None,
      Err(trouble) => Some(format!("[There is no picture of {}: {trouble}]", title(window))),
    }
  }
}

pub fn title(window: &Window) -> String {
  let Window { title, app, .. } = window;
  let title = &title[..title.floor_char_boundary(LONGEST_TITLE)];
  match title.is_empty() {
    true => format!("a window of {} without a title", app.name),
    false => format!("{title:?} of {}", app.name),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hands_confirm_only_the_text_inserted_in_the_field() {
    assert!(inserted("країна", "Україна", "У"));
    assert!(inserted("aβ", "aбβ", "б"));
    assert!(inserted("aa", "aaaa", "aa"));
    assert!(!inserted("old", "oldnew", "old"));
    assert!(!inserted("old", "XoldY", "XY"));
    assert!(!inserted("a", "bc", "a"));
  }

  #[test]
  fn hands_know_a_look_in_an_answer_by_its_whole_lines() {
    let mut shown = Shown::default();
    shown.text("So: 13 button \"Save\"\n14 field \"Name\" = \"new\"");
    for (text, is_shown) in [
      ("13 button \"Save\"\n14 field \"Name\" = \"new\"", true),
      ("14 field \"Name\" = \"new\"", true),
      ("3 button \"Save\"", false),
      ("14 field \"Name\"", false),
    ] {
      assert_eq!(shown.has(text), is_shown, "{text}");
    }
  }
}

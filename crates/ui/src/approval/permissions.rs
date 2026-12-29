use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical, Text};
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::Lines;
use simpleharness_link::scripts::{Count, Only, Since, Want};

use super::{ALL, Approval, Asking, MARK, from_the_left, leads};
use crate::controls::focus;
use crate::controls::scrolled::WheelWithin;
use crate::i18n::Words;
use crate::rows::{changed, cut};
use crate::theme::{Shade, Space, Type, height};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permissions {
  pub mode: Mode,
  pub trusted_folders: u64,
  pub wants: Vec<Want>,
  pub since: Option<Since>,
  pub code: String,
  pub lines: Option<Lines>,
}

fn label(text: &str, shade: Shade) -> Text {
  Text::new(text).variant(Type::Label.wrapped()).color(shade)
}

const VERB: f32 = 64.0;

fn line(verb: &str, body: impl Into<Element>) -> Row {
  Row::new()
    .width(ALL)
    .align_items(Alignment::Start)
    .spacing(Space::Sm)
    .child(Column::new().width(VERB).child(label(verb, Shade::Soft)))
    .child(Column::new().flex(1.0).min_width(0.0).child(body))
}

fn in_rows(names: &[&str], per_row: usize) -> Column {
  let rows = names.chunks(per_row).map(|chunk| {
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .with_children(chunk.iter().map(|name| {
        Column::new()
          .flex(1.0)
          .min_width(0.0)
          .child(cut(name, Type::Label).keeps_both_ends().color(Shade::Attention))
      }))
  });
  Column::new().width(ALL).with_children(rows)
}

fn count(words: &Words, now: Count) -> Text {
  let key = if now.or_more {
    "approval.at_least"
  } else {
    "approval.files"
  };
  label(&words.t_count(key, now.files as usize), Shade::Soft)
}

impl Permissions {
  fn every(&self, words: &Words) -> Arc<str> {
    match self.trusted_folders {
      0 => words.t("approval.every"),
      n => words.t_count("approval.trusted", n as usize),
    }
  }

  fn verb(&self, words: &Words, want: &Want, normal: &str, added: &str) -> Arc<str> {
    let new = self.since.as_ref().is_some_and(|s| s.new.contains(want));
    words.t(if new { added } else { normal })
  }

  fn detail(&self, words: &Words, want: &Want, shade: Shade) -> Row {
    let code = |name: &str| {
      Text::new(&from_the_left(name))
        .variant(Type::Code.wrapped())
        .color(shade)
    };
    match want {
      Want::Run(program) => {
        let only = program.only.map(|only| match only {
          Only::ReadHistory => "approval.history",
          Only::AddTags => "approval.tags",
          Only::ReadState => "approval.state",
          Only::ListBranches => "approval.branches",
        });
        let body = Column::new()
          .width(ALL)
          .child(code(&format!("{} …", program.command)))
          .with_children(only.map(|key| label(&words.t(key), Shade::Soft)));
        let verb = if program.only.is_none() {
          self.verb(words, want, "approval.run", "approval.new_run")
        } else {
          words.t("approval.run")
        };
        line(&verb, body)
      }
      Want::Read(files) | Want::Change(files) => {
        let verb = if matches!(want, Want::Read(_)) {
          "approval.read"
        } else {
          "approval.change"
        };
        let mut body = Column::new().width(ALL);
        if files.every {
          body = body.child(label(&self.every(words), shade));
        }
        for pattern in &files.patterns {
          body = body
            .child(code(&pattern.pattern))
            .with_children(pattern.now.map(|now| count(words, now)));
        }
        if files.patterns.len() != 1 || files.patterns[0].now.is_none() {
          body = body.with_children(files.now.map(|now| count(words, now)));
        }
        line(&words.t(verb), body)
      }
      Want::Secrets(secrets) => {
        let secrets = secrets.iter().map(|secret| {
          let purpose = words.t_args("approval.secret_for", [("purpose", from_the_left(&secret.purpose))]);
          Column::new()
            .width(ALL)
            .child(code(&secret.name))
            .child(label(&purpose, Shade::Soft))
        });
        line(
          &words.t("approval.use"),
          Column::new().width(ALL).with_children(secrets),
        )
      }
      Want::Agents => line("", label(&words.t("approval.agents"), shade)),
      Want::TellAgent => line(&words.t("approval.tell"), label(&words.t("approval.agent"), shade)),
      Want::OpenChats => line(&words.t("approval.open"), label(&words.t("approval.chats"), shade)),
      Want::ReadChat => line(&words.t("approval.read"), label(&words.t("approval.chat"), shade)),
    }
  }

  fn rows(&self, words: &Words, app: &lurq::app::App, width: f32) -> (Column, Column) {
    let mut fixed = Column::new().width(ALL).flex_shrink(0.0);
    let mut body = Column::new().width(ALL).spacing(Space::Xs);
    let danger = |want: &&Want| want.can_do_harm(self.mode);
    let orange = Shade::Attention;
    let mut new = Vec::new();
    let mut previous = Vec::new();
    for want in self.wants.iter().filter(danger) {
      if let Want::Run(program) = want {
        let names = if self.since.as_ref().is_some_and(|s| s.new.contains(want)) {
          &mut new
        } else {
          &mut previous
        };
        let command = &program.command;
        let name = command.split_once(' ').map_or(command.as_str(), |(name, _)| name);
        names.push((name, want));
      }
    }
    if !new.is_empty() || !previous.is_empty() {
      // Leave room for the agent permission and the code link at minimum height.
      let rows = if self.wants.contains(&Want::Agents) { 2 } else { 3 };
      let per_row = (4..=12)
        .find(|&n| new.len().div_ceil(n) + previous.len().div_ceil(n) <= rows)
        .unwrap_or(12);
      for (verb, programs) in [("approval.new_run", new), ("approval.run", previous)] {
        if programs.is_empty() {
          continue;
        }
        let names = programs.iter().map(|(name, _)| *name).collect::<Vec<_>>();
        let joined = match names.as_slice() {
          [only] => format!("{only} …"),
          _ => names.join(", "),
        };
        let crowded = crate::woken::wide(app, &joined, Type::Label) > width;
        fixed = fixed.child(match crowded {
          true => line(&words.t(verb), in_rows(&names, per_row)),
          false => line(&words.t(verb), label(&joined, orange)),
        });
        for (name, want) in programs {
          if crowded || matches!(want, Want::Run(program) if name != program.command) {
            body = body.child(self.detail(words, want, Shade::Text));
          }
        }
      }
      fixed = fixed.child(line("", label(&words.t("approval.any"), orange)));
    }
    let of = |wants: &[Want]| -> Vec<String> {
      let all = wants.iter().filter_map(|want| match want {
        Want::Secrets(secrets) => Some(secrets),
        _ => None,
      });
      all.flatten().map(|secret| secret.name.clone()).collect()
    };
    let new = self.since.as_ref().map(|since| of(&since.new)).unwrap_or_default();
    let (new, previous): (Vec<_>, Vec<_>) = of(&self.wants).into_iter().partition(|name| new.contains(name));
    let rows = new.len().div_ceil(4) + previous.len().div_ceil(4);
    let per_row = if rows <= 3 { 4 } else { 6 };
    for (verb, names) in [("approval.new_use", new), ("approval.use", previous)] {
      if names.is_empty() {
        continue;
      }
      let names: Vec<_> = names.iter().map(String::as_str).collect();
      let joined = words.t_count_args("approval.secrets", names.len(), [("names", names.join(", "))]);
      fixed = fixed.child(match crate::woken::wide(app, &joined, Type::Label) > width {
        true => line(&words.t(verb), in_rows(&names, per_row)),
        false => line(&words.t(verb), label(&joined, orange)),
      });
    }
    let secrets = self.wants.iter().filter(|want| matches!(want, Want::Secrets(_)));
    for secrets in secrets {
      body = body.child(self.detail(words, secrets, Shade::Text));
    }
    for want in self.wants.iter().filter(danger) {
      match want {
        Want::Run(_) | Want::Secrets(_) => {}
        Want::Change(_) => fixed = fixed.child(line(&words.t("approval.change"), label(&self.every(words), orange))),
        Want::TellAgent => {
          fixed = fixed.child(line(
            &self.verb(words, want, "approval.tell", "approval.new_tell"),
            label(&words.t("approval.agent"), orange),
          ))
        }
        _ => fixed = fixed.child(self.detail(words, want, orange)),
      }
    }
    if let Some(since) = &self.since {
      let mut extra = since
        .new
        .iter()
        .filter(|want| !danger(want) || matches!(want, Want::Change(_)))
        .peekable();
      if extra.peek().is_some() {
        body = body.child(label(&words.t("approval.new"), Shade::Soft));
        for new in extra {
          body = body.child(self.detail(words, new, Shade::Text));
        }
      }
      if !since.gone.is_empty() {
        body = body.child(label(&words.t("approval.gone"), Shade::Soft));
        for gone in &since.gone {
          body = body.child(self.detail(words, gone, Shade::Soft));
        }
      }
    } else {
      for want in self.wants.iter().filter(|w| !danger(w) || matches!(w, Want::Change(_))) {
        body = body.child(self.detail(words, want, Shade::Text));
      }
    }
    (fixed, body)
  }
}

impl Asking {
  pub(super) fn permissions(
    &self,
    ctx: &mut Ctx,
    approval: &Approval,
    p: &Permissions,
    top: Row,
    side: Column,
  ) -> Element {
    let words = Words::of(ctx);
    let title = match &p.since {
      None => "approval.wants",
      Some(s) if s.new.is_empty() => "approval.changed",
      Some(_) => "approval.changed_more",
    };
    let who = approval.asked_by.as_ref().unwrap_or(&approval.agent);
    let heading = Row::new()
      .flex_full(1.0, 0.0, Some(145.0))
      .min_width(0.0)
      .min_height(height::ROW)
      .padding_horizontal(Space::Sm)
      .align_items(Alignment::Center)
      .child(
        Row::new()
          .min_width(0.0)
          .flex_shrink(1.0)
          .child(cut(&from_the_left(who), Type::Label)),
      )
      .child(label(&words.t(title), Shade::Soft).flex_shrink(1.0))
      .spacing(Space::Sm);
    let top = top.wrap().flex_shrink(0.0).child(heading).child(side);
    let width = self.row_width.get() - MARK - VERB - 2.0 * Space::Sm.px();
    let (fixed, body) = p.rows(&words, ctx.app_ref(), width);
    let own = ctx.element_ref();
    let (guard, pressed) = (self.guard.clone(), own.clone());
    let code = from_the_left(&p.code);
    let link = leads(&own, &code)
      .on_click(move |_| guard.press_link(0, &pressed))
      .child(label(&code, Shade::Link).flex_shrink(1.0));
    let link = Row::new()
      .width(ALL)
      .wrap()
      .spacing(Space::Sm)
      .child(Element::from(link).id(approval.part("link-0")))
      .with_children(p.lines.map(changed));
    let note = match p.mode {
      _ if p.since.as_ref().is_some_and(|s| s.new.is_empty() && s.gone.is_empty()) => "approval.same",
      _ if p.since.is_some() => "approval.still",
      _ if p.wants.is_empty() => "approval.nothing_else",
      Mode::Autopilot => "approval.protected",
      Mode::Read => "approval.reading",
      _ => "approval.workspace",
    };
    let code = line(&words.t("approval.code"), link);
    let note = label(&words.t(note), Shade::Soft);
    let body = if p.wants.contains(&Want::Agents) {
      body.child(note).child(code)
    } else {
      body.child(code).child(note)
    };
    let room = ctx.element_ref();
    let end = self.guard.seen().end.clone();
    let guard = self.guard.clone();
    self
      .watching
      .watches_only([&room, &end], move || guard.seen().sight.is_laid_out());
    let body = ScrollVertical::new(body.ref_element(end))
      .ref_element(room)
      .with_scroll_state(self.scrolled.clone())
      .on_scroll(WheelWithin::takes(ctx))
      .width(ALL)
      .flex_shrink(1.0)
      .min_height(0.0)
      .tab_index(0)
      .focus_visible(|style| style.outline(focus()))
      .describe("a11y_role", "region")
      .describe("a11y_name", words.t("approval.what_is_asked"));
    Column::new()
      .width(ALL)
      .min_height(0.0)
      .flex_shrink(1.0)
      .child(top)
      .child(
        Column::new()
          .width(ALL)
          .min_height(0.0)
          .flex_shrink(1.0)
          .padding_left(MARK + Space::Sm.px())
          .spacing(Space::Xs)
          .child(fixed.id(approval.part("warning")))
          .child(Element::from(body).id(approval.part("body"))),
      )
      .into()
  }
}

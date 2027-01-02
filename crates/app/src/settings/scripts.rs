use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::ui::{ButtonSize, Styled};
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::scripts::{InFolder, Want};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{input, main, plain, quiet};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::page::{note, section, settings_by_name};
use simpleharness_ui::theme::{Shade, Space, Type};

use crate::desk::Desk;
use crate::errand::Errand;
use crate::settings::choice::refused;

pub struct Scripts {
  desk: Desk,
  action: Errand,
  adding: Signal<bool>,
  name: Signal<String>,
  revision: Signal<u64>,
}

impl Component for Scripts {
  type Props = Option<String>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      action: Errand::default(),
      adding: ctx.signal(false),
      name: Signal::new(String::new()),
      revision: ctx.signal(0),
    }
  }
  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let project = ctx.props::<Self::Props>().clone();
    let words = Words::of(ctx);
    let known = self.desk.known.clone();
    let here = known.is_there();
    let is_elsewhere = known.elsewhere().is_some();
    let key = (self.revision.get(), here, self.desk.places.in_front().get());
    let folder = project.clone();
    let listed = ctx.future(key, move |_| {
      let (known, folder) = (known.clone(), folder.clone());
      async move {
        match known.ask(Ask::Scripts(folder)).await? {
          Reply::Scripts(all) => Ok::<_, simpleharness_link::messages::Refusal>(all),
          _ => unreachable!("the runner returns its list of scripts"),
        }
      }
    });
    let disabled = !here || self.action.is_busy();
    let (desk, action, of) = (self.desk.clone(), self.action.clone(), project.clone());
    let open = plain(&words.t(if is_elsewhere {
      "scripts.copy_path"
    } else {
      "scripts.folder"
    }))
    .size(ButtonSize::Sm)
    .disabled(disabled)
    .id("commands-folder")
    .on_click(self.desk.keys.presses().once("commands-folder", move || {
      let (outside, window) = (desk.outside.clone(), desk.window.clone());
      action.ask(&desk, Ask::PrepareScriptFolder(of.clone()), move |reply| match reply {
        Reply::Changed(Some(folder)) if is_elsewhere => window.copy_to_clipboard(&folder),
        Reply::Changed(Some(folder)) => outside.open_folder(&folder),
        _ => {}
      });
    }));
    let adding = self.adding.clone();
    let new = quiet(&words.t("scripts.new"))
      .size(ButtonSize::Sm)
      .disabled(disabled || adding.get())
      .id("new-command")
      .on_click(self.desk.keys.presses().once("new-command", move || adding.set(true)));
    let buttons = Row::new().spacing(Space::Sm).child(open).child(new);
    let is_adding = self.adding.get();
    let mut content = come_and_go("commands")
      .gap(Space::Sm)
      .row_if("form", is_adding.then(|| self.form(&words, &project, disabled)));
    let state = listed.state().get();
    let mut why = self.action.refused();
    // It is asked for again each time the window comes to the front or leaves it, and stands still meanwhile.
    let before = state.data.as_ref().filter(|_| state.is_pending()).map(Ok);
    match state.outcome().or(before) {
      Some(Ok(folder)) if folder.scripts.is_empty() => {
        let empty = words.t_args("scripts.empty", [("folder", written_out(&folder.folder))]);
        content = content.row("empty", note(&empty));
      }
      Some(Ok(folder)) => {
        let rows = folder.scripts.iter().map(|script| {
          let row = self.row(&words, &project, script, disabled);
          (script.name.as_str().into(), row)
        });
        content = content.row("scripts", settings_by_name(rows));
      }
      Some(Err(error)) => why = Some(error.clone()),
      None => {}
    }
    let content = content.row_if("refused", refused(&words, why));
    section(
      &words.t("scripts.heading"),
      Some(buttons.into()),
      Column::new().id("commands").child(content),
    )
  }
}

impl Scripts {
  fn form(&self, words: &Words, project: &Option<String>, disabled: bool) -> Column {
    let (desk, action, project) = (self.desk.clone(), self.action.clone(), project.clone());
    let (name, adding, revision) = (self.name.clone(), self.adding.clone(), self.revision.clone());
    let save = main(&words.t("scripts.create"))
      .disabled(disabled)
      .id("create-command")
      .on_click(self.desk.keys.presses().once("create-command", move || {
        let ask = Ask::NewScript {
          project: project.clone(),
          name: name.get_untracked(),
        };
        let (outside, name, adding, revision) = (desk.outside.clone(), name.clone(), adding.clone(), revision.clone());
        let is_elsewhere = desk.known.elsewhere().is_some();
        action.ask(&desk, ask, move |reply| {
          if let Reply::Changed(Some(file)) = reply {
            name.set(String::new());
            adding.set(false);
            revision.update(|n| *n += 1);
            if !is_elsewhere {
              outside.edit_script(&file);
            }
          }
        });
      }));
    let (adding, action) = (self.adding.clone(), self.action.clone());
    let cancel = plain(&words.t("common.cancel"))
      .disabled(disabled)
      .id("cancel-command")
      .on_click(self.desk.keys.presses().once("cancel-command", move || {
        adding.set(false);
        action.forget();
      }));
    let field = input(&words.t("scripts.name"), &self.name)
      .id("command-name")
      .placeholder(&words.t("scripts.name"));
    let row = Row::new()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(Column::new().flex(1.0).min_width(0.0).child(field))
      .child(cancel)
      .child(save);
    Column::new()
      .spacing(Space::Xs)
      .child(row)
      .child(note(&words.t("scripts.name_hint")))
  }

  fn row(&self, words: &Words, project: &Option<String>, script: &InFolder, disabled: bool) -> Row {
    let mut row = Row::new()
      .spacing(Space::Md)
      .padding(Space::Sm)
      .align_items(Alignment::Center)
      .child(
        Column::new()
          .width(100.0)
          .child(Text::new(&format!("/{}", written_out(&script.name))).variant(Type::Label.wrapped())),
      );
    let wants = script.allowed.as_ref().unwrap_or(&script.wants);
    let shade = if wants.iter().any(|w| w.can_do_harm(Mode::Autopilot)) {
      Shade::Attention
    } else {
      Shade::Soft
    };
    let mut details = Column::new().flex(1.0).min_width(0.0).child(
      Text::new(&summary(words, wants))
        .variant(Type::Label.wrapped())
        .color(shade),
    );
    if script.asks_again {
      details = details.child(note(&words.t("scripts.again")));
    }
    if let Some(why) = &script.why_not {
      details = details.child(note(&words.told(why)));
    }
    row = row.child(details);
    if script.allowed.is_some() {
      let ask = Ask::TakeBackScript {
        project: project.clone(),
        name: script.name.clone(),
      };
      let (desk, action, rev) = (self.desk.clone(), self.action.clone(), self.revision.clone());
      let id = format!("take-back-{}", script.name);
      let take = quiet(&words.t("scripts.take"))
        .size(ButtonSize::Sm)
        .disabled(disabled)
        .id(&*id)
        .describe("a11y_name", words.t_args("scripts.take_name", [("name", &script.name)]))
        .on_click(self.desk.keys.presses().once(&id, move || {
          let rev = rev.clone();
          action.ask(&desk, ask.clone(), move |_| rev.update(|n| *n += 1));
        }));
      row = row.child(take);
    }
    row
  }
}

fn summary(words: &Words, wants: &[Want]) -> String {
  if wants.is_empty() {
    return words.t("scripts.basic").to_string();
  }
  wants
    .iter()
    .map(|want| match want {
      Want::Run(program) => words.t_args("scripts.runs", [("program", written_out(&program.command))]),
      Want::Secrets(secrets) => {
        let names: Vec<_> = secrets.iter().map(|secret| &*secret.name).collect();
        words.t_args("scripts.secrets", [("names", names.join(", "))])
      }
      Want::Change(files) => words.t(if files.every { "scripts.every" } else { "scripts.write" }),
      Want::Read(files) => words.t(if files.every {
        "scripts.all_files"
      } else {
        "scripts.read"
      }),
      Want::ReadChat => words.t("scripts.chat"),
      Want::Agents => words.t("scripts.agents"),
      Want::TellAgent => words.t("scripts.tell"),
      Want::OpenChats => words.t("scripts.opens"),
    })
    .collect::<Vec<_>>()
    .join(", ")
}

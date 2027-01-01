use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::install::{Command, Install};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::visible::written_out;
use simpleharness_ui::code::Stands;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, dialog, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::output::{Output, Printed};

use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Ended;
use crate::place::{Dialog, Opened};

/// On another computer, whose runner does it.
pub struct InstallThere {
  desk: Desk,
  install: Install,
  asks: Errand,
  command: Signal<Option<(Command, Signal<Printed>)>>,
  failed: Mutex<Option<(Arc<str>, Signal<Printed>)>>,
}

impl Component for InstallThere {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, opened) = (Desk::of(ctx), ctx.props::<Opened>().clone());
    let Dialog::Install { agent, update } = opened.dialog() else {
      unreachable!()
    };
    let install = Install {
      program: agent.program().expect("an API has nothing to install"),
      is_update: *update,
    };
    let (asks, command) = (Errand::default(), ctx.signal(None));
    asks.ask(&desk, Ask::HowToInstall(install), {
      let command = command.clone();
      move |reply| {
        if let Reply::HowToInstall(there) = reply {
          let printed = Printed::whole(&*there.command);
          command.set(Some((there, printed)));
        }
      }
    });
    let was_at_work = Mutex::new(false);
    let known = desk.known.clone();
    let dialogs = desk.dialogs.clone();
    ctx.on_effect(move || {
      let now = known.installing(install.program);
      let is_at_work = now.as_ref().is_some_and(|own| own.ended.is_none());
      let was = std::mem::replace(
        &mut *was_at_work.lock().unwrap_or_else(PoisonError::into_inner),
        is_at_work,
      );
      if was && now.is_none() {
        dialogs.close(&opened);
      }
    });
    Self {
      desk,
      install,
      asks,
      command,
      failed: Mutex::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened>().clone();
    let Dialog::Install { agent, update } = opened.dialog() else {
      unreachable!()
    };
    let words = Words::of(ctx);
    let (command, going) = (self.command.get(), self.desk.known.installing(self.install.program));
    let computer = written_out(self.desk.known.elsewhere().unwrap_or_default());
    let on = ("computer", &*computer);
    let of = [("agent", agent.name()), on];
    let ended = going.as_ref().and_then(|going| going.ended.as_ref());
    let is_at_work = going.as_ref().is_some_and(|going| going.ended.is_none());

    let title = words.t_args(
      if *update {
        "agents.there.update"
      } else {
        "agents.there.install"
      },
      of,
    );
    let note = command.as_ref().map(|(command, _)| {
      let said = [on, ("shell", &*command.shell), ("maker", self.install.program.maker())];
      says(&match *update {
        true => words.t_args("agents.there.update_note", said),
        false => words.t_args("agents.there.install_note", said.into_iter().chain([of[0]])),
      })
    });
    let runs = command.as_ref().map(|(_, printed)| Output {
      id: "agent-command".into(),
      label: title.clone(),
      heading: Some(words.t("agents.there.command")),
      printed: printed.clone(),
      stands: Stands::InChat,
    });
    let goes_on = is_at_work.then(|| says(&words.t("agents.there.goes_on")));
    let not_asked = self.asks.refused().map(|refusal| refused(&words.told(&refusal.told)));
    let why = ended.map(|ended| match ended {
      Ended::Refused(refusal) => refused(&words.told(&refusal.told)),
      Ended::Failed(installed) if installed.is_late => refused(&words.t_args("agents.there.is_late", [on])),
      Ended::Failed(_) => refused(&words.t_args("agents.there.failed", of)),
    });
    let (known, install) = (self.desk.known.clone(), self.install);
    let label = match ended {
      Some(_) => words.t("common.try_again"),
      None => words.t_args(
        if *update {
          "agents.there.updates_on"
        } else {
          "agents.there.installs_on"
        },
        [on],
      ),
    };
    let begins = main(&label)
      .id("agent-install-there")
      .loading(is_at_work)
      .disabled(command.is_none() || self.desk.known.is_away())
      .on_click(
        self
          .desk
          .keys
          .presses()
          .once("agent-install-there", move || known.installs(install)),
      );
    let dialogs = self.desk.dialogs.clone();
    let closes = opened.clone();
    let close = quiet(&words.t(if is_at_work { "common.close" } else { "common.cancel" }))
      .id("agent-install-close")
      .on_click(move |_| dialogs.close(&closes));
    let texts = [note, goes_on, not_asked, why].map(|text| text.map(Element::from));
    let [note, goes_on, not_asked, why] = texts;
    let printed = self.printed(ended, &words).map(Element::from);
    let all = [note, runs.map(Element::from), goes_on, not_asked, why, printed];
    dialog(ctx, &opened, &title)
      .id("agent-install")
      .children(all.into_iter().flatten())
      .footer(buttons([close, begins]))
  }
}

impl InstallThere {
  fn printed(&self, ended: Option<&Ended>, words: &Words) -> Option<Output> {
    let Some(Ended::Failed(installed)) = ended else {
      return None;
    };
    if installed.output.is_empty() {
      return None;
    }
    let mut kept = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
    let is_kept = kept.as_ref().is_some_and(|(text, _)| **text == *installed.output);
    if !is_kept {
      let text: Arc<str> = installed.output.as_str().into();
      *kept = Some((text.clone(), Printed::whole(text)));
    }
    let (_, printed) = kept.as_ref()?;
    let says = words.t("agents.there.printed");
    Some(Output {
      id: "agent-install-printed".into(),
      label: says.clone(),
      heading: Some(says),
      printed: printed.clone(),
      stands: Stands::InChat,
    })
  }
}

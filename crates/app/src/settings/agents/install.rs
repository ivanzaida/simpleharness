use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::settings::AgentKind;
use simpleharness_ui::code::Stands;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, dialog, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::output::{Output, Printed};
use simpleharness_ui::words::how_to_install;
use url::Url;

use crate::desk::Desk;
use crate::place::{Dialog, Opened};

pub struct Install {
  desk: Desk,
  printed: Signal<Printed>,
}

impl Component for Install {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let (_, command) = instructions(ctx.props::<Opened>());
    Self {
      desk: Desk::of(ctx),
      printed: Printed::whole(command),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened>().clone();
    let Dialog::Install { agent, update } = opened.dialog() else {
      unreachable!()
    };
    let (maker, command) = instructions(&opened);
    let words = Words::of(ctx);
    let title = if *update { "agents.update" } else { "agents.install" };
    let title = words.t_args(title, [("agent", agent.name())]);
    let note = if IS_A_MAC {
      "agents.command_note_on_a_mac"
    } else {
      "agents.command_note"
    };
    let note = words.t_args(note, [("maker", maker), ("agent", agent.name())]);
    let page = how_to_install(agent)
      .and_then(|page| Url::parse(page).ok())
      .expect("both programs have instructions");
    let desk = self.desk.clone();
    let open = quiet(&words.t("agents.instructions"))
      .id("agent-instructions")
      .on_click(move |_| desk.show(&page));
    let desk = self.desk.clone();
    let copy = main(&words.t("agents.copy_command"))
      .id("agent-copy-command")
      .on_click(move |_| {
        desk.window.copy_to_clipboard(command.to_owned());
      });
    dialog(ctx, &opened, &title)
      .id("agent-install")
      .child(says(&note))
      .child(Output {
        id: "agent-command".into(),
        label: title,
        has_heading: false,
        printed: self.printed.clone(),
        stands: Stands::InChat,
      })
      .footer(buttons([open, copy]))
  }
}

fn instructions(opened: &Opened) -> (&'static str, &'static str) {
  let Dialog::Install { agent, update } = opened.dialog() else {
    unreachable!()
  };
  match (agent, update) {
    (AgentKind::ClaudeCode { .. }, false) if IS_A_MAC => {
      ("Anthropic", "curl -fsSL https://claude.ai/install.sh | bash")
    }
    (AgentKind::Codex { .. }, false) if IS_A_MAC => ("OpenAI", "curl -fsSL https://chatgpt.com/codex/install.sh | sh"),
    (AgentKind::ClaudeCode { .. }, false) => ("Anthropic", "irm https://claude.ai/install.ps1 | iex"),
    (AgentKind::ClaudeCode { .. }, true) => ("Anthropic", "claude update"),
    (AgentKind::Codex { .. }, false) => ("OpenAI", "irm https://chatgpt.com/codex/install.ps1 | iex"),
    (AgentKind::Codex { .. }, true) => ("OpenAI", "codex update"),
    (AgentKind::Api { .. }, _) => unreachable!(),
  }
}

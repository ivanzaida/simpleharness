/// What a model reads, which is English whatever language the window has, and what is called in a page.
pub(super) const FOR_NO_PERSON: &[&str] = &["app/src/web/agent/words.rs", "app/src/web/system/inside.rs"];

pub(super) const LOOK_LIKE_TEXTS: &[(&str, &[&str])] = &[
  ("app/src/chat/approval.rs", &["approval"]),
  ("app/src/chat/approval/words.rs", &["PowerShell"]),
  ("app/src/chat/transcript.rs", &["{chat} waits"]),
  ("app/src/chat/transcript/lines.rs", &["bottom", "lines"]),
  (
    "app/src/frame/shortcuts.rs",
    &[
      "Ctrl+N",
      "Ctrl+K",
      "Ctrl+,",
      "Alt+Left",
      "Alt+Right",
      "BrowserBack",
      "BrowserForward",
      "F6",
    ],
  ),
  ("app/src/on_screen/order.rs", &["ComboLBox"]),
  ("app/src/on_screen/pane.rs", &["NonRudeHWND"]),
  (
    "app/src/registered.rs",
    &[
      r"Software\Classes",
      r"{CLASSES}\AppUserModelId\{APP_USER_MODEL_ID}",
      r"{CLASSES}\{SCHEME}",
      r"{scheme}\shell\open\command",
      "DisplayName",
      "IconUri",
      "CustomActivator",
      "URL:{NAME}",
      r"{scheme}\DefaultIcon",
      "URL Protocol",
    ],
  ),
  (
    "app/src/side/browser.rs",
    &["Ctrl+V", "Ctrl+Shift+V", "Shift+Insert", "Ctrl+X"],
  ),
  ("app/src/story/steps/scheduled.rs", &["%A, %d %B %Y, %H:%M"]),
  (
    "app/src/story/steps/words.rs",
    &["*** Delete File: ", "*** Update File: ", "*** Add File: "],
  ),
  ("app/src/web/agent/secrets.rs", &["Secrets"]),
  ("app/src/web/rules.rs", &["yours"]),
  ("app/src/web/system.rs", &["Tab"]),
  (
    "app/src/web/system/complaints.rs",
    &["Uncaught in a promise", "Uncaught"],
  ),
  (
    "app/src/web/system/installed.rs",
    &[
      r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
      r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
    ],
  ),
  ("ui/src/browser/asks.rs", &["No", "Yes", "Text", "SignIn"]),
  ("ui/src/browser/opened/picker.rs", &["{day}T{}", "{year:04}-W{week:02}"]),
  ("ui/src/code/lines.rs", &["folded {}", "note {number}"]),
  (
    "ui/src/i18n.rs",
    &[
      "the text `{key}` in `{language}` {fault}",
      "there is no text `{key}` in `{language}`",
      "gets no value for its place `{name}`",
      "has no place `{name}`",
    ],
  ),
  (
    "ui/src/keys.rs",
    &[
      "Escape",
      "Space",
      "Comma",
      "Period",
      "Arrow{last}",
      "Digit",
      "Key",
      "Enter",
    ],
  ),
  ("ui/src/picture/over.rs", &["Left", "Right"]),
  (
    "ui/src/sent/fold.rs",
    &["[Cut here", "[This is the first ", "[This is part "],
  ),
  ("ui/src/theme.rs", &["Inter Variable", "JetBrains Mono"]),
  ("ui/src/usage.rs", &["CNY"]),
];

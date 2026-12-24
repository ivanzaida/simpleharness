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
    ],
  ),
  (
    "app/src/story/steps/words.rs",
    &["*** Delete File: ", "*** Update File: ", "*** Add File: "],
  ),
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

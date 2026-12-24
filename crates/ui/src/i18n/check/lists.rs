pub(super) const STILL_WITH_TEXTS: &[&str] = &[
  "app/src/chat/approval/words.rs",
  "app/src/chat/picture.rs",
  "app/src/chat/step.rs",
  "app/src/chat/step/helper.rs",
  "app/src/chat/transcript.rs",
  "app/src/chat/transcript/lines.rs",
  "app/src/command_line.rs",
  "app/src/known.rs",
  "app/src/known/busy.rs",
  "app/src/known/connection.rs",
  "app/src/outside.rs",
  "app/src/story/steps.rs",
  "app/src/story/steps/explored.rs",
  "app/src/story/steps/tested.rs",
  "app/src/story/steps/words.rs",
  "ui/src/chat.rs",
  "ui/src/menu.rs",
];

/// Without `.rs` it is the file and all that is in the folder of the same name.
pub(super) const OF_TASKS_NOT_YET_MERGED: &[(u8, &[&str])] = &[
  (
    14,
    &[
      "app/src/chat/answers",
      "app/src/chat/end",
      "app/src/chat/plan",
      "app/src/chat/unanswered",
    ],
  ),
  (
    17,
    &[
      "app/src/chat/mode_menu",
      "app/src/chat/project_menu",
      "app/src/chat/servers_menu",
      "app/src/chat/under_box",
    ],
  ),
  (42, &["ui/src/agent_menu"]),
  (52, &["ui/src/words"]),
];

pub(super) const LOOK_LIKE_TEXTS: &[(&str, &[&str])] = &[
  ("app/src/chat/approval.rs", &["approval"]),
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
];

pub(super) const STILL_WITH_TEXTS: &[&str] = &[
  "app/src/command_line.rs",
  "app/src/known.rs",
  "app/src/known/busy.rs",
  "app/src/known/connection.rs",
  "app/src/outside.rs",
  "app/src/story/steps.rs",
  "app/src/story/steps/explored.rs",
  "app/src/story/steps/tested.rs",
  "app/src/story/steps/words.rs",
  "ui/src/accounts.rs",
  "ui/src/chat.rs",
  "ui/src/code.rs",
  "ui/src/code/lines.rs",
  "ui/src/copy.rs",
  "ui/src/dialog/sheet.rs",
  "ui/src/diff.rs",
  "ui/src/diff/compared.rs",
  "ui/src/menu.rs",
  "ui/src/name_value.rs",
  "ui/src/notice.rs",
  "ui/src/output/reader.rs",
  "ui/src/picture.rs",
  "ui/src/plan.rs",
  "ui/src/question.rs",
  "ui/src/reply/block.rs",
  "ui/src/reply/written.rs",
  "ui/src/rows.rs",
  "ui/src/search.rs",
  "ui/src/sent.rs",
  "ui/src/servers.rs",
  "ui/src/settings_sidebar.rs",
  "ui/src/sidebar.rs",
  "ui/src/step.rs",
  "ui/src/title_bar.rs",
  "ui/src/words.rs",
];

/// Without `.rs` it is the file and all that is in the folder of the same name.
pub(super) const OF_TASKS_NOT_YET_MERGED: &[(u8, &[&str])] = &[
  (
    13,
    &[
      "app/src/chat.rs",
      "app/src/chat/picture",
      "app/src/chat/step",
      "app/src/chat/transcript",
    ],
  ),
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
  (18, &["app/src/chat/approval", "app/src/chat/asking"]),
  (42, &["ui/src/agent_menu"]),
  (43, &["ui/src/details", "ui/src/helper_task", "ui/src/pane"]),
  (46, &["ui/src/picture/over"]),
];

pub(super) const LOOK_LIKE_TEXTS: &[(&str, &[&str])] = &[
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
  ("ui/src/output/reader.rs", &["top", "bottom"]),
  (
    "ui/src/sent/fold.rs",
    &["[Cut here", "[This is the first ", "[This is part "],
  ),
  ("ui/src/theme.rs", &["Inter Variable", "JetBrains Mono"]),
];

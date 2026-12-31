# What is only a stub in the app for the iPhone

`crates/ios` shows the screens of the page `iPhone - Screens` and is connected to nothing. Whatever only looks as if it worked is in this
list, so that none of it is forgotten. In the code each is a `Stub` in `crates/ios/src/stubs.rs`, and a press on one writes
`this is not built yet` with its id into the log. The tests `stubs` fail if the list and the code differ.

- **A new stub** gets a variant of `Stub`, a call of `stands_in()` where it is pressed, and a line here.
- **One that is built** loses all three. When the table is empty, `stubs.rs` and this file go as well.

What each of them has to do in the end is written in `PLAN.md`, "On an iPhone".

| Stub | Where | What it does now | What it has to do |
|---|---|---|---|
| `world` | everywhere | projects, chats, talks, agents, times, computers and the relay come from `made_up/world.json`; what is done in the app is in `phone.rs` and gone when it ends | get all of it from the runners through `crates/link` and the relay, and keep it up to date |
| `scan` | Scan the Code | no camera: a drawn code in the finder. A press on it finds `418206`; held down it shows the next thing that can go wrong: another program's code, a used up one, a silent relay, no camera | show the camera and read the code; needs `NSCameraUsageDescription` |
| `torch` | Scan the Code | nothing | turn on the light of the iPhone |
| `typed-code` | Enter the Code | knows only `relay.kim.dev` and the codes below | take any relay, and the code that a computer shows |
| `connect` | Connecting | waits a moment and is connected, or refused by what the code stands for | exchange the keys over the relay, and say why it did not work |
| `load-chats` | Chats, after connecting | waits a moment, then all chats are there at once | fill the list as each computer answers |
| `try-again` | Chat of a computer that is offline | the computer is there at once | look for it again, and by itself too, as its text promises |
| `open-settings` | No Access to the Camera | nothing | open the settings of the iPhone for this app; the same for the photos and the microphone, where nothing asks yet |
| `rename-chat` | Menu of a chat, Rename | changes the name in the app only; one longer than 40 characters is refused with a made-up reason, to show how that looks | have the runner save it, and show its reason if it refuses |
| `archive-chat` | Menu of a chat, Archive and Bring Back | the chat leaves the list and is found by the search, until the app ends; "a command runs" is never the reason why it cannot be archived, for no made-up chat has only a command | have the runner archive it or bring it back, and know of commands |
| `delete-chat` | Delete This Chat? | the chat leaves the list and the search, until the app ends; worktrees, commits and files that would be lost are from `made_up/world.json` | ask the runner what would be lost, also while it still looks or cannot say it, and delete the chat with its worktrees; planned messages and commands that stop are not said yet |
| `attach` | Message box and New Chat, plus | photo library, camera and file each put in a made-up picture | choose from photos, camera and files, and send them; needs words for `Info.plist` |
| `dictate` | Message box and New Chat, microphone | writes made-up words one after the other | dictate into the field; needs words for `Info.plist` |
| `share-picture` | Pictures | nothing | open the sheet of iOS for sharing |
| `agent-choice` | Agent | takes the choice for this chat, until the app ends; agents, accounts, limits and models are made up | tell the runner, and get agents, accounts and models from it |
| `chat-mode` | Agent and New Chat, mode | the same | tell the runner |
| `send` | Message box | puts the message into the chat and says that the agent works; no answer ever comes | send it to the runner |
| `waiting` | Messages that wait, their dots | steers, changes and takes them away in the app only; none is ever sent when the agent is done, and a steered one is never read | keep them at the runner, and send, steer, change and remove them there |
| `change-message` | A message held down, Change | all that came after it is removed in the app only | have the runner begin again from there |
| `stop` | Message box | the chat says that it was stopped | stop the turn at the runner |
| `go-on` | Card of a turn that broke off | the agent works again, at a limit with the next account; nothing comes of it | begin the turn again at the runner, or with the next account that is free |
| `allow-command` | Run a Command? | both ways to allow go on to the next thing it asks; "in This Chat" is remembered nowhere | answer the runner, once or for the chat, after Face ID if that is on |
| `allow-change` | Change a File? | the same | the same |
| `deny` | both sheets | goes on like "Allow" | answer the runner with a no |
| `answer` | Claude Asks | the answers stand in the chat, and nobody gets them | send them, and close the sheet if they were given at a computer meanwhile |
| `plan-edits` | Plan | changes the mode of the chat in the app when the plan starts | tell the runner |
| `plan-different` | Plan, the field | the words stand in the chat, and no other plan comes | send them, and show the next plan |
| `plan-start` | Plan | closes it, and the agent works | accept the plan at the runner, after Face ID if that is on |
| `new-chat-start` | New Chat | always opens the made-up chat "Stop search", with what was written as its first message | start a chat with all that was chosen, and show the reason if that fails |
| `notices` | Settings | a switch that is forgotten when the app ends | ask iOS for them and get them over the relay |
| `face-id` | Settings | a switch that is forgotten when the app ends and guards nothing | ask for the face before an approval; needs `NSFaceIDUsageDescription` |
| `appearance` | Settings | counts at once and is forgotten when the app ends | keep the choice |
| `disconnect` | Disconnect This iPhone? | goes back to the first screen | delete the keys and what was loaded, and tell the relay |

## The made-up codes

Typed as `relay.kim.dev/<code>`, each connects to another made-up world. Any other code is refused as wrong, and another relay doesn't answer.

| What is there | Code |
|---|---|
| one computer | `418206` |
| two computers | `418207` |
| two computers, and one of them is offline | `418208` |
| one computer, which is offline | `418209` |
| no chat yet | `418201` |
| no project yet | `418200` |
| the relay doesn't answer | `418299` |

## Not a stub, and missing all the same

- **Whatever goes on while the app is closed.**
- **VoiceOver** sees nothing: lurq 0.90 tells iOS of no element. The names of the buttons are there for it.
- **A menu in a sheet** hangs too high, by as much as the sheet stands below the top: lurq 0.90.2 places a `Popup` without the way that a
  `Sheet` has moved. Ours are right as soon as lurq is.
- **A real iPhone:** `scripts/ios_app.py` builds for the simulator alone. Signing and the trial that `PLAN.md` asks for are still to come.
- **`crates/ios/src/simulator.rs`** goes as soon as wgpu no longer tries indirect commands in the simulator. 31.0.1 does, and is ended for it.
- **Reasons that only a runner knows:** why a chat could not be started, or that a sheet was answered at a computer meanwhile.

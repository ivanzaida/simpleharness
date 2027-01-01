# What is only a stub in the app for the iPhone

`crates/ios` shows the screens of the page `iPhone - Screens` and is connected to nothing. Whatever only looks as if it worked is in this
list, so that none of it is forgotten. In the code each is a `Stub` in `crates/ios/src/stubs.rs`, and a press on one writes
`this is not built yet` with its id into the log. The tests `stubs` fail if the list and the code differ.

- **A new stub** gets a variant of `Stub`, a call of `stands_in()` where it is pressed, and a line here.
- **One that is built** loses all three. When the table is empty, `stubs.rs` and this file go as well.

What each of them has to do in the end is written in `PLAN.md`, "On an iPhone".

| Stub | Where | What it does now | What it has to do |
|---|---|---|---|
| `world` | everywhere | projects, chats, talks, agents, times and the name of the computer come from `made_up/world.json`; what is done in the app is in `phone.rs` and gone when it ends | get all of it from the runner through `crates/link`, and keep it up to date |
| `scan` | Scan the Code | no camera: a drawn code in the finder, and a press on it connects | show the camera, read the code of the computer, exchange the keys; needs `NSCameraUsageDescription` |
| `torch` | Scan the Code | nothing | turn on the light of the iPhone |
| `address` | Connect | opens "Computer not Found" at once | ask for an address and connect to it; the sheet for that is not drawn |
| `try-again` | Computer not Found | connects at once | look for the computer again, and by itself too, as its text promises |
| `step-details` | Chat | nothing | open what a step did: commands, their output, changes; not drawn |
| `rename-chat` | Menu of a chat, Rename | changes the name in the app only; one longer than 40 characters is refused with a made-up reason, to show how that looks | have the runner save it, and show its reason if it refuses |
| `archive-chat` | Menu of a chat, Archive and Bring Back | the chat leaves the list and is found by the search, until the app ends; "a command runs" is never the reason why it cannot be archived, for no made-up chat has only a command | have the runner archive it or bring it back, and know of commands |
| `delete-chat` | Delete This Chat? | the chat leaves the list and the search, until the app ends; worktrees, commits and files that would be lost are from `made_up/world.json` | ask the runner what would be lost, also while it still looks or cannot say it, and delete the chat with its worktrees; planned messages and commands that stop are not said yet |
| `attach` | Message box, plus | puts in the same made-up picture each time | choose from photos, camera and files, and send them |
| `dictate` | Message box, microphone | nothing | dictate into the field; needs words for `Info.plist` |
| `agent-choice` | Message box, while writing | nothing | choose agent and model; the menu is not drawn |
| `send` | Message box | puts the message into the chat and says that the agent works; no answer ever comes | send it to the runner, and steer if the agent works |
| `stop` | Message box | the chat says "Stopped" | stop the turn at the runner |
| `allow-command` | Run a Command? | both ways to allow go on to the next thing it asks; "in This Chat" is remembered nowhere | answer the runner, once or for the chat, after Face ID if that is on |
| `allow-change` | Change a File? | the same | the same, and colour the code of the change |
| `deny` | both sheets | goes on like "Allow" | answer the runner with a no |
| `answer` | Claude Asks | "Skip" and "Answer" only close it | send the choice, or that there is none; more questions than one, and several choices |
| `own-words` | Claude Asks, the last choice | is only ticked | open a field for an own answer; not drawn |
| `plan-edits` | Plan | nothing | choose whether edits are allowed; the menu is not drawn |
| `plan-different` | Plan, the field | keeps the text to itself | send it, and show the next plan |
| `plan-start` | Plan | closes it | accept the plan at the runner, after Face ID if that is on |
| `new-chat-project` | New Chat | nothing | choose a project of the computer; the menu is not drawn |
| `new-chat-agent` | New Chat | nothing | choose agent and model; the menu is not drawn |
| `new-chat-mode` | New Chat | nothing | choose what the agent may do; the menu is not drawn |
| `new-chat-start` | New Chat | always opens the made-up chat "Stop search"; what was written stands below its talk | start a chat with this message |
| `face-id` | Settings | a switch that forgets its state and guards nothing | ask for the face before an approval; needs `NSFaceIDUsageDescription` |
| `appearance` | Settings | goes on to the next look with each press, and is forgotten when the app ends | a menu with the three, which is not drawn, and keep the choice |
| `disconnect` | Settings | goes back to the first screen | forget the computer and its key, and tell the runner |

## Not a stub, and missing all the same

- **Not drawn:** how to come back to a question or an approval that was put away with X. Now it comes again when the chat is opened again.
- **Notices** and all that goes on while the app is closed.
- **VoiceOver** sees nothing: lurq 0.90 tells iOS of no element. The names of the buttons are there for it.
- **A real iPhone:** `scripts/ios_app.py` builds for the simulator alone. Signing and the trial that `PLAN.md` asks for are still to come.
- **`crates/ios/src/simulator.rs`** goes as soon as wgpu no longer tries indirect commands in the simulator. 31.0.1 does, and is ended for it.
- **The screens of the page `Relay` for a phone** are not in this app.

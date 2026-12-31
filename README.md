# simpleharness

simpleharness is a Windows desktop app for working on one project with several coding agents.
It runs Claude Code and Codex, and connects to DeepSeek and other APIs that support OpenAI-style chat completions.
You can ask one agent to trace a bug, switch to another in the same chat to fix it, and review the changes together.
Your MCP servers in Claude Code, Codex and dsh can be imported with their keys, so that every agent here can use them.
When an agent runs out of room, it writes a memory of the chat, from which all its agents go on. You keep the whole chat.
The agents share tools for reading files, editing them and running commands.
On Windows they can also [use the programs on your PC](#let-agents-use-programs), once you switch that on.
With `/goal All tests pass` an agent works on by itself, turn after turn, until a command or a model says that this holds.
It has no limit of time or cost, so look at it now and then; you can pause or end it at any moment.

**[Download it](https://github.com/ivanzaida/simpleharness/releases/latest)** for Windows 11 x64, or build it from this repository.
The installer is not signed by a publisher yet, so Windows may warn before it opens.
On a Mac it runs as a preview. For one with Apple silicon and macOS 14.4 or later, take the file that ends in `-arm64.zip`: open it and
move **simpleharness** to Applications before you start it. If the release has no such file, [build it yourself](#build-and-install).

## What you need

Choose at least one way to talk to a model. simpleharness supplies neither the models nor an account.

- For Claude Code or Codex, install the corresponding command-line program and make sure Windows can find
  `claude` or `codex` on your `PATH`. Use an account with access to that service.
- For DeepSeek, have an API key ready. For another compatible API, you also need its base address and a model name.

Online services need a network connection. The provider receives the messages and project context you send to its model.
While you have a chat before you, simpleharness also asks its model after each reply for a suggestion of your next message. That sends the
same chat once more, or only its end. **Suggest my next message** under Settings, General turns it off.
A picture from the web in a reply is loaded in Autopilot, or from a site that you allowed in the chat. Any other waits for **Show**, and
so does a long address or one that may hold a key. An old chat shows only
[pictures that are saved with it](docs/tools/web.md#pictures-in-replies).
Install Git for Windows for version control and worktrees. The browser pane uses the Microsoft Edge WebView2 Runtime.

## Build and install

Install [rustup](https://rustup.rs/) for Windows x64 with the MSVC toolchain and the Visual Studio Build Tools
**Desktop development with C++** workload, including the Windows SDK and CMake tools.
The repository pins Rust 1.95.0 in [rust-toolchain.toml](rust-toolchain.toml). Allow network access for the first build.

In PowerShell, from the root of your checkout, run

```powershell
.\scripts\install.ps1
```

The script builds the release in `target\release`, installs it under `%LOCALAPPDATA%\Programs\simpleharness`
and adds **simpleharness** to the Start menu. To choose a different parent folder, use
`.\scripts\install.ps1 -Folder D:\apps` for an installation in `D:\apps\simpleharness`.

Open **simpleharness**, set up an account in Settings, add a project folder and start a chat.
**New chats default to Autopilot.** Agents can read and change files and run commands without asking, even outside
the project folder, with your Windows account's access. Change the mode in Settings under General, for a project,
or under the message box for one chat. A whole drive or your user folder starts in Workspace read. Existing chats
keep their mode. The runner can keep working after you close the window.

On a Mac, install Xcode's command line tools and rustup, and run

```sh
python3 scripts/mac_app.py install
```

It builds `simpleharness.app`, signs it and puts it into `/Applications`. Name another folder behind `install` to have it there.

To update, finish your work, close the app and stop the runner before running the same script from updated source.
The script leaves your chats, keys and settings in place.

## The installer

On Windows 11 x64 `simpleharness-<version>-x64.msi` installs the app for you alone and never asks for an administrator. It is under
[Releases](https://github.com/ivanzaida/simpleharness/releases). To build one, install the .NET SDK and WiX with `dotnet tool install --global wix --version 5.0.2`, then run

```powershell
python scripts/dev.py release
python installer/build.py
```

It lies in `target\installer`. Open it, or run `msiexec /i <file> /quiet`, or `/passive` to see its progress. The app goes into
`%LOCALAPPDATA%\Programs\simpleharness`. For another folder add `INSTALLFOLDER="D:\apps\simpleharness"` the first time; updates stay there.
Install a newer version the same way, or let the app do it as below, and it opens when it is there. While simpleharness or one of its
programs runs, the installer changes nothing and says so. An older version is refused: remove the newer one first.

Remove **simpleharness** under Installed apps in the settings of Windows. That leaves what is yours, and a new install finds it again:

- **Chats, settings and sign-ins** lie in one folder. Before you remove the app, look in Settings under General: **Storage** says which.
  It is `data` beside `simpleharness.exe`, `%LOCALAPPDATA%\simpleharness` if you had an earlier version, or where you moved it. To take
  them away too, delete this folder and `%LOCALAPPDATA%\simpleharness`, in which `data-folder.json` names it.
- **Keys and tokens** are in Windows Credential Manager, under Windows Credentials. Their names begin with `simpleharness/`: open each
  and choose Remove.

### Move your data

**Move** in Settings under General, **Storage**, takes chats, settings, sign-ins and cache to another folder or drive. It waits for agents
or stops them. Then the window closes and comes back twice: once to end the app's own browser and show how far the copying is, and once to
open on the new folder. Everything is compared, and only then is the old folder deleted. If anything goes wrong before that, or you cancel,
the app goes on with the old folder. If it had already closed to open on the new one, what was left there stays, and the app says where. A
network drive is refused, and so are a project of the app and a drive that can't keep other people on the computer out, such as a stick
with exFAT. If the folder is not there later, for its drive is not connected, the app says so and lets you try again or choose the folder.
On a Mac the data stay in Application Support.

### Updates

A copy that came from the installer looks for a newer version once a day. On a Mac that is the signed app, in a folder that you may
change, such as Applications; one that you build yourself does so only if you have the certificate of its developer. If there is one, a line above **Settings** says so. A press shows
what is new, and only **Update** downloads it. The update waits until no agent works. Then the window closes, the new version is installed,
and the window opens again with your chats, keys and settings. Only a package signed with the key of simpleharness is started, and on
a Mac only an app with the same signature as the one that is there takes its place.

What is sent to `shipmap.lurq.dev` is a random number for this installation, its version, and the kind of system and installer, such as an MSI
for Windows on x64 or a ZIP for a Mac with Apple silicon. As with every website, it also sees the address you connect from. Nothing is sent about you, your projects, your chats or your
accounts. With the same look the app reads a public list on GitHub that says which versions of Claude Code and Codex were tried with it.
Nothing is sent for that but the request itself. To stop that, switch off **Look for updates once a day** in Settings under General.

After a crash, simpleharness asks whether you want to send a report to `errors.lurq.dev`, and shows all that would be in it: the version, the
kind of Windows, the time, and where in our own code it broke. Nothing in it comes from your chats, projects or files. The server keeps your
internet address without its end. **Crash reports** in Settings under General has "Always" and "Never" as well.

If an update fails, the old version opens again and says why. If a new version is installed but does not start, go back to the one before.
First find its package in `updates\previous` in the folder that **Storage** names, or `data-folder.json` in
`%LOCALAPPDATA%\simpleharness` if the app does not open: it has the older version in its name. Only if it is there, remove
**simpleharness** under Installed apps and open the package. On a Mac the package lies in
`~/Library/Application Support/simpleharness/updates/previous`: open it and move the app to where the new one is. Your chats, keys and settings stay. The app puts the package of each version
there that it installs, and before the next update looks whether it still is, byte for byte, the one that was signed.

## Let agents use programs

On Windows an agent can look at the window of a program, click and type in it, with any model. This is off until you turn on
**Let agents use programs** under Settings, General. An agent then asks before it first uses a program in a chat, but **in Autopilot
it does not ask**. While it works you see its cursor, a frame around the window and a sign with **Stop**. Where it needs your mouse and
keyboard the sign says so, and Esc stops it. It types into no field for a password.
What stands in a window can mislead an agent, and a program has your sign-ins: [what it can and cannot do](docs/tools/computer.md).

## Give commands a token

A command such as `gh release create` needs a token that no agent should read. Add it under **Secrets** in the settings of the project, or
in **General** for every project. Agents see its name and what it is for. simpleharness keeps the value in Windows Credential Manager, or
in the Keychain on a Mac, gives it only to a command that names it, and asks you first, in Autopilot too. Where the value turns up
in the output it is blacked out. A command that has it could still send it away: [what this can and cannot do](docs/tools/commands.md#secrets).

## Report a problem

For an ordinary fault, [open an issue](https://github.com/ivanzaida/simpleharness/issues/new/choose).
Give the commit, Windows version, steps using made-up data, and what you expected and saw.
Keep secrets, chat history, project files, private paths and raw logs out of the report.
For a possible security problem, follow [the private reporting instructions](SECURITY.md).

## Licences

simpleharness uses the [MIT licence](LICENSE). See [third-party licences](THIRD-PARTY-LICENCES.txt)
for the crates, fonts and symbols in the Windows build.

After a dependency change, use Python 3 from the checkout root to run `python scripts/licences.py` and review the
result. With the dependencies cached, `python scripts/dev.py check` checks the notices, formats the code and lints
the workspace. A new licence needs review before the generator will accept it.

# Plan

Based on [findings.md](findings.md). Rust for the core, command line and backend; React and TypeScript for the interface, confirmed on 25 December 2026.

## Layout

```
crates/multidock-core/   launch, isolation, accounts, sessions (Rust)
crates/multidock-cli/    the `multidock` command (Rust)
app/                     Tauri 2 backend (Rust) and React interface
agents/*.toml            one file per agent
docs/
```

## How it works

- **Agent files** hold the program name, folder variable, extra variables and arguments, variables to remove, sign-in command, and which systems were tested. Adding a typical agent means adding a file.
- **Accounts** are created when `multidock run` meets a new name, after asking. They live in the user's data folder, private to the current user, with one subfolder per agent. The Windows location for Claude desktop waits for a Windows test.
- **Launching** builds a list of arguments, never a shell string, and a cleaned environment. Terminals that only accept a command string are not supported.
- **Sign-in pages** of agents that follow the `BROWSER` variable open in a private window with a temporary profile, so a browser already signed in to one account can't sign in another. Without a suitable browser nothing opens, and the agent shows its link instead.
- **The app** opens command-line agents in the user's terminal, which runs the `multidock` command. Its first check happens in the app, so most problems show there. On macOS the built-in terminal only opens files, so the app writes one whose first line names `multidock` as its interpreter. No shell reads the arguments.
- **The account row** is drawn by `multidock` on Linux and macOS, which runs the agent in a terminal of its own, one row shorter, and moves its output down. It adjusts positions, sizes and mouse reports, and drops Ctrl+Z. Windows has only the window title.
- **Updates**: the app asks GitHub for the newest release when it opens and then once a day. It shows a notice with a link. It installs nothing by itself.
- **Packages** hold the app and the `multidock` command. An AppImage's files disappear when the app closes, so the app keeps a copy of the command in its data folder. Agents and terminals never get the AppImage's own variables.
- **Uninstalling** keeps account data. `multidock remove-data` deletes it after asking, and so does a tick box in the Windows uninstaller.
- **API keys** go in the system keychain and are handed to the agent as a variable at launch. Processes of the same user may be able to read it there.
- **Sessions** are recorded with process ID and start time, so `stop` never ends an unrelated process that reused the number.
- **Logins** are never opened. `doctor` asks the agent's own status command where it has one, and otherwise says unknown. A saved login can still have expired.

## Per-agent handling

| Agent | Extra handling |
|---|---|
| Claude Code | Private window for sign-in |
| Codex | Create the folder first, keep all logins in files, private window for sign-in on Linux |
| Grok | Keep the account folder private; warn that `~/.claude` and `~/.cursor` settings may be shared; private window for sign-in on Linux |
| Gemini | Always set `GEMINI_FORCE_FILE_STORAGE=true`; offer API-key and business sign-in only |
| Claude desktop | Start one at a time, guide sign-in one account at a time, and confirm the chosen folder is really used. If not, stop and say so |

## Stages

| Stage | Result | Proof |
|---|---|---|
| 2. Core and command line | `run`, `list`, `stop`, `doctor` in Profile mode | Unit tests, plus fake agents showing two accounts share no folder or variable. Real agents on Linux |
| 3. Interface | Account cards, add-account flow, sessions, tray, shortcuts, themes, keyboard use | Interface tests and screenshots on Linux |
| 4. Container mode | Docker and Podman for command-line agents | A session cannot read another account or an unmounted file. No fallback to Profile mode |
| 5. Installers | Packages for all three systems, GitHub Actions, README | Install, launch and uninstall on each system |

From stage 2, GitHub Actions runs the unit and fake-agent tests on all three systems, so path mistakes show early. Stage 5 comes before stage 4, as the owner chose on 25 December 2026. That proves our own code there, not the real agents.

## Risks

- **Claude desktop has no official support for several accounts that we found.** An update can break it, as 2.42304 did on Windows.
- **The Gemini fix uses a variable we did not find in the docs.** A test checks that Multidock always sets it. After a Gemini update, repeat the two-account check in the findings.
- **Profile mode does not protect files.** The interface will say so on every Profile account.

## Needed from the project owner

1. Approval of this plan, including how to handle Gemini.
2. During stage 2: two accounts of one agent, signed in by the owner on a Linux computer, to prove they survive a restart.
3. Before claiming support: a Mac and a Windows 11 computer to test on.
4. For stage 5: an Apple Developer account and a Windows signing certificate, if signed installers are wanted.

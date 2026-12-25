# Multidock

Run several accounts of your AI agents at the same time. An account is a name you choose, such as Work or Client A. Each account keeps its own logins, settings and sessions, and Multidock starts the agents you already have installed under the account you pick.

It works with Claude Code, Codex, Grok, Gemini and the Claude desktop app, and with [agents you add yourself](docs/agents.md).

> **Accounts separate logins, not files.** An agent runs as you, whichever account it uses, and can read the same files as you. This is not a sandbox. A container mode that also separates files is planned.

## Install

Download a file from the [newest release](https://github.com/cagecube/multidock/releases/latest).

| System | File | How |
|---|---|---|
| Debian, Ubuntu | `.deb` | `sudo apt install ./Multidock_*.deb` |
| Fedora | `.rpm` | `sudo dnf install ./Multidock-*.rpm` |
| Arch and other Linux | `.AppImage` | `chmod +x Multidock_*.AppImage`, then start it |
| macOS | `aarch64.dmg` for Apple silicon, `x64.dmg` for Intel | Open it and drag Multidock to Applications |
| Windows | `-setup.exe` | Start it. It needs no administrator |

The installers aren't signed yet, so your system warns about them:

- **macOS** refuses the first start. Go to *System Settings > Privacy & Security* and choose *Open Anyway*.
- **Windows** shows "Windows protected your PC". Choose *More info*, then *Run anyway*.

To check a download, compare it with `SHA256SUMS` from the same release: `sha256sum FILE` on Linux, `shasum -a 256 FILE` on macOS, or `Get-FileHash FILE` in PowerShell on Windows.

Multidock doesn't include any agent. Install the ones you use from their makers first.

## Use

Choose **Add account**, pick a name and the agents, and sign in to each one. After that, **Start** opens the agent under that account. Command-line agents open in your terminal, with the account's name in the title and, on Linux and macOS, in a colored row at the top. The tray icon starts any account without opening the window.

The same works in a terminal:

```
multidock run claude Work        start Claude Code as Work
multidock list                   show what is running
multidock stop work-claude-1     stop a session
multidock doctor                 check agents, accounts and this computer
```

The `.deb` and `.rpm` packages put `multidock` on your path. Elsewhere it is here:

| | |
|---|---|
| AppImage | `~/.local/share/multidock/bin/multidock`, once the app has been opened |
| macOS | `/Applications/Multidock.app/Contents/MacOS/multidock` |
| Windows | `%LOCALAPPDATA%\Multidock\multidock.exe` |

## Your data

- **Logins** stay with the agents. Multidock never reads, copies or sends them.
- **API keys** that you enter go into the system keychain.
- **Account data** is in `~/.local/share/multidock` on Linux (or `$XDG_DATA_HOME/multidock`), `~/Library/Application Support/multidock` on macOS and `%LOCALAPPDATA%\multidock-data` on Windows. Only your user can open it.
- **No telemetry.** The app asks GitHub for the newest version when it opens and once a day after that. You can turn this off in Settings.

## Uninstall

Uninstalling keeps your accounts. To delete them too, run `multidock remove-data` **before** you uninstall. It lists what will go and asks first. On Windows you can tick "Delete the application data" in the uninstaller instead.

## What was tested

The [findings](docs/findings.md) say what was tried and where. In short: real agents were used on Linux only. On macOS and Windows, automatic tests check Multidock itself and its installers, but no real agent was started there.

## Build it yourself

You need Rust 1.94, Node.js and [Tauri's system packages](https://v2.tauri.app/start/prerequisites/).

```
cd app
npm ci
npm run package
```

[The plan](docs/plan.md) explains how Multidock works, and [Making a release](docs/releasing.md) covers versions and signing.

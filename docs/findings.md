# Findings: how each agent separates accounts

Checked on 25 December 2026, before any app code was written.

**Tested** means run on a real install, on Ubuntu 24.04 x86_64 only. **Documented** means stated in the vendor's current docs. **Code** means read in the shipped program but not seen running. **Reported** means a third party says so. **Unverified** means nobody has confirmed it for this project. Nothing here was tested on macOS or Windows.

No real account was used. Sign-in tests used made-up API keys, so staying signed in to a real account after a restart is **unverified for every agent**.

## Summary

| Agent (version) | Separator | Linux | macOS | Windows | Can two logins clash? |
|---|---|---|---|---|---|
| Claude Code 2.1.358 | `CLAUDE_CONFIG_DIR` | Tested | Documented | Documented | No, according to the docs |
| Codex CLI 0.180.0 | `CODEX_HOME` | Tested | Documented | Documented | No |
| Grok CLI 1.0.116 | `GROK_HOME` | Tested | Documented | Documented | No, the login is a file |
| Gemini CLI 0.74.1 | `GEMINI_CLI_HOME` | Tested | Documented | Documented | **Yes, for a saved API key.** There is a fix |
| Claude desktop 20.3155.1 | `--user-data-dir` | Tested, signed out | Reported | Reported, broke once | Possible on first launch. See below |

## What changes the plan

1. **Google ended Gemini CLI sign-in for personal accounts on 18 June 2026.** This covers free, AI Pro and AI Ultra accounts. Gemini API keys and Code Assist Standard or Enterprise licences still work. [Google's announcement](https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/), [deprecation page](https://developers.google.com/gemini-code-assist/docs/deprecations/code-assist-individuals?hl=en)
2. **Google's replacement, Antigravity CLI, has no documented way to separate two logins.** It keeps them in the [system keyring](https://antigravity.google/docs/install/?tab=cli), and a third party [reports](https://agentsroom.dev/blog/multiple-accounts-antigravity-cli) one entry per computer. Not tested here.
3. **Two Gemini CLI accounts overwrite each other's saved API key by default.** `GEMINI_FORCE_FILE_STORAGE=true` fixed it in our test.
4. **Claude desktop on Windows ignored `--user-data-dir` in version 2.42304.** Later versions reportedly honour it again, so Multidock must check the result of each launch.

## Command-line agents

Method: two empty folders per agent, all eight processes started together with a cleaned environment and an empty home folder. Each agent wrote only to its own folder, and the home folder stayed empty.

### Claude Code

- Tested: `claude auth status` reported the right folder for each account. Settings and session files stayed separate.
- Documented: Linux and Windows keep the login in `.credentials.json` inside the config folder. macOS uses the Keychain, with [an entry tied to the config folder](https://code.claude.com/docs/en/authentication#credential-management). The docs recommend this variable for two accounts at once.
- Documented exception: `child-logs/`, from `claude remote-control`, [stays in `~/.claude`](https://code.claude.com/docs/en/claude-directory).
- Inherited variables such as `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` and `CLAUDE_CODE_OAUTH_TOKEN` rank above the saved login, so they must be removed.

### Codex CLI

- Tested: two accounts saved different made-up keys in their own `auth.json` (mode 0600), and a later process found each one.
- Tested with a real GNOME Keyring: with `cli_auth_credentials_store = "keyring"`, both keys were kept apart, and signing out of A left B signed in.
- Documented: logins [default to a file](https://developers.openai.com/codex/config-sample), but connector (MCP) logins default to `auto`, which can use the keyring. Whether two accounts clash there is unverified, so Multidock should set `mcp_oauth_credentials_store` to `file`.
- `CODEX_HOME` must already exist. Codex also warns if it is under `/tmp`.
- `CODEX_SQLITE_HOME`, `CODEX_API_KEY` and `CODEX_ACCESS_TOKEN` can override the account and must be removed.
- Container sign-in: `codex login --device-auth` ([beta](https://learn.chatgpt.com/docs/auth)).

### Grok CLI

- Tested: settings, logs and sessions stayed separate. Both accounts were signed out, so login separation was not exercised.
- Documented in the guide shipped with the CLI: the login is `auth.json` in the Grok folder, mode 0600. The guide lists no keychain option.
- Several other files are created readable by other users (mode 0644), so the account folder itself must be private.
- Grok can also read skills, rules and connectors from `~/.claude` and `~/.cursor`. Two Grok accounts would share those.
- The program contains a `GROK_AUTH_PATH` variable (code). We remove it as a precaution.
- Container sign-in: [`grok login --device-auth`](https://docs.x.ai/build/enterprise).

### Gemini CLI

- Tested: `GEMINI_CLI_HOME` works. The CLI creates a `.gemini` folder inside it.
- **Tested clash:** with GNOME Keyring running, we saved key A in account A and key B in account B, using the CLI's own storage code. Both accounts then read key B.
- **Tested fix:** with `GEMINI_FORCE_FILE_STORAGE=true`, each account kept its own key in its own folder. We found this variable in the code, not in the docs we checked, so a test must guard it.
- Code: connector logins use the same storage when encrypted storage is on. Google sign-in uses a file in the account folder unless `GEMINI_FORCE_ENCRYPTED_FILE_STORAGE=true`, so that variable must be removed.
- The same clash is likely on macOS and Windows, because the code is shared. Unverified there.

## Claude desktop app

### Linux

[Linux support is in beta](https://code.claude.com/docs/en/desktop-linux), for Ubuntu and Debian only.

- Tested: two copies ran at once with separate data folders, windows and locks. The default folder was not created.
- Tested: starting an account that is already running exits and leaves the first copy open.
- **Tested risk:** the app encrypts its saved login with a key named "Claude Safe Storage" in the keyring. When both accounts started for the first time at the same moment, two keys were created. With starts 10 seconds apart, there was one. Two keys could sign an account out later, though we did not see that happen. Multidock should start desktop accounts one at a time.
- `CLAUDE_CONFIG_DIR`: [documented](https://code.claude.com/docs/en/desktop#environment-variables-in-local-sessions) and present in the code. Its effect in the Code tab is unverified, because that needs a signed-in account.
- The test ran on a virtual display with Chromium's own sandbox off, which the test machine required. Multidock must not turn it off.

### Windows (nothing tested)

- The app is an MSIX package. Community launchers [find it with `Get-AppxPackage`](https://github.com/fredless/claude-windows-multiprofile), which survives updates.
- [Version 2.42304 ignored `--user-data-dir`](https://github.com/anthropics/claude-code/issues/103068). One launcher's [release note](https://github.com/thomasog/multi-claude/releases/tag/v0.1.5) says version 3.1623 and later honour it. The current Linux build contains code for keeping a chosen folder, which fits.
- **Where to keep data is unsettled.** The project brief says `%APPDATA%`, and community reports say Cowork needs it there. But Windows can redirect that folder into the package's private storage, and [removing the package can delete that storage](https://claude.com/docs/third-party/claude-desktop/data-storage). This must be tested before we choose.
- Cowork: [community reports](https://github.com/vodongha/claude-desktop-clone) say only one account can run it at a time. The issue above cites a fix in 2.26454, so this may be out of date.

### macOS (nothing tested)

- Reported: `open -n -a Claude --args --user-data-dir=<folder>` [runs a second copy](https://philippstracker.com/?p=391).

### Browser sign-in

Reported on [macOS](https://github.com/anthropics/claude-code/issues/98549): the browser returns to whichever copy started first, not the one signing in. The workaround is to quit the other copies first. On Linux the installed app registers one handler for `claude://` links, with no account folder in it, so expect the same problem. Multidock should guide sign-in one account at a time.

Command-line agents open sign-in in the default browser, which may already be signed in to another account. Multidock sets `BROWSER` to itself and opens their sign-in websites in a private window with a new, temporary browser profile. Private windows alone aren't enough, because all of a browser's private windows share one sign-in.

- Tested on Linux with a Chromium browser: Claude Code, Codex and Grok each opened their sign-in page this way, two Claude Code accounts at once. No sign-in was completed. Firefox, Snap and Flatpak browsers are untested.
- Codex and Grok use a library that follows `BROWSER` only on Linux, according to [its source](https://docs.rs/webbrowser/1.2.4/webbrowser/). On macOS and Windows they still open the default browser.
- Claude Code on macOS and Windows is unverified.
- Gemini's Google sign-in and the Claude desktop app are not covered.
- Safari can't be told to open a private window, so another installed browser is used.

## Containers

Tested with Docker 29.10.2 and a plain Alpine image, not with an agent inside:

- It ran as a non-root user with no capabilities, `no-new-privileges` on, and a 256 MB memory limit in force.
- It could read its own account folder. The other account's folder and the Docker socket did not exist inside it.

Podman, Docker Desktop, the CPU limit and agents running inside a container are unverified.

## Variables to remove from every session

Unless the account sets them itself. The files in `agents/` hold the working list, which uses wider patterns such as `ANTHROPIC_*`:

- Anthropic: `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_BASE_URL`, `ANTHROPIC_PROFILE`, `CLAUDE_CODE_OAUTH_TOKEN`, `CLAUDE_CODE_OAUTH_REFRESH_TOKEN`, `CLAUDE_CODE_USE_BEDROCK`, `CLAUDE_CODE_USE_VERTEX`, `CLAUDE_CODE_USE_FOUNDRY`, `CLAUDE_SECURESTORAGE_CONFIG_DIR`
- OpenAI: `OPENAI_API_KEY`, `CODEX_API_KEY`, `CODEX_ACCESS_TOKEN`, `CODEX_SQLITE_HOME`, `OPENAI_IDENTITY_TOKEN_FILE`, `OPENAI_FEDERATION_RULE_ID`
- xAI: `XAI_API_KEY`, `GROK_AUTH_PATH`, `GROK_AUTH_PROVIDER_COMMAND`, `GROK_OIDC_ISSUER`, `GROK_OIDC_CLIENT_ID`
- Google: `GEMINI_API_KEY`, `GOOGLE_API_KEY`, `GOOGLE_APPLICATION_CREDENTIALS`, `GOOGLE_GENAI_USE_VERTEXAI`, `GOOGLE_GENAI_USE_GCA`, `GOOGLE_GEMINI_BASE_URL`, `GEMINI_FORCE_ENCRYPTED_FILE_STORAGE`
- The folder variables of every agent, so that a session started inside another session cannot inherit its account.

## Stage 2 check on Linux

Run on the same Ubuntu computer, as an ordinary user. The first four used the `multidock` command:

- All five agents started under two accounts, each in its own folder.
- Codex kept a different made-up API key for each account, and separate later runs found them.
- Two Codex sessions ran at once in two terminals. `list` showed both and `stop` ended each one.
- Two Claude desktop accounts, launched at the same moment, opened 10 seconds apart and shared one encryption key. Chromium's sandbox stayed on.
- A made-up API key was saved, read and deleted in a real GNOME Keyring, by a test of the core library. No command saves keys yet.

## Stage 3 check on Linux

The real app ran in a virtual display with XTerm, as an ordinary user:

- Accounts were added with the keyboard alone. Two Claude Code sessions opened in their own terminals, titled "Work - Claude Code" and "Client A - Claude Code".
- The session list showed both, and stopping one left the other open.
- Claude desktop started and stopped from its account card.
- A second start of the app showed the window that was already open.

- A row with the account's name and color stayed above Claude Code, Codex and Grok in XTerm, also after resizing the window. After Claude Code closed or was stopped, the terminal worked as before.
- The row needs an agent that uses the full screen. Codex and Grok did so by themselves. Claude Code did so only with `CLAUDE_CODE_NO_FLICKER=1`, which Multidock sets while the row is shown. Its messages then scroll inside Claude Code and not in the terminal's own history. `multidock run --no-account-row` leaves out both.
- Claude Code's first setup, before the first sign-in, doesn't use the full screen. There the row is only the first line and can scroll away. The window title still names the account.
- An agent in full-screen mode below the row can't be suspended with Ctrl+Z, so Multidock ignores that key there. On Windows there is no row yet, only the window title.

Not tested: other terminals, the tray icon on a real desktop, and anything on macOS or Windows beyond building and the automated tests.

## Stage 5 check on Linux

The first packages were built on Ubuntu 24.04 and tried in virtual displays:

- The `.deb` installed, opened its window and uninstalled. Account data stayed.
- `multidock remove-data` deleted nothing without an answer, and everything with `--yes`.
- The AppImage opened on Ubuntu with X11, and on a current Arch Linux with Wayland (sway, drawing in software). A real graphics card is untested.
- From the AppImage, a stand-in for Claude Code opened in XTerm with the account row, without any of the AppImage's variables.

The workflow in `.github/workflows/release.yml` repeats the install, launch and uninstall test for every package. See [releasing.md](releasing.md).

## Claude desktop started from a terminal

Version 0.1.0 lost Claude desktop after about 10 seconds when Multidock itself had been opened from a terminal. This happened on Arch with Hyprland.

- Claude runs the user's shell to read its settings. An interactive shell asks for the terminal, and one in the background gets stopped, together with the app that started it.
- Multidock gave the app a process group of its own, but left it in the terminal's session. Once `multidock run` ended, the system sent the stopped group a hang-up signal, and Claude quit.
- Since 0.1.1, desktop agents, terminals and browsers start in a session of their own. A test repeats the failure with a stand-in for the agent.

## Claude desktop's sign-in under Hyprland

- **Tested:** with GNOME Keyring running and `XDG_CURRENT_DESKTOP=Hyprland`, Claude logs that encryption isn't available and that the "session will not persist". With `GNOME` it doesn't.
- With `--password-store=gnome-libsecret`, the warning is gone under Hyprland too. Multidock adds this on every Linux desktop except KDE, which has its own keyring.
- **Untested:** a real sign-in that survives a restart, and KDE.

## Still needs a person or another computer

1. Sign in to two real accounts of one agent, restart, and confirm both are still signed in.
2. Everything on macOS and Windows.
3. Two signed-in Claude desktop accounts, including Cowork and the Code tab.

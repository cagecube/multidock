# Adding an agent

In the app, choose Settings, then "Add an agent". That form writes a file like the one below.

Each agent is one file. Put yours in the `agents` folder inside Multidock's data folder, which `multidock doctor` shows. No code change is needed.

```toml
id = "my-agent"
name = "My agent"
kind = "terminal"            # or "desktop"
command = ["my-agent"]       # names to look for on PATH, or a full path
args = ["--quiet"]
api_key_env = ["MY_API_KEY"] # variables that can hold an API key
remove_env = ["MY_AGENT_*"]  # other inherited variables that could carry a login
sign_in_hosts = ["my-agent.example"] # sign-in websites to open in a private window

[env]
MY_AGENT_HOME = "{data}"     # {data} is this account's own folder
```

Two things keep accounts apart, and an agent needs both:

- **Its own folder.** Use `{data}` in an argument or variable that the agent really follows. Multidock warns you if `{data}` is missing, but can't tell whether the agent follows it.
- **No inherited login.** List every variable that can carry a login in `api_key_env` or `remove_env`. Multidock can't know which ones you left out. Listed variables are removed from every session, then the account's own key is added from the system keychain if it has one.

`sign_in_hosts` works only if the agent opens links with the program named in the `BROWSER` variable.

Never put a key in this file. Multidock refuses variables whose names look like secrets. Keys belong in the system keychain, separately for each account and agent: choose Edit on the account, type the key next to the agent and choose "Save key".

The files in this repository's `agents/` folder show the other settings. Each one is described in `crates/multidock-core/src/agent.rs`.

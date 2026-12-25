# Adding an agent

Each agent is one file. Put yours in the `agents` folder inside Multidock's data folder, which `multidock doctor` shows. No code change is needed.

```toml
id = "my-agent"
name = "My agent"
kind = "terminal"            # or "desktop"
command = ["my-agent"]       # names to look for on PATH, or a full path
args = ["--quiet"]
api_key_env = ["MY_API_KEY"] # variables that hold API keys, removed from every session

[env]
MY_AGENT_HOME = "{data}"     # {data} is this account's own folder
```

Use `{data}` in at least one argument or variable that the agent really follows. Without it, every account shares the same login, and Multidock warns you.

Never put a key in this file. Multidock refuses variables whose names look like secrets. Keys belong in the system keychain, and the interface for adding them comes in stage 3.

The files in this repository's `agents/` folder show the other settings. Each one is described in `crates/multidock-core/src/agent.rs`.

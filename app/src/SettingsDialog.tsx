import { useState } from "react";
import { type Agent, api, type Kind, type Settings, type System, type Theme } from "./api";
import { Dialog, Problem } from "./Dialog";
import { useTask } from "./useTask";

interface Props {
  system: System;
  agents: Agent[];
  onSettings: (settings: Settings) => void;
  onChange: () => Promise<void>;
  onClose: () => void;
}

export function SettingsDialog({ system, agents, onSettings, onChange, onClose }: Props) {
  const { settings } = system;
  const { busy, problem, run } = useTask();
  const save = (change: Partial<Settings>) =>
    run(async () => onSettings(await api.saveSettings({ ...settings, ...change })));
  const custom = agents.filter((agent) => agent.custom);
  return (
    <Dialog title="Settings" onClose={onClose}>
      <label className="field">
        Theme
        <select
          value={settings.theme}
          onChange={(event) => save({ theme: event.target.value as Theme })}
        >
          <option value="system">Same as the system</option>
          <option value="light">Light</option>
          <option value="dark">Dark</option>
        </select>
      </label>
      <label className="field">
        Terminal
        <select
          value={settings.terminal ?? ""}
          onChange={(event) => save({ terminal: event.target.value || null })}
        >
          <option value="">Choose for me</option>
          {system.terminals.map((terminal) => (
            <option key={terminal.id} value={terminal.id}>
              {terminal.name}
            </option>
          ))}
        </select>
        {system.terminals.length === 0 && (
          <small>No supported terminal was found, so command-line agents can't open.</small>
        )}
      </label>
      <label className="choice">
        <input
          type="checkbox"
          checked={settings.check_updates}
          onChange={(event) => save({ check_updates: event.target.checked })}
        />
        <span>
          Look for new versions
          <small>
            Asks GitHub when Multidock opens, then once a day. Nothing about you or your accounts is
            sent.
          </small>
        </span>
      </label>
      <Problem message={problem} />

      <section>
        <h3>Your own agents</h3>
        {custom.map((agent) => (
          <div key={agent.id} className="row">
            <span>{agent.name}</span>
            <button
              className="quiet"
              disabled={busy}
              onClick={() =>
                run(async () => {
                  await api.removeAgent(agent.id);
                  await onChange();
                })
              }
            >
              Remove {agent.name}
            </button>
          </div>
        ))}
        <details>
          <summary>Add an agent</summary>
          <CustomAgentForm onChange={onChange} />
        </details>
      </section>

      <section>
        <h3>About</h3>
        <dl>
          <dt>Version</dt>
          <dd>{system.version}</dd>
          <dt>Account data</dt>
          <dd>
            <code>{system.folder}</code>
          </dd>
          <dt>Sign-in pages</dt>
          <dd>
            {system.browser
              ? `Private window in ${system.browser}`
              : "No browser was found that can open a private window"}
          </dd>
        </dl>
        <UpdateCheck version={system.version} />
      </section>
    </Dialog>
  );
}

function UpdateCheck({ version }: { version: string }) {
  const [result, setResult] = useState("");
  const { busy, problem, run } = useTask();
  return (
    <>
      <div className="row">
        <span role="status">{result}</span>
        <button
          disabled={busy}
          onClick={() =>
            run(async () => {
              const found = await api.checkUpdate();
              setResult(
                found ? `Version ${found.version} is available.` : `${version} is the newest version.`,
              );
            })
          }
        >
          Check for updates
        </button>
      </div>
      <Problem message={problem} />
    </>
  );
}

const lines = (text: string) =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

function CustomAgentForm({ onChange }: { onChange: () => Promise<void> }) {
  const empty = { name: "", kind: "terminal" as Kind, command: "", args: "", env: "", keys: "" };
  const [form, setForm] = useState(empty);
  const { busy, problem, run } = useTask();
  const set = (change: Partial<typeof empty>) => setForm({ ...form, ...change });
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        run(async () => {
          const env = lines(form.env).map((line) => {
            const split = line.indexOf("=");
            if (split < 1) throw `"${line}" must look like NAME=value`;
            return [line.slice(0, split), line.slice(split + 1)];
          });
          await api.addAgent({
            name: form.name,
            kind: form.kind,
            command: form.command,
            args: lines(form.args),
            env: Object.fromEntries(env),
            api_key_env: lines(form.keys),
          });
          setForm(empty);
          await onChange();
        });
      }}
    >
      <label className="field">
        Name
        <input required value={form.name} onChange={(event) => set({ name: event.target.value })} />
      </label>
      <label className="field">
        Command
        <input
          required
          placeholder="my-agent, or a full path"
          value={form.command}
          onChange={(event) => set({ command: event.target.value })}
        />
      </label>
      <label className="field">
        Opens in
        <select value={form.kind} onChange={(event) => set({ kind: event.target.value as Kind })}>
          <option value="terminal">A terminal</option>
          <option value="desktop">Its own window</option>
        </select>
      </label>
      <label className="field">
        Arguments, one per line
        <textarea
          rows={2}
          value={form.args}
          onChange={(event) => set({ args: event.target.value })}
        />
      </label>
      <label className="field">
        Variables, one per line
        <textarea
          rows={2}
          placeholder="MY_AGENT_HOME={data}"
          value={form.env}
          onChange={(event) => set({ env: event.target.value })}
        />
        <small>
          <code>{"{data}"}</code> is the account's own folder. Without it in a variable or
          argument, all accounts share one login.
        </small>
      </label>
      <label className="field">
        API key variables, one per line
        <textarea
          rows={2}
          placeholder="MY_AGENT_API_KEY"
          value={form.keys}
          onChange={(event) => set({ keys: event.target.value })}
        />
        <small>Names only. You add the key itself to each account.</small>
      </label>
      <Problem message={problem} />
      <button disabled={busy}>Add agent</button>
    </form>
  );
}

import { useState } from "react";
import { type Account, type Agent, api } from "./api";
import { Problem } from "./Dialog";
import { useTask } from "./useTask";

interface Props {
  account: Account;
  agent: Agent;
  onChange: () => Promise<void>;
}

/** Saves or removes one agent's API key. A saved key is never shown again. */
export function KeyForm({ account, agent, onChange }: Props) {
  const [variable, setVariable] = useState(agent.apiKeyEnv[0]);
  const [value, setValue] = useState("");
  const { busy, problem, run } = useTask();
  const saved = account.keys.filter((key) => key.agent === agent.id);
  return (
    <form
      className="key-form"
      onSubmit={(event) => {
        event.preventDefault();
        run(async () => {
          await api.setKey(account.name, agent.id, variable, value);
          // Keeps what was typed since.
          setValue((current) => (current === value ? "" : current));
          await onChange();
        });
      }}
    >
      {saved.map((key) => (
        <p key={key.variable} className="saved-key">
          <span>
            <code>{key.variable}</code> is saved in the system keychain.
          </span>
          <button
            type="button"
            className="quiet"
            disabled={busy}
            onClick={() =>
              run(async () => {
                await api.removeKey(account.name, key);
                await onChange();
              })
            }
          >
            Remove key
          </button>
        </p>
      ))}
      <div className="inline">
        {agent.apiKeyEnv.length > 1 && (
          <select
            aria-label={`${agent.name} key type`}
            value={variable}
            onChange={(event) => setVariable(event.target.value)}
          >
            {agent.apiKeyEnv.map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        )}
        <input
          type="password"
          autoComplete="off"
          aria-label={`${agent.name} API key`}
          placeholder={variable}
          value={value}
          onChange={(event) => setValue(event.target.value)}
        />
        <button disabled={busy || !value.trim()}>Save key</button>
      </div>
      <Problem message={problem} />
    </form>
  );
}

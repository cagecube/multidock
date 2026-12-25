import { useState } from "react";
import { AgentField, ColorField } from "./AccountFields";
import { type Account, type Agent, api, type Removal, type System } from "./api";
import { Dialog, Problem } from "./Dialog";
import { KeyForm } from "./KeyForm";
import { useTask } from "./useTask";

interface Props {
  account: Account;
  agents: Agent[];
  system: System;
  onChange: () => Promise<void>;
  onClose: () => void;
}

export function EditAccount({ account, agents, system, onChange, onClose }: Props) {
  const [color, setColor] = useState(account.color);
  const [chosen, setChosen] = useState(account.agents);
  const [shortcut, setShortcut] = useState<string | null>(null);
  const [removal, setRemoval] = useState<Removal | null>(null);
  const { busy, problem, run } = useTask();
  const used = agents.filter((agent) => account.agents.includes(agent.id));

  if (removal) {
    return (
      <Dialog key="delete" title={`Delete ${account.name}?`} onClose={onClose}>
        <p>This permanently removes:</p>
        <ul>
          <li>
            The folder <code>{removal.folder}</code>, with every login, setting and session in it
          </li>
          {removal.agents.length > 0 && (
            <li>
              Saved data for{" "}
              {removal.agents
                .map((id) => agents.find((agent) => agent.id === id)?.name ?? id)
                .join(", ")}
            </li>
          )}
          {removal.keys.map((key) => (
            <li key={key.agent + key.variable}>
              The API key <code>{key.variable}</code> in the system keychain
            </li>
          ))}
        </ul>
        <p>Your project folders stay.</p>
        <Problem message={problem} />
        <footer>
          <button data-first onClick={() => setRemoval(null)}>
            Keep account
          </button>
          <button
            className="danger"
            disabled={busy}
            onClick={() =>
              run(async () => {
                await api.deleteAccount(account.name, removal);
                onClose();
                await onChange();
              })
            }
          >
            Delete account
          </button>
        </footer>
      </Dialog>
    );
  }

  return (
    <Dialog title={`Edit ${account.name}`} onClose={onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          run(async () => {
            await api.editAccount(account.name, color, chosen);
            await onChange();
            onClose();
          });
        }}
      >
        <ColorField colors={system.colors} value={color} onChange={setColor} />
        <AgentField agents={agents} value={chosen} onChange={setChosen} />
        <footer>
          <button className="primary" disabled={busy}>
            Save changes
          </button>
        </footer>
      </form>
      <Problem message={problem} />

      {used.some((agent) => agent.apiKeyEnv.length > 0) && (
        <section>
          <h3>API keys</h3>
          {used
            .filter((agent) => agent.apiKeyEnv.length > 0)
            .map((agent) => (
              <div key={agent.id}>
                <h4>{agent.name}</h4>
                <KeyForm account={account} agent={agent} onChange={onChange} />
              </div>
            ))}
        </section>
      )}

      {used.length > 0 && (
        <section>
          <h3>Shortcuts</h3>
          <p>A shortcut starts one agent under this account, in its current project folder.</p>
          <div className="wrap">
            {used.map((agent) => (
              <button
                key={agent.id}
                disabled={busy}
                onClick={() =>
                  run(async () => setShortcut(await api.createShortcut(agent.id, account.name)))
                }
              >
                Create {agent.name} shortcut
              </button>
            ))}
          </div>
          <p role="status">
            {shortcut && (
              <>
                Created <code>{shortcut}</code>
              </>
            )}
          </p>
        </section>
      )}

      <section>
        <h3>Delete account</h3>
        <button
          className="danger"
          disabled={busy}
          onClick={() => run(async () => setRemoval(await api.removal(account.name)))}
        >
          Delete {account.name}…
        </button>
      </section>
    </Dialog>
  );
}

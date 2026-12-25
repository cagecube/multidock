import { useState } from "react";
import { AgentField, ColorField } from "./AccountFields";
import { api, type Overview, type System } from "./api";
import { Dialog, Problem } from "./Dialog";
import { KeyForm } from "./KeyForm";
import { useTask } from "./useTask";

interface Props {
  overview: Overview;
  system: System;
  onChange: () => Promise<void>;
  onClose: () => void;
}

export function AddAccount({ overview, system, onChange, onClose }: Props) {
  const [name, setName] = useState("");
  const [color, setColor] = useState(
    system.colors[overview.accounts.length % system.colors.length],
  );
  const [agents, setAgents] = useState(() =>
    overview.agents
      .filter((agent) => agent.kind === "terminal" && !agent.problem)
      .map((agent) => agent.id),
  );
  const [created, setCreated] = useState<string | null>(null);
  const { busy, problem, run } = useTask();

  const account = overview.accounts.find((known) => known.name === created);
  const isRunning = (agent: string) =>
    overview.sessions.some((one) => one.account === created && one.agent === agent);
  if (created !== null) {
    return (
      <Dialog key="sign-in" title={`Sign in to ${created}`} onClose={onClose}>
        <p>
          Each agent signs in by itself. Multidock never sees the login.
          {system.browser &&
            ` Sign-in pages open in a private ${system.browser} window, where the agent allows it.`}
        </p>
        {account && (
          <ul className="sign-in">
            {overview.agents
              .filter((agent) => account.agents.includes(agent.id) && !agent.problem)
              .map((agent) => (
                <li key={agent.id}>
                  <div className="row">
                    <strong>{agent.name}</strong>
                    <button
                      disabled={busy || isRunning(agent.id)}
                      onClick={() =>
                        run(async () => {
                          await api.start(agent.id, account.name, agent.canSignIn);
                          await onChange();
                        })
                      }
                    >
                      {agent.canSignIn ? "Sign in" : "Open"}
                    </button>
                  </div>
                  {agent.apiKeyEnv.length > 0 && (
                    <details>
                      <summary>Use an API key instead</summary>
                      <KeyForm account={account} agent={agent} onChange={onChange} />
                    </details>
                  )}
                </li>
              ))}
          </ul>
        )}
        <Problem message={problem} />
        <footer>
          <button className="primary" onClick={onClose}>
            Done
          </button>
        </footer>
      </Dialog>
    );
  }

  return (
    <Dialog title="Add account" onClose={onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          run(async () => {
            await api.createAccount(name.trim(), color, "profile", agents);
            await onChange();
            setCreated(name.trim());
          });
        }}
      >
        <label className="field">
          Name
          <input
            data-first
            required
            maxLength={40}
            placeholder="Work"
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <ColorField colors={system.colors} value={color} onChange={setColor} />
        <fieldset>
          <legend>Isolation</legend>
          <label className="choice">
            <input type="radio" name="isolation" defaultChecked />
            <span>
              Profile
              <small>
                Separate login, settings and sessions. Agents run as you and can read the same
                files.
              </small>
            </span>
          </label>
          <label className="choice">
            <input type="radio" name="isolation" disabled />
            <span>
              Container
              <small>
                Also isolates files. Not available yet: this version of Multidock can't run
                containers.
              </small>
            </span>
          </label>
        </fieldset>
        <AgentField agents={overview.agents} value={agents} onChange={setAgents} />
        <Problem message={problem} />
        <footer>
          <button type="button" onClick={onClose}>
            Cancel
          </button>
          <button className="primary" disabled={busy || !name.trim()}>
            Create account
          </button>
        </footer>
      </form>
    </Dialog>
  );
}

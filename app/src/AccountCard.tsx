import { open } from "@tauri-apps/plugin-dialog";
import { type Account, type Agent, api, type Session } from "./api";
import { Problem } from "./Dialog";
import { useTask } from "./useTask";

interface Props {
  account: Account;
  agents: Agent[];
  sessions: Session[];
  /** Signed in or not by agent. Missing while unknown. */
  logins: Record<string, boolean | null>;
  onChange: () => Promise<void>;
  onEdit: () => void;
}

export function AccountCard({ account, agents, sessions, logins, onChange, onEdit }: Props) {
  const project = useTask();
  const used = agents.filter((agent) => account.agents.includes(agent.id));
  return (
    <li className="card" style={{ "--account": account.color } as React.CSSProperties}>
      <header>
        <span className="mark" aria-hidden="true">
          {account.name[0].toUpperCase()}
        </span>
        <div>
          <h2>{account.name}</h2>
          <p className="isolation">
            {account.isolation === "profile"
              ? "Profile: separate logins, shared files"
              : "Container"}
          </p>
        </div>
        <button className="quiet" onClick={onEdit} aria-label={`Edit ${account.name}`}>
          Edit
        </button>
      </header>
      <div className="project">
        <span title={account.project}>
          <bdi>{account.project}</bdi>
        </span>
        <button
          className="quiet"
          disabled={project.busy}
          aria-label={`Change project folder for ${account.name}`}
          onClick={() =>
            project.run(async () => {
              const folder = await open({ directory: true, defaultPath: account.project });
              if (folder) await api.setProject(account.name, folder);
              await onChange();
            })
          }
        >
          Change
        </button>
      </div>
      <Problem message={project.problem} />
      {used.length === 0 && (
        <p className="empty">No agents yet. Choose Edit to add one.</p>
      )}
      <ul>
        {used.map((agent) => (
          <AgentRow
            key={agent.id}
            account={account}
            agent={agent}
            sessions={sessions.filter((session) => session.agent === agent.id)}
            login={logins[agent.id]}
            onChange={onChange}
          />
        ))}
      </ul>
    </li>
  );
}

interface RowProps {
  account: Account;
  agent: Agent;
  sessions: Session[];
  login: boolean | null | undefined;
  onChange: () => Promise<void>;
}

function AgentRow({ account, agent, sessions, login, onChange }: RowProps) {
  const { busy, problem, run } = useTask();
  const hasKey = account.keys.some((key) => key.agent === agent.id);
  const signedOut = login === false && !hasKey;
  const running = sessions.length > 0;
  const label = `${agent.name} for ${account.name}`;

  let status = "Ready";
  if (agent.problem) status = agent.problem;
  else if (busy) status = "Working…";
  else if (sessions.length > 1) status = `${sessions.length} running`;
  else if (running) status = "Running";
  else if (signedOut) status = "Not signed in";

  const start = (signIn: boolean) =>
    run(async () => {
      await api.start(agent.id, account.name, signIn);
      await onChange();
    });

  return (
    <li className="agent">
      <div className="agent-text">
        <strong>{agent.name}</strong>
        <span className={running ? "status running" : "status"}>{status}</span>
        {!agent.problem && !agent.tested && (
          <span className="status">Not tested on this system</span>
        )}
      </div>
      {!agent.problem && (
        <div className="actions">
          {running && (
            <button
              disabled={busy}
              aria-label={`Stop ${label}`}
              onClick={() =>
                run(async () => {
                  await Promise.all(sessions.map((session) => api.stop(session.id)));
                  await onChange();
                })
              }
            >
              Stop
            </button>
          )}
          {signedOut && agent.canSignIn && !running && (
            <button
              className="primary"
              disabled={busy}
              aria-label={`Sign in to ${label}`}
              onClick={() => start(true)}
            >
              Sign in
            </button>
          )}
          {!(running && agent.kind === "desktop") && (
            <button
              className={running || (signedOut && agent.canSignIn) ? "" : "primary"}
              disabled={busy}
              aria-label={`Start ${label}`}
              onClick={() => start(false)}
            >
              Start
            </button>
          )}
        </div>
      )}
      <Problem message={problem} />
    </li>
  );
}

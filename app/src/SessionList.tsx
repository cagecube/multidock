import { type Agent, api, type Session } from "./api";
import { Problem } from "./Dialog";
import { useTask } from "./useTask";

interface Props {
  sessions: Session[];
  agents: Agent[];
  onChange: () => Promise<void>;
}

export function duration(seconds: number) {
  const minutes = Math.floor(seconds / 60);
  if (minutes === 0) return `${seconds}s`;
  if (minutes < 60) return `${minutes}m`;
  return `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}

export function SessionList({ sessions, agents, onChange }: Props) {
  const { busy, problem, run } = useTask();
  return (
    <section className="sessions" aria-labelledby="sessions-title">
      <h2 id="sessions-title">Sessions</h2>
      <Problem message={problem} />
      {sessions.length === 0 ? (
        <p className="empty">Nothing is running. Start an agent from an account above.</p>
      ) : (
        <div className="table">
          <table>
            <thead>
              <tr>
                <th>Account</th>
                <th>Agent</th>
                <th>Project folder</th>
                <th>Running for</th>
                <th>
                  <span className="hidden">Action</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {sessions.map((session) => (
                <tr key={session.id}>
                  <td>{session.account}</td>
                  <td>{agents.find((agent) => agent.id === session.agent)?.name ?? session.agent}</td>
                  <td className="path">{session.project}</td>
                  <td>{duration(session.seconds)}</td>
                  <td>
                    <button
                      disabled={busy}
                      aria-label={`Stop session ${session.id}`}
                      onClick={() =>
                        run(async () => {
                          await api.stop(session.id);
                          await onChange();
                        })
                      }
                    >
                      Stop
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

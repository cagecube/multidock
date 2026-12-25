import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { AccountCard } from "./AccountCard";
import { AddAccount } from "./AddAccount";
import { api, type Overview, type System, type Theme } from "./api";
import { Problem } from "./Dialog";
import { EditAccount } from "./EditAccount";
import { SessionList } from "./SessionList";
import { SettingsDialog } from "./SettingsDialog";

const REFRESH_MS = 2000;
const UPDATE_CHECK_MS = 24 * 60 * 60 * 1000;

type Open = { dialog: "add" | "settings" } | { dialog: "edit"; account: string } | null;
/** Signed in or not, by account and then agent. `null` when an agent can't say. */
type Logins = Record<string, Record<string, boolean | null>>;

export function App() {
  const [overview, setOverview] = useState<Overview | null>(null);
  const [system, setSystem] = useState<System | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [systemProblem, setSystemProblem] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [open, setOpen] = useState<Open>(null);
  const [update, setUpdate] = useState<string | null>(null);
  const logins = useLogins(overview);
  useTheme(system?.settings.theme ?? "system");

  const refresh = useCallback(async () => {
    try {
      setOverview(await api.overview());
      setProblem(null);
    } catch (error) {
      setProblem(String(error));
    }
  }, []);

  useEffect(() => {
    api.system().then(setSystem, (error) => setSystemProblem(String(error)));
    refresh();
    const timer = setInterval(() => {
      if (!document.hidden) refresh();
    }, REFRESH_MS);
    const failed = listen<string>("failed", (event) => setFailure(event.payload));
    return () => {
      clearInterval(timer);
      failed.then((stop) => stop());
    };
  }, [refresh]);

  const checkUpdates = system?.settings.check_updates ?? false;
  useEffect(() => {
    if (!checkUpdates) return;
    let current = true;
    // Being offline is no reason for a message. Settings has a button that shows one.
    const check = () =>
      api.checkUpdate().then(
        (found) => current && setUpdate(found?.version ?? null),
        () => {},
      );
    check();
    const timer = setInterval(check, UPDATE_CHECK_MS);
    return () => {
      current = false;
      clearInterval(timer);
    };
  }, [checkUpdates]);

  const ready = overview !== null && system !== null;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!ready || open || !(event.ctrlKey || event.metaKey)) return;
      if (event.key === "n") setOpen({ dialog: "add" });
      else if (event.key === ",") setOpen({ dialog: "settings" });
      else return;
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [ready, open]);

  const close = () => setOpen(null);
  const editing =
    open?.dialog === "edit"
      ? overview?.accounts.find((account) => account.name === open.account)
      : undefined;

  return (
    <>
      <header className="bar">
        <h1>Multidock</h1>
        <button
          disabled={!ready}
          aria-keyshortcuts="Control+,"
          title="Ctrl+,"
          onClick={() => setOpen({ dialog: "settings" })}
        >
          Settings
        </button>
        <button
          className="primary"
          disabled={!ready}
          aria-keyshortcuts="Control+N"
          title="Ctrl+N"
          onClick={() => setOpen({ dialog: "add" })}
        >
          Add account
        </button>
      </header>
      <main>
        <Problem message={systemProblem ?? problem} />
        {failure && (
          <div className="problem row" role="alert">
            <span>{failure}</span>
            <button onClick={() => setFailure(null)}>Dismiss</button>
          </div>
        )}
        {update && system && (
          <div className="notice row" role="status">
            <span>
              Multidock {update} is available. You have {system.version}.
            </span>
            <span className="actions">
              <button onClick={() => setUpdate(null)}>Not now</button>
              <button
                className="primary"
                onClick={() => api.openUpdatePage().catch((error) => setFailure(String(error)))}
              >
                Get the update
              </button>
            </span>
          </div>
        )}
        {ready && overview.accounts.length === 0 && (
          <div className="welcome">
            <h2>Add your first account</h2>
            <p>
              An account is a name such as Work or Personal. Each one keeps its own logins,
              settings and sessions, so you can run them side by side.
            </p>
            <button className="primary" onClick={() => setOpen({ dialog: "add" })}>
              Add an account
            </button>
          </div>
        )}
        {ready && overview.accounts.length > 0 && (
          <>
            <ul className="cards" aria-label="Accounts">
              {overview.accounts.map((account) => (
                <AccountCard
                  key={account.name}
                  account={account}
                  agents={overview.agents}
                  sessions={overview.sessions.filter((one) => one.account === account.name)}
                  logins={logins[account.name] ?? {}}
                  onChange={refresh}
                  onEdit={() => setOpen({ dialog: "edit", account: account.name })}
                />
              ))}
            </ul>
            <SessionList
              sessions={overview.sessions}
              agents={overview.agents}
              onChange={refresh}
            />
          </>
        )}
      </main>
      {ready && open?.dialog === "add" && (
        <AddAccount overview={overview} system={system} onChange={refresh} onClose={close} />
      )}
      {ready && open?.dialog === "settings" && (
        <SettingsDialog
          system={system}
          agents={overview.agents}
          onSettings={(settings) => setSystem({ ...system, settings })}
          onChange={refresh}
          onClose={close}
        />
      )}
      {ready && editing && (
        <EditAccount
          account={editing}
          agents={overview.agents}
          system={system}
          onChange={refresh}
          onClose={close}
        />
      )}
    </>
  );
}

/**
 * Asks each agent whether it has a login: once when it appears, and again when
 * the window gets focus or a session ends, until the answer is yes.
 */
function useLogins(overview: Overview | null) {
  const [logins, setLogins] = useState<Logins>({});
  const [round, setRound] = useState(0);
  const known = useRef<Logins>({});
  const last = useRef(Promise.resolve());

  useEffect(() => {
    const again = () => setRound((count) => count + 1);
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, []);

  const pairs = (overview?.accounts ?? []).flatMap((account) =>
    account.agents
      .filter((id) => overview!.agents.some((agent) => agent.id === id && !agent.problem))
      .map((agent) => [account.name, agent] as const),
  );
  const wanted = JSON.stringify(pairs);
  const running = overview?.sessions.length ?? 0;

  useEffect(() => {
    let current = true;
    const ask = async () => {
      const present: [string, string][] = JSON.parse(wanted);
      // Forgets deleted accounts, so a new one with the same name starts fresh.
      known.current = Object.fromEntries(
        Object.entries(known.current).filter(([name]) => present.some(([one]) => one === name)),
      );
      setLogins(known.current);
      for (const [account, agent] of present) {
        if (!current) return;
        if (known.current[account]?.[agent] === true) continue;
        const answer = await api.loginStatus(agent, account).catch(() => null);
        known.current = {
          ...known.current,
          [account]: { ...known.current[account], [agent]: answer },
        };
        setLogins(known.current);
      }
    };
    // One question at a time, because each one starts the agent.
    last.current = last.current.then(ask);
    return () => {
      current = false;
    };
  }, [wanted, round, running]);
  return logins;
}

function useTheme(theme: Theme) {
  useEffect(() => {
    const dark = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const isDark = theme === "dark" || (theme === "system" && dark.matches);
      document.documentElement.dataset.theme = isDark ? "dark" : "light";
    };
    apply();
    dark.addEventListener("change", apply);
    return () => dark.removeEventListener("change", apply);
  }, [theme]);
}

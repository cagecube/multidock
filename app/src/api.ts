import { invoke } from "@tauri-apps/api/core";

export type Theme = "system" | "light" | "dark";
export type Isolation = "profile" | "container";
export type Kind = "terminal" | "desktop";

export interface KeyRef {
  agent: string;
  variable: string;
}

export interface Account {
  name: string;
  color: string;
  isolation: Isolation;
  agents: string[];
  keys: KeyRef[];
  project: string;
}

export interface Agent {
  id: string;
  name: string;
  kind: Kind;
  problem: string | null;
  tested: boolean;
  separatesAccounts: boolean;
  canSignIn: boolean;
  custom: boolean;
  note: string | null;
  apiKeyEnv: string[];
}

export interface Session {
  id: string;
  account: string;
  agent: string;
  project: string;
  seconds: number;
}

export interface Overview {
  accounts: Account[];
  agents: Agent[];
  sessions: Session[];
}

export interface Settings {
  theme: Theme;
  terminal: string | null;
  check_updates: boolean;
}

export interface System {
  version: string;
  folder: string;
  colors: string[];
  browser: string | null;
  terminals: { id: string; name: string }[];
  settings: Settings;
}

export interface Removal {
  folder: string;
  agents: string[];
  keys: KeyRef[];
}

export interface CustomAgent {
  name: string;
  kind: Kind;
  command: string;
  args: string[];
  env: Record<string, string>;
  api_key_env: string[];
}

/** Every call rejects with a message that can be shown as it is. */
export const api = {
  overview: () => invoke<Overview>("overview"),
  system: () => invoke<System>("system"),
  saveSettings: (settings: Settings) =>
    invoke<Settings>("save_settings", {
      theme: settings.theme,
      terminal: settings.terminal,
      checkUpdates: settings.check_updates,
    }),
  checkUpdate: () => invoke<{ version: string } | null>("check_update"),
  openUpdatePage: () => invoke<void>("open_update_page"),
  createAccount: (name: string, color: string, isolation: Isolation, agents: string[]) =>
    invoke<void>("create_account", { name, color, isolation, agents }),
  editAccount: (name: string, color: string, agents: string[]) =>
    invoke<void>("edit_account", { name, color, agents }),
  removal: (name: string) => invoke<Removal>("removal", { name }),
  deleteAccount: (name: string, confirmed: Removal) =>
    invoke<void>("delete_account", { name, confirmed }),
  setProject: (name: string, project: string) => invoke<void>("set_project", { name, project }),
  start: (agent: string, account: string, signIn = false) =>
    invoke<void>("start", { agent, account, signIn }),
  stop: (session: string) => invoke<void>("stop", { session }),
  loginStatus: (agent: string, account: string) =>
    invoke<boolean | null>("login_status", { agent, account }),
  setKey: (account: string, agent: string, variable: string, value: string) =>
    invoke<void>("set_key", { account, agent, variable, value }),
  removeKey: (account: string, key: KeyRef) => invoke<void>("remove_key", { account, key }),
  createShortcut: (agent: string, account: string) =>
    invoke<string>("create_shortcut", { agent, account }),
  addAgent: (agent: CustomAgent) => invoke<string>("add_agent", { agent }),
  removeAgent: (id: string) => invoke<void>("remove_agent", { id }),
};

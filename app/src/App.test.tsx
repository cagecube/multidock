import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test } from "vitest";
import { App } from "./App";
import type { Account, Agent, Overview, System } from "./api";

type Args = Record<string, unknown>;
let overview: Overview;
let replies: Record<string, (args: Args) => unknown>;
let calls: [string, Args][];

const agent = (id: string, name: string, extra: Partial<Agent> = {}): Agent => ({
  id,
  name,
  kind: "terminal",
  problem: null,
  tested: true,
  separatesAccounts: true,
  canSignIn: true,
  custom: false,
  note: null,
  apiKeyEnv: [`${id.toUpperCase()}_API_KEY`],
  ...extra,
});

const account = (name: string, agents: string[]): Account => ({
  name,
  color: "#2563eb",
  isolation: "profile",
  agents,
  keys: [],
  project: "/home/me/code",
});

const system: System = {
  version: "0.1.0",
  folder: "/data/multidock",
  colors: ["#2563eb", "#16a34a"],
  browser: "Chromium",
  terminals: [{ id: "kitty", name: "kitty" }],
  settings: { theme: "system", terminal: null, check_updates: true },
};

beforeEach(() => {
  clearMocks();
  calls = [];
  overview = {
    accounts: [account("Work", ["claude", "gone"]), account("Personal", ["claude"])],
    agents: [
      agent("claude", "Claude Code"),
      agent("gone", "Gone", { problem: "Gone isn't installed, or isn't on your PATH." }),
    ],
    sessions: [],
  };
  replies = {
    overview: () => structuredClone(overview),
    system: () => system,
    login_status: ({ account }) => account === "Work",
    check_update: () => null,
    save_settings: ({ theme, terminal, checkUpdates }) => ({
      theme,
      terminal,
      check_updates: checkUpdates,
    }),
  };
  mockIPC(
    (command, args) => {
      if (!["overview", "system", "login_status", "check_update"].includes(command)) {
        calls.push([command, args as Args]);
      }
      return replies[command]?.(args as Args) ?? null;
    },
    { shouldMockEvents: true },
  );
});

test("starts an agent under the chosen account", async () => {
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Start Claude Code for Work" }));
  expect(calls).toEqual([["start", { agent: "claude", account: "Work", signIn: false }]]);
});

test("offers sign-in only where there is no login", async () => {
  render(<App />);
  await userEvent.click(
    await screen.findByRole("button", { name: "Sign in to Claude Code for Personal" }),
  );
  expect(calls).toEqual([["start", { agent: "claude", account: "Personal", signIn: true }]]);
  expect(screen.queryByRole("button", { name: "Sign in to Claude Code for Work" })).toBeNull();
});

test("explains a missing agent and a failed start", async () => {
  replies.start = () => {
    throw "No supported terminal was found.";
  };
  render(<App />);
  expect(await screen.findByText(/Gone isn't installed/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Start Gone for Work" })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Start Claude Code for Work" }));
  expect((await screen.findByRole("alert")).textContent).toBe("No supported terminal was found.");
});

test("lists sessions and stops the chosen one", async () => {
  overview.sessions = [
    { id: "work-claude-1", account: "Work", agent: "claude", project: "/a", seconds: 3900 },
    { id: "work-claude-2", account: "Work", agent: "claude", project: "/b", seconds: 5 },
  ];
  render(<App />);
  const table = await screen.findByRole("table");
  expect(within(table).getByText("1h 5m")).toBeTruthy();
  expect(screen.getByText("2 running")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Stop session work-claude-2" }));
  expect(calls).toEqual([["stop", { session: "work-claude-2" }]]);
});

test("adds an account with the keyboard, then offers sign-in", async () => {
  replies.create_account = ({ name, agents }) => {
    overview.accounts.push(account(name as string, agents as string[]));
  };
  render(<App />);
  await screen.findByRole("button", { name: "Edit Work" });
  await userEvent.keyboard("{Control>}n{/Control}");
  await userEvent.type(await screen.findByRole("textbox", { name: "Name" }), "Client A{Enter}");
  expect(calls[0]).toEqual([
    "create_account",
    { name: "Client A", color: "#2563eb", isolation: "profile", agents: ["claude"] },
  ]);
  const dialog = await screen.findByRole("dialog", { name: "Sign in to Client A" });
  await userEvent.click(within(dialog).getByRole("button", { name: "Sign in" }));
  expect(calls[1]).toEqual(["start", { agent: "claude", account: "Client A", signIn: true }]);
});

test("container mode can't be chosen and says why", async () => {
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Add account" }));
  const container = screen.getByRole("radio", { name: /Container.*Not available yet/ });
  expect((container as HTMLInputElement).disabled).toBe(true);
});

test("deletes only after showing what goes, and sends back that exact list", async () => {
  const removal = {
    folder: "/data/multidock/accounts/work",
    agents: ["claude"],
    keys: [{ agent: "claude", variable: "CLAUDE_API_KEY" }],
  };
  replies.removal = () => removal;
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Edit Work" }));
  await userEvent.click(screen.getByRole("button", { name: "Delete Work…" }));
  const dialog = await screen.findByRole("dialog", { name: "Delete Work?" });
  expect(within(dialog).getByText(removal.folder)).toBeTruthy();
  expect(within(dialog).getByText("CLAUDE_API_KEY")).toBeTruthy();
  expect(calls.map(([command]) => command)).toEqual(["removal"]);
  await userEvent.click(within(dialog).getByRole("button", { name: "Delete account" }));
  expect(calls[1]).toEqual(["delete_account", { name: "Work", confirmed: removal }]);
});

test("saves an API key and clears it from the window", async () => {
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Edit Work" }));
  const field = screen.getByLabelText("Claude Code API key") as HTMLInputElement;
  expect(field.type).toBe("password");
  await userEvent.type(field, "made-up{Enter}");
  expect(calls[0]).toEqual([
    "set_key",
    { account: "Work", agent: "claude", variable: "CLAUDE_API_KEY", value: "made-up" },
  ]);
  await waitFor(() => expect(field.value).toBe(""));
});

test("applies the chosen theme", async () => {
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Settings" }));
  await userEvent.selectOptions(screen.getByLabelText("Theme"), "dark");
  await waitFor(() => expect(document.documentElement.dataset.theme).toBe("dark"));
});

test("tells when a new version is out, and only opens its page when asked", async () => {
  replies.check_update = () => ({ version: "0.2.0" });
  render(<App />);
  expect(await screen.findByText(/Multidock 0.2.0 is available. You have 0.1.0./)).toBeTruthy();
  expect(calls).toEqual([]);
  await userEvent.click(screen.getByRole("button", { name: "Get the update" }));
  expect(calls).toEqual([["open_update_page", {}]]);
});

test("never asks for updates when that is turned off", async () => {
  let asked = 0;
  replies.check_update = () => void asked++;
  replies.system = () => ({ ...system, settings: { ...system.settings, check_updates: false } });
  render(<App />);
  await screen.findByRole("button", { name: "Start Claude Code for Work" });
  expect(asked).toBe(0);
});

// Builds installers that hold the app and the `multidock` command.
// Extra arguments go to `tauri build`, such as `--bundles deb`.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const root = join(import.meta.dirname, "../..");
const run = (program, args, cwd) => execFileSync(program, args, { cwd, stdio: "inherit" });

const version = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
const target = version.match(/^host: (.+)$/m)[1];
const suffix = process.platform === "win32" ? ".exe" : "";

run("cargo", ["build", "--release", "--locked", "-p", "multidock-cli"], root);
const binaries = join(root, "app/src-tauri/binaries");
mkdirSync(binaries, { recursive: true });
copyFileSync(
  join(root, `target/release/multidock${suffix}`),
  join(binaries, `multidock-${target}${suffix}`),
);

// Only here, because every other build would need the file above to exist too.
const config = { bundle: { externalBin: ["binaries/multidock"] } };
if (process.env.WINDOWS_SIGN_COMMAND) {
  config.bundle.windows = { signCommand: process.env.WINDOWS_SIGN_COMMAND };
}
// Tauri takes an empty Apple variable for a real one, and fails to sign.
for (const name of Object.keys(process.env)) {
  if (name.startsWith("APPLE_") && !process.env[name]) delete process.env[name];
}
const tauri = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");
run(
  process.execPath,
  [tauri, "build", "--config", JSON.stringify(config), ...process.argv.slice(2), "--", "--locked"],
  join(root, "app"),
);

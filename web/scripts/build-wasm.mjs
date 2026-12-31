import { existsSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const webDir = resolve(scriptDir, "..");
const repoRoot = resolve(webDir, "..");
const outDir = join(webDir, "src", "wasm");
const cargoToml = join(repoRoot, "Cargo.toml");
const wasmFile = join(
  repoRoot,
  "target",
  "wasm32-unknown-unknown",
  "release",
  "swiftmetro_wasm.wasm",
);

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    cwd: repoRoot,
    stdio: "inherit",
    ...options,
  });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    process.exit(result.status ?? 1);
  }
}

const executable = process.platform === "win32" ? "wasm-bindgen.exe" : "wasm-bindgen";
const localBindgen = join(repoRoot, "target", "tools", "bin", executable);
const bindgen = existsSync(localBindgen) ? localBindgen : "wasm-bindgen";

run("cargo", [
  "build",
  "--manifest-path",
  cargoToml,
  "--release",
  "--target",
  "wasm32-unknown-unknown",
  "-p",
  "swiftmetro-wasm",
]);

mkdirSync(outDir, { recursive: true });
run(bindgen, [
  "--target",
  "web",
  "--out-dir",
  outDir,
  "--out-name",
  "swiftmetro_wasm",
  wasmFile,
]);

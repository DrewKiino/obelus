import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const esbuildVersion = "0.25.12";
const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const sourceFolder = join(root, "ui");
const outputFolder = join(root, "dist", "view");
const copiedFiles = readdirSync(sourceFolder).filter((file) => file !== "js");
const entryScripts = ["main.js"];

rmSync(outputFolder, { recursive: true, force: true });
mkdirSync(outputFolder, { recursive: true });
for (const file of copiedFiles) cpSync(join(sourceFolder, file), join(outputFolder, file), { recursive: true });
const entries = entryScripts.map((script) => join("ui", "js", script));
execFileSync("npx", ["--yes", `esbuild@${esbuildVersion}`, ...entries, "--bundle", "--format=esm", "--minify-syntax", "--charset=utf8", "--log-level=warning", `--outdir=${join(outputFolder, "js")}`], { cwd: root, stdio: "inherit" });

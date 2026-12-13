import { execFileSync } from "node:child_process";
import { build } from "esbuild";
import { copyFileSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

const OUT: string = "dist/web";
const CSP_META: RegExp = /\s*<meta http-equiv="Content-Security-Policy"[^>]*>/;
const RENDERER_SCRIPT: string = '<script src="../dist/renderer/';
const BRIDGE_SCRIPT: string = '<script src="../dist/tauri/bridge.js"></script>\n    ';
const APP_REGION: RegExp = /\s*-webkit-app-region:\s*[\w-]+;/g;

rmSync(OUT, { recursive: true, force: true });

await build({
  bundle: true,
  logLevel: "warning",
  entryPoints: {
    "renderer/clock": "src/renderer/clock.ts",
    "renderer/settings": "src/renderer/settings.ts",
    "renderer/alertDialog": "src/renderer/alertDialog.ts",
    "tauri/bridge": "src/tauri/bridge.ts",
  },
  outdir: path.join(OUT, "dist"),
  platform: "browser",
  format: "iife",
  target: "chrome130",
});

const staticOut: string = path.join(OUT, "static");
mkdirSync(staticOut, { recursive: true });
for (const name of readdirSync("static")) {
  const src: string = path.join("static", name);
  if (!name.endsWith(".html")) {
    copyFileSync(src, path.join(staticOut, name));
    continue;
  }
  const html: string = readFileSync(src, "utf8")
    .replace(CSP_META, "")
    .replace(APP_REGION, "")
    .replace(RENDERER_SCRIPT, BRIDGE_SCRIPT + RENDERER_SCRIPT);
  writeFileSync(path.join(staticOut, name), html);
}

execFileSync(
  "cargo",
  [
    "about",
    "generate",
    "--manifest-path",
    "crates/app/Cargo.toml",
    "--config",
    "crates/app/about.toml",
    "--output-file",
    path.join(staticOut, "licenses.html"),
    "crates/app/about.hbs",
  ],
  { stdio: "inherit" },
);

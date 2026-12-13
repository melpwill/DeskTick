import { execFileSync } from "node:child_process";
import { build, type Metafile } from "esbuild";
import { copyFileSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

const OUT: string = "dist/web";
const CSP_META: RegExp = /\s*<meta http-equiv="Content-Security-Policy"[^>]*>/;
const RENDERER_SCRIPT: string = '<script src="../dist/renderer/';
const BRIDGE_SCRIPT: string = '<script src="../dist/tauri/bridge.js"></script>\n    ';
const APP_REGION: RegExp = /\s*-webkit-app-region:\s*[\w-]+;/g;
const NPM_LICENSES: string = "<!-- npm-licenses -->";
const PACKAGE_DIR: RegExp = /^(.*node_modules\/(?:@[^/]+\/)?[^/]+)\//;
const LICENSE_FILE: RegExp = /^(licen[cs]e|copying)(\.(md|txt))?$/i;

interface PackageJson {
  name: string;
  version: string;
  license?: string;
}

/**
 * @description - HTMLに埋め込めるように、特別な文字を置き換える
 * @param {string} text - 文字列
 * @return {string} - 置き換えた文字列
 */
const escapeHtml = (text: string): string =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/**
 * @description - バンドルに入ったnpmパッケージの名前・バージョン・ライセンスの全文を、ライセンスの一覧に載せるHTMLにする
 * @param {string[]} inputs - バンドルに入ったファイル
 * @return {string} - HTML
 */
const npmLicenses = (inputs: string[]): string => {
  const dirs: string[] = [...new Set(inputs.flatMap((file: string) => PACKAGE_DIR.exec(file)?.[1] ?? []))].sort();
  return dirs
    .map((dir: string) => {
      const pkg: PackageJson = JSON.parse(readFileSync(path.join(dir, "package.json"), "utf8")) as PackageJson;
      const file: string | undefined = readdirSync(dir).find((name: string) => LICENSE_FILE.test(name));
      if (!file) throw new Error(`${pkg.name}のライセンスのファイルが見つかりません`);
      const text: string = readFileSync(path.join(dir, file), "utf8");
      const heading: string = `${pkg.name} ${pkg.version}（${pkg.license ?? "ライセンス不明"}）`;
      return `<h3>${escapeHtml(heading)}</h3>\n    <pre>${escapeHtml(text)}</pre>`;
    })
    .join("\n    ");
};

rmSync(OUT, { recursive: true, force: true });

const { metafile }: { metafile: Metafile } = await build({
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
  metafile: true,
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

const licensesFile: string = path.join(staticOut, "licenses.html");
const licenses: string = readFileSync(licensesFile, "utf8");
if (!licenses.includes(NPM_LICENSES)) throw new Error(`about.hbsに${NPM_LICENSES}がありません`);
writeFileSync(
  licensesFile,
  licenses.replace(NPM_LICENSES, () => npmLicenses(Object.keys(metafile.inputs))),
);

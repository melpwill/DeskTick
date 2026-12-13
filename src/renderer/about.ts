import type { Api } from "@/preload";
import { byId } from "@/renderer/dom";
import { bindReleaseNotes, notesBetween, type ReleaseNote } from "@/renderer/releaseNotes";
import { type AppInfo, type RuntimeVersion } from "@/shared/types";

const ABOUT_FIELDS: Readonly<Record<string, "productName" | "version" | "exePath" | "settingsPath">> = {
  aboutName: "productName",
  aboutVersion: "version",
  aboutExe: "exePath",
  aboutSettings: "settingsPath",
};

/**
 * @description - ランタイムのバージョンを表の1行にする
 * @param {RuntimeVersion} runtime - ランタイムの名前とバージョン
 * @return {HTMLTableRowElement} - 表の行
 */
const runtimeRow = (runtime: RuntimeVersion): HTMLTableRowElement => {
  const tr: HTMLTableRowElement = document.createElement("tr");
  const th: HTMLTableCellElement = document.createElement("th");
  const td: HTMLTableCellElement = document.createElement("td");
  th.textContent = runtime.name;
  td.textContent = runtime.version;
  tr.append(th, td);
  return tr;
};

/**
 * @description - アプリ情報を取得して「情報」タブに表示し、今のバージョンまでのリリースノートを見られるようにする
 * @param {Api} api - 通信API
 * @return {Promise<void>} - 表示の完了
 */
export const loadAbout = async (api: Api): Promise<void> => {
  const info: AppInfo = await api.getAppInfo();
  Object.entries(ABOUT_FIELDS).forEach(([id, key]) => (byId(id).textContent = info[key]));
  byId("aboutRuntimes").replaceChildren(...info.runtimes.map(runtimeRow));
  bindReleaseNotes(
    byId<HTMLDetailsElement>("aboutNotes"),
    byId("aboutNotesBody"),
    api,
    (notes: readonly ReleaseNote[]) => notesBetween(notes, null, info.version),
  );
};

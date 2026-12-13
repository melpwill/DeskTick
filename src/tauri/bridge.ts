import type { Api } from "@/preload";

interface TauriEvent<T> {
  payload: T;
}

interface TauriGlobal {
  core: {
    /**
     * @description - Rustのコマンドを呼ぶ
     * @param {string} cmd - コマンド名
     * @param {Record<string, unknown>} args - 引数
     * @return {Promise<T>} - 結果
     */
    invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  };
  event: {
    /**
     * @description - Rustからのイベントを購読する
     * @param {string} event - イベント名
     * @param {(e: TauriEvent<T>) => void} cb - 受信時に呼ぶ関数
     * @return {Promise<() => void>} - 購読をやめる関数
     */
    listen<T>(event: string, cb: (e: TauriEvent<T>) => void): Promise<() => void>;
  };
}

declare global {
  interface Window {
    __TAURI__: TauriGlobal;
  }
}

const tauri: TauriGlobal = window.__TAURI__;

/**
 * @description - Rustのコマンドを呼び、結果を返す
 * @param {string} cmd - コマンド名
 * @param {Record<string, unknown>} args - 引数
 * @return {Promise<T>} - 結果
 */
const call = <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => tauri.core.invoke<T>(cmd, args);

/**
 * @description - Rustのコマンドを呼び、結果を待たない
 * @param {string} cmd - コマンド名
 * @param {Record<string, unknown>} args - 引数
 * @return {void}
 */
const send = (cmd: string, args?: Record<string, unknown>): void => {
  void call(cmd, args);
};

/**
 * @description - Rustからのイベントを購読する
 * @param {string} event - イベント名
 * @param {(v: T) => void} cb - 受信時に呼ぶ関数
 * @return {void}
 */
const listen = <T>(event: string, cb: (v: T) => void): void => {
  void tauri.event.listen<T>(event, (e: TauriEvent<T>) => cb(e.payload));
};

const api: Api = {
  getSettings: () => call("settings_get"),
  updateSettings: (patch) => send("settings_update", { patch }),
  resetSettings: () => call("settings_reset"),
  onSettings: (cb) => listen("settings:changed", cb),
  onShowTab: (cb) => listen("settings:tab", cb),
  reportSize: (width, height) => send("clock_size", { width, height }),
  moveToDefault: () => send("clock_reset_position"),
  reportAlertDialogSize: (width, height) => send("alert_dialog_size", { width, height }),
  getNtpStatus: () => call("ntp_status"),
  syncNtp: () => call("ntp_sync"),
  onNtpStatus: (cb) => listen("ntp:status", cb),
  testAlert: (id) => send("alert_test", { id }),
  listFonts: () => call("fonts_list"),
  listDisplays: () => call("displays_list"),
  getAutoStart: () => call("autostart_get"),
  setAutoStart: (enabled) => call("autostart_set", { enabled }),
  getAppInfo: () => call("app_info"),
  openSettingsFolder: () => send("open_settings_folder"),
  openLicenses: () => send("open_licenses"),
  getUpdateStatus: () => call("update_status"),
  checkUpdate: () => call("update_check"),
  installUpdate: () => call("update_install"),
  restartToUpdate: () => send("update_restart"),
  openReleasePage: () => send("update_open_release"),
  skipUpdate: () => send("update_skip"),
  onUpdateStatus: (cb) => listen("update:status", cb),
  getReleaseNotes: () => call("release_notes_get"),
};

window.api = api;

window.addEventListener("contextmenu", (e: MouseEvent) => e.preventDefault());

/**
 * @description - 左ボタンのドラッグでウィンドウを動かす
 * @param {HTMLElement} el - ドラッグを受け付ける要素
 * @return {void}
 */
const dragWindowBy = (el: HTMLElement): void => {
  el.addEventListener("mousedown", (e: MouseEvent) => {
    const onButton: boolean = e.target instanceof Element && e.target.closest("button") !== null;
    if (e.button === 0 && e.detail === 1 && !onButton) send("plugin:window|start_dragging");
  });
};

/**
 * @description - Electron版でメインプロセスが受け持っていた、時計ウィンドウの操作を画面側で受け持つ
 * @return {void}
 */
const setUpClockWindow = (): void => {
  const box: HTMLElement | null = document.getElementById("box");
  if (!box || !location.pathname.endsWith("/index.html")) return;
  dragWindowBy(box);
  window.addEventListener("contextmenu", () => send("clock_menu"));
  window.addEventListener("keydown", (e: KeyboardEvent) => {
    if (e.key === "Escape") send("app_quit");
  });
};

/**
 * @description - ダイアログ通知のドラッグと、OKで閉じる操作を受け持つ
 * @return {void}
 */
const setUpAlertDialog = (): void => {
  const card: HTMLElement | null = document.getElementById("card");
  if (!card || !location.pathname.endsWith("/alert.html")) return;
  dragWindowBy(card);
  window.close = (): void => send("alert_dialog_close");
};

setUpClockWindow();
setUpAlertDialog();

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { isPermissionGranted, sendNotification } from "@tauri-apps/plugin-notification";
import { createContext, useContext } from "react";
import type { CompareOutcome } from "./bindings/CompareOutcome";
import type { EjectOutcome } from "./bindings/EjectOutcome";
import type { DeviceTile } from "./bindings/DeviceTile";
import type { FolderRowView } from "./bindings/FolderRowView";
import type { FolderStatus } from "./bindings/FolderStatus";
import type { HistoryView } from "./bindings/HistoryView";
import type { ItemPage } from "./bindings/ItemPage";
import type { ItemQueryView } from "./bindings/ItemQueryView";
import type { Mode } from "./bindings/Mode";
import type { LiveFolderPage } from "./bindings/LiveFolderPage";
import type { LogPage } from "./bindings/LogPage";
import type { LogQuery } from "./bindings/LogQuery";
import type { ProgressView } from "./bindings/ProgressView";
import type { RecentResult } from "./bindings/RecentResult";
import type { RecentView } from "./bindings/RecentView";
import type { Resolution } from "./bindings/Resolution";
import type { ScanProgressView } from "./bindings/ScanProgressView";
import type { SelectionResult } from "./bindings/SelectionResult";
import type { SettingsResult } from "./bindings/SettingsResult";
import type { SettingsView } from "./bindings/SettingsView";
import type { Side } from "./bindings/Side";
import type { Sides } from "./bindings/Sides";
import type { SpeedView } from "./bindings/SpeedView";
import type { SyncOutcome } from "./bindings/SyncOutcome";
import type { ThemeChoice } from "./bindings/ThemeChoice";
import type { TransferOptions } from "./bindings/TransferOptions";
import type { UpdateCheck } from "./bindings/UpdateCheck";
import type { UpdateFailure } from "./bindings/UpdateFailure";
import type { UpdateProgress } from "./bindings/UpdateProgress";
import type { WindowLook } from "./bindings/WindowLook";

export type DropEvent =
  | { type: "over"; x: number; y: number }
  | { type: "drop"; x: number; y: number; paths: string[] }
  | { type: "leave" }; // x and y are CSS px

/**
 * Every backend or window call the interface makes.
 *
 * Two path formats, never mixed. A display path is backslash-separated, as
 * shown to the user (`FolderRowView.path`, relative to the folder; "" is
 * the top): `folderRows(parent)`, `setLooseFiles(parent)` and `expanded`
 * take these. A row key is slash-separated (`FolderRowView.key`,
 * `ItemRowView.key`): `setLeftOut`, `setOptedIn` and `setResolution` take
 * these.
 */
export interface Api {
  appVersion(): Promise<string>;
  windowLook(): Promise<WindowLook>;
  listDevices(): Promise<DeviceTile[]>;
  inspectFolder(path: string): Promise<FolderStatus>;
  startCompare(
    left: string,
    right: string,
    mode: Mode,
    options: TransferOptions,
    /** What was seen behind the paths (`FolderStatus.place`). */
    places: Sides<string>,
  ): Promise<CompareOutcome>;
  cancelCompare(): Promise<void>;
  folderRows(parent: string): Promise<FolderRowView[]>;
  setLeftOut(key: string, leftOut: boolean, expanded: string[]): Promise<SelectionResult>;
  setLooseFiles(parent: string, included: boolean, expanded: string[]): Promise<SelectionResult>;
  setOptedIn(key: string, optedIn: boolean, expanded: string[]): Promise<SelectionResult>;
  setResolution(
    key: string,
    resolution: Resolution | null,
    expanded: string[],
  ): Promise<SelectionResult>;
  queryItems(query: ItemQueryView): Promise<ItemPage>;
  startSync(confirmed: boolean): Promise<SyncOutcome>;
  pauseSync(): Promise<void>;
  resumeSync(): Promise<void>;
  cancelSync(): Promise<void>;
  retrySyncNow(): Promise<void>;
  /** A page of the running or last sync's folders; `expanded` are display paths. */
  syncFolders(expanded: string[], offset: number, limit: number): Promise<LiveFolderPage>;
  /** A page of its log, oldest first. */
  syncLog(query: LogQuery): Promise<LogPage>;
  syncSpeed(): Promise<SpeedView>;
  openLog(): Promise<void>;
  openRestoreFolder(side: Side): Promise<void>;
  /** Makes an external drive of the last compare safe to unplug. */
  ejectDrive(side: Side): Promise<EjectOutcome>;
  /** Past transfers, newest first. */
  historyList(): Promise<HistoryView[]>;
  /** Where its folders are now; null for one whose drive isn't connected. */
  historyFolders(id: string): Promise<Sides<string | null>>;
  /** A page of its log. */
  historyLog(id: string, query: LogQuery): Promise<LogPage>;
  openHistoryLog(id: string): Promise<void>;
  /** Fails when the old files are gone or their drive isn't connected. */
  openHistoryRestoreFolder(id: string, side: Side): Promise<void>;
  recentList(): Promise<RecentView[]>;
  recentRemove(id: string): Promise<RecentResult>;
  settingsGet(): Promise<SettingsView>;
  settingsAdd(name: string): Promise<SettingsResult>;
  settingsRemove(name: string): Promise<SettingsResult>;
  /** Also makes the window light or dark; the page follows through `prefers-color-scheme`. */
  settingsSetTheme(theme: ThemeChoice): Promise<SettingsResult>;
  /** For the next new pair of folders. */
  settingsSetCheckCopies(on: boolean): Promise<SettingsResult>;
  settingsSetKeepScreenOn(on: boolean): Promise<SettingsResult>;
  settingsSetFindMoves(on: boolean): Promise<SettingsResult>;
  settingsSetCheckUpdates(on: boolean): Promise<SettingsResult>;
  /** Unless the user `asked`, only when Settings allows it and the last one is a day ago. */
  updateCheck(asked: boolean): Promise<UpdateCheck>;
  /** The app closes and opens again before this answers, unless it fails. */
  updateInstall(): Promise<UpdateFailure | null>;
  onUpdateProgress(cb: (p: UpdateProgress) => void): Promise<() => void>;
  onCompareProgress(cb: (p: ScanProgressView) => void): Promise<() => void>;
  onSyncProgress(cb: (p: ProgressView) => void): Promise<() => void>;
  onDrivesChanged(cb: () => void): Promise<() => void>;
  onFocus(cb: () => void): Promise<() => void>;
  onDragDrop(cb: (e: DropEvent) => void): Promise<() => void>;
  /** `cb` returns true to let the window close. */
  onCloseRequested(cb: () => boolean): Promise<() => void>;
  /** Opens "Choose a folder"; null when the user cancels. */
  pickFolder(defaultPath: string | null): Promise<string | null>;
  /** Title "FastFileSync". Silently skipped without permission. */
  notify(body: string): Promise<void>;
  showWindow(): Promise<void>;
  /** Destroys the window, so the close handler does not run again. */
  closeWindow(): Promise<void>;
}

type TauriDrop =
  | { type: "enter" | "over"; position: { x: number; y: number }; paths?: string[] }
  | { type: "drop"; position: { x: number; y: number }; paths: string[] }
  | { type: "leave" };

/** The webview reports physical pixels; the interface uses CSS pixels. */
export function dropEventOf(e: TauriDrop, pixelRatio: number): DropEvent {
  if (e.type === "leave") return { type: "leave" };
  const x = e.position.x / pixelRatio;
  const y = e.position.y / pixelRatio;
  return e.type === "drop" ? { type: "drop", x, y, paths: e.paths } : { type: "over", x, y };
}

export const realApi: Api = {
  appVersion: () => invoke("app_version"),
  windowLook: () => invoke("window_look"),
  listDevices: () => invoke("list_devices"),
  inspectFolder: (path) => invoke("inspect_folder", { path }),
  startCompare: (left, right, mode, options, places) =>
    invoke("start_compare", { left, right, mode, options, places }),
  cancelCompare: () => invoke("cancel_compare"),
  folderRows: (parent) => invoke("folder_rows", { parent }),
  setLeftOut: (key, leftOut, expanded) => invoke("set_left_out", { key, leftOut, expanded }),
  setLooseFiles: (parent, included, expanded) =>
    invoke("set_loose_files", { parent, included, expanded }),
  setOptedIn: (key, optedIn, expanded) => invoke("set_opted_in", { key, optedIn, expanded }),
  setResolution: (key, resolution, expanded) =>
    invoke("set_resolution", { key, resolution, expanded }),
  queryItems: (query) => invoke("query_items", { query }),
  startSync: (confirmed) => invoke("start_sync", { confirmed }),
  pauseSync: () => invoke("pause_sync"),
  resumeSync: () => invoke("resume_sync"),
  cancelSync: () => invoke("cancel_sync"),
  retrySyncNow: () => invoke("retry_sync_now"),
  syncFolders: (expanded, offset, limit) => invoke("sync_folders", { expanded, offset, limit }),
  syncLog: (query) => invoke("sync_log", { query }),
  syncSpeed: () => invoke("sync_speed"),
  openLog: () => invoke("open_log"),
  openRestoreFolder: (side) => invoke("open_restore_folder", { side }),
  ejectDrive: (side) => invoke("eject_drive", { side }),
  historyList: () => invoke("history_list"),
  historyFolders: (id) => invoke("history_folders", { id }),
  historyLog: (id, query) => invoke("history_log", { id, query }),
  openHistoryLog: (id) => invoke("open_history_log", { id }),
  openHistoryRestoreFolder: (id, side) => invoke("open_history_restore_folder", { id, side }),
  recentList: () => invoke("recent_list"),
  recentRemove: (id) => invoke("recent_remove", { id }),
  settingsGet: () => invoke("settings_get"),
  settingsAdd: (name) => invoke("settings_add", { name }),
  settingsRemove: (name) => invoke("settings_remove", { name }),
  settingsSetTheme: (theme) => invoke("settings_set_theme", { theme }),
  settingsSetCheckCopies: (on) => invoke("settings_set_check_copies", { on }),
  settingsSetKeepScreenOn: (on) => invoke("settings_set_keep_screen_on", { on }),
  settingsSetFindMoves: (on) => invoke("settings_set_find_moves", { on }),
  settingsSetCheckUpdates: (on) => invoke("settings_set_check_updates", { on }),
  updateCheck: (asked) => invoke("update_check", { asked }),
  updateInstall: () => invoke("update_install"),
  onUpdateProgress: (cb) => listen<UpdateProgress>("update-progress", (e) => cb(e.payload)),
  onCompareProgress: (cb) => listen<ScanProgressView>("compare-progress", (e) => cb(e.payload)),
  onSyncProgress: (cb) => listen<ProgressView>("sync-progress", (e) => cb(e.payload)),
  onDrivesChanged: (cb) => listen("drives-changed", () => cb()),
  onFocus: (cb) =>
    getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) cb();
    }),
  onDragDrop: (cb) =>
    getCurrentWebview().onDragDropEvent((e) =>
      cb(dropEventOf(e.payload as TauriDrop, window.devicePixelRatio || 1)),
    ),
  onCloseRequested: (cb) =>
    getCurrentWindow().onCloseRequested((event) => {
      if (!cb()) event.preventDefault();
    }),
  pickFolder: async (defaultPath) => {
    const picked = await open({
      directory: true,
      multiple: false,
      defaultPath: defaultPath ?? undefined,
      title: "Choose a folder",
    });
    return typeof picked === "string" ? picked : null;
  },
  notify: async (body) => {
    if (await isPermissionGranted()) sendNotification({ title: "FastFileSync", body });
  },
  showWindow: () => getCurrentWindow().show(),
  closeWindow: () => getCurrentWindow().destroy(),
};

export const ApiContext = createContext<Api>(realApi);

export function useApi(): Api {
  return useContext(ApiContext);
}

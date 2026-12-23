import type { Category } from "../bindings/Category";
import type { CompareView } from "../bindings/CompareView";
import type { FolderRowView } from "../bindings/FolderRowView";
import type { GuardView } from "../bindings/GuardView";
import type { ItemRowView } from "../bindings/ItemRowView";
import type { Mode } from "../bindings/Mode";
import type { ProblemKind } from "../bindings/ProblemKind";
import type { ProblemView } from "../bindings/ProblemView";
import type { ReportView } from "../bindings/ReportView";
import type { ReviewView } from "../bindings/ReviewView";
import type { RunStateView } from "../bindings/RunStateView";
import type { SettingsError } from "../bindings/SettingsError";
import type { Sides } from "../bindings/Sides";
import type { SpaceView } from "../bindings/SpaceView";
import type { WarningView } from "../bindings/WarningView";
import { type PanelState, sideNames } from "../state";
import { fmtBytes, fmtCount, plural } from "./format";

export function modeLabel(m: Mode): string {
  switch (m) {
    case "mirror":
      return "Mirror";
    case "twoWay":
      return "Two-way";
    case "update":
      return "Update";
  }
}

export function modeSentence(m: Mode): string {
  switch (m) {
    case "mirror":
      return "The right side becomes an exact copy of the left.";
    case "update":
      return "New and newer files are copied to the right. Nothing is removed.";
    case "twoWay":
      return "Changes on either side are copied to the other.";
  }
}

/** `\\server\share` and anything below it. */
export const isUncPath = (s: string | null): boolean => /^\\\\[^\\]+\\[^\\]+/.test(s ?? "");

/** `\\HOMENAS\Backup` is on the server HOMENAS. */
function serverOfPath(path: string): string {
  return path.slice(2).split("\\")[0];
}

export const NETWORK_PATH_HINT =
  "Type a path that starts with \\\\, such as \\\\HOMENAS\\Backup.";

/** The second line of a drive in the folder chooser. */
export const tileSpaceText = (space: SpaceView | null): string =>
  space ? `${fmtBytes(space.free)} free` : "Network";

const PASSWORD_HINT =
  "If it needs a password, open it in File Explorer once, then click Check again.";

/** What a folder panel says about its folder when it is not showing one. */
export function panelStatusText(panel: PanelState): { title: string; hint: string | null } {
  const status = panel.status;
  const plain = (title: string) => ({ title, hint: null });
  if (status.type === "empty") return plain("Choose a folder");
  if (status.type === "checking") {
    if (panel.path !== null && isUncPath(panel.path)) return plain(`Waking ${serverOfPath(panel.path)}…`);
    if (panel.memo && panel.memo.kind !== "internal") return plain(`Waking ${panel.memo.name}…`);
    return plain("Checking…");
  }
  if (status.type === "ready") return plain(status.path);
  const uncHint = isUncPath(status.path) ? PASSWORD_HINT : null;
  switch (status.reason.type) {
    case "notConnected":
      return plain(`${panel.memo?.name ?? "This drive"} isn't connected.`);
    case "notFound":
      return plain("This folder can't be found.");
    case "notAFolder":
      return plain("That's a file, not a folder.");
    case "noAccess":
      return { title: "FileSync isn't allowed to open this folder.", hint: uncHint };
    case "cantReach":
      return { title: `Can't reach ${status.server ?? status.path}.`, hint: uncHint };
    case "timedOut":
      return plain(`${status.server ?? status.path} didn't answer within 60 seconds.`);
    case "other":
      return plain(`Can't open this folder: ${status.reason.detail}`);
  }
}

/** The line under a side while it is being compared. */
export function scanLine(name: string, entries: number | undefined, network: boolean): string {
  if (entries !== undefined) return `Scanning ${name}… ${fmtCount(entries)} items`;
  return network ? `Waking ${name}…` : "Starting…";
}

/** The labels of the totals tiles; `conflicts` is null where there is no tile. */
export function totalsLabels(mode: Mode) {
  const across = mode === "twoWay";
  return {
    new: across ? "New files to copy across" : "New files to copy",
    changed: across ? "Changed files to copy across" : "Changed files to replace",
    remove: "Files to remove",
    same: "Already the same",
    conflicts: across ? "Conflicts to choose" : null,
  };
}

const files = (n: number) => plural(n, "file", "files");

/** One entry of the warning box. */
export function warningText(
  w: WarningView,
  names: Sides<string>,
  mode: Mode,
): { strong: string; rest: string; files: string } {
  const more = w.count - w.first.length;
  const list = w.first.join(", ") + (more > 0 ? ` and ${fmtCount(more)} more` : "");
  switch (w.type) {
    case "removes": {
      const other = names[w.side === "left" ? "right" : "left"];
      const why =
        mode === "twoWay"
          ? `they were removed from ${other} since the last sync`
          : `they're no longer on ${other}`;
      return {
        strong: `${files(w.count)} will be removed from ${names[w.side]}`,
        rest: ` because ${why}. You can restore them for 30 days.`,
        files: list,
      };
    }
    case "replacesNewer":
      return {
        strong: `${files(w.count)} on ${names.right} ${w.count === 1 ? "is" : "are"} newer`,
        rest: " and will be replaced. You can restore the old versions for 30 days.",
        files: list,
      };
    case "conflicts":
      return {
        strong: plural(w.count, "conflict", "conflicts"),
        rest: ": changed on both sides. They're left alone unless you choose what to keep.",
        files: list,
      };
  }
}

export type InfoLine = { text: string; categories: Category[]; title: string };

/** What will not happen, and why. Not warnings. */
export function infoLines(review: ReviewView, names: Sides<string>): InfoLine[] {
  const lines: InfoLine[] = [];
  if (review.deletedOnRight > 0) {
    lines.push({
      text: `${files(review.deletedOnRight)} deleted on ${names.right} since last time won't be copied again.`,
      categories: ["deletedOnRight"],
      title: `Deleted on ${names.right}`,
    });
  }
  if (review.skipped.length > 0) {
    lines.push({
      text: `${plural(review.skipped.length, "item", "items")} can't be synced and will be skipped.`,
      categories: ["skipped"],
      title: "Skipped items",
    });
  }
  return lines;
}

/** The sentence beside Sync, and whether Sync can be pressed. */
export function bottomBarText(view: CompareView): { text: string; canSync: boolean } {
  const { guards, totals, writeBytes, removeFiles, freeBytes } = view.review;
  const names = sideNames(view);
  const off = (text: string) => ({ text, canSync: false });
  const on = (text: string) => ({ text, canSync: true });

  if (guards.some((g) => g.type === "emptySourceMirror")) {
    return off(
      `${names.left}'s folder is empty, so mirroring it would remove every file from ${names.right}. Check you picked the right folder.`,
    );
  }
  const short = guards.find((g) => g.type === "notEnoughSpace");
  if (short) {
    return off(
      `Needs ${fmtBytes(short.need)} on ${names[short.side]}, which has only ${fmtBytes(short.free)} free. Free up space or leave some folders out.`,
    );
  }
  const changes = totals.new.files + totals.changed.files + totals.remove.files + totals.conflicts;
  if (changes === 0) return off("Everything is already the same.");
  if (view.mode === "twoWay") {
    const removals = removeFiles.left + removeFiles.right;
    if (writeBytes.left === 0 && writeBytes.right === 0 && removals > 0) {
      return on(`Will remove ${files(removals)}.`);
    }
    return on(
      `Will copy ${fmtBytes(writeBytes.left)} to ${names.left} and ${fmtBytes(writeBytes.right)} to ${names.right}.`,
    );
  }
  // Empty files write no bytes, so "remove" needs something to remove.
  if (writeBytes.right === 0 && removeFiles.right > 0) {
    return on(`Will remove ${files(removeFiles.right)} from ${names.right}.`);
  }
  const free =
    freeBytes.right === null ? "" : `, which has ${fmtBytes(freeBytes.right)} free`;
  return on(`Will copy ${fmtBytes(writeBytes.right)} to ${names.right}${free}.`);
}

/** What the folder list says about a row. */
export function rowDescription(row: FolderRowView, alwaysLeftOut: boolean): string {
  if (row.leftOut) return alwaysLeftOut ? "Always left out" : "Left out this time";
  const parts: string[] = [];
  if (row.new > 0) parts.push(`${fmtCount(row.new)} new`);
  if (row.changed > 0) parts.push(`${fmtCount(row.changed)} changed`);
  if (row.remove > 0) parts.push(`${fmtCount(row.remove)} to remove`);
  if (row.conflicts > 0) parts.push(plural(row.conflicts, "conflict", "conflicts"));
  return parts.join(", ") || "No changes";
}

/** Why a name couldn't be added to the "Always leave out" list. */
export function settingsErrorText(e: SettingsError): string {
  switch (e.type) {
    case "empty":
      return "Type a name.";
    case "isPath":
      return "Use a name, not a path, such as node_modules.";
    case "everythingWildcard":
      return "That would leave out everything.";
    case "badCharacter":
      return "Names can't contain < > : \" | ?";
    case "tooLong":
      return "That name is too long.";
    case "duplicate":
      return "That name is already in the list.";
    case "couldNotSave":
      return `Couldn't save the setting: ${e.detail}`;
  }
}

export type LargeRemoval = Extract<GuardView, { type: "largeRemoval" }>;

/** The question asked before a large removal. */
export function confirmText(g: LargeRemoval, names: Sides<string>) {
  return {
    title: `Remove ${files(g.count)} from ${names[g.side]}?`,
    body: `That's ${Math.round((g.count / g.of) * 100)}% of the files there. They go to the restore folder and can be restored for 30 days.`,
  };
}

/** What the file list says will happen to an item. */
export function actionLabel(row: ItemRowView, names: Sides<string>): string {
  const { action, category, note, resolution } = row;
  if (!row.included && category !== "deletedOnRight") return "Left out";
  switch (action.type) {
    case "copy":
      return `Copy to ${names[action.to]}`;
    case "replace":
      return `Replace on ${names[action.on]}`;
    case "remove":
      return `Remove from ${names[action.from]}`;
    case "renameCase":
      return `Rename on ${names[action.on]}`;
    case "keepBoth":
      return "Keep both";
    case "nothing":
      break;
  }
  if (category === "conflict") {
    if (resolution === "keepLeft") return `Conflict, keep ${names.left}'s`;
    if (resolution === "keepRight") return `Conflict, keep ${names.right}'s`;
    return "Conflict";
  }
  if (note?.type === "newerOnRight") return `Newer on ${names.right}`;
  if (category === "deletedOnRight") return `Deleted on ${names.right}`;
  if (note?.type === "blocked") {
    switch (note.reason.type) {
      case "link":
        return "Skipped: link";
      case "nameClash":
        return "Skipped: name differs only in case";
      case "unreadable":
        return "Skipped: can't be read";
    }
  }
  return category === "same" ? "Same" : "Left alone";
}

/** The heading of the Syncing screen. */
export function syncHeading(mode: Mode, state: RunStateView, names: Sides<string>): string {
  switch (state.type) {
    case "connecting":
      return mode === "twoWay" ? "Connecting…" : `Connecting to ${names.right}…`;
    case "running":
      return mode === "twoWay"
        ? `Syncing ${names.left} and ${names.right}`
        : `Copying to ${names.right}`;
    case "paused":
      return "Paused";
    case "waiting":
      return `Lost connection to ${names[state.side]}`;
    case "finished":
      return "Finishing…";
  }
}

export const lostConnectionText = (name: string) =>
  `Lost connection to ${name}. Waiting for it to come back…`;

export const CLOSE_WHILE_SYNCING = {
  title: "Stop the sync and close?",
  body: "Files already copied stay. The file being copied now is left as it was.",
};

export const STATE_ERROR =
  "FileSync couldn't save what was synced, so the next compare may show some of these changes again.";

/** What a sync did, in one line. */
export function doneLine(report: ReportView, names: Sides<string>): string {
  const { copied, replaced, renamed, removed, removedFolders } = report.counts;
  const parts: string[] = [];
  /** The first part says what is counted; the rest are bare numbers. */
  const count = (n: number) => (parts.length === 0 ? files(n) : fmtCount(n));
  if (copied > 0) parts.push(`${count(copied)} copied`);
  if (replaced > 0) {
    const restorable = removed === 0 ? " (old versions restorable for 30 days)" : "";
    parts.push(`${count(replaced)} replaced${restorable}`);
  }
  if (renamed > 0) parts.push(`${count(renamed)} renamed`);
  if (removed > 0) parts.push(`${count(removed)} removed (restorable for 30 days)`);
  if (removedFolders > 0) {
    parts.push(`${plural(removedFolders, "empty folder", "empty folders")} removed`);
  }
  const list = parts.join(", ");

  switch (report.end.type) {
    case "completed":
      if (list) return `Done. ${list}.`;
      // "Nothing needed copying" would be untrue if files were skipped.
      return report.problems.length > 0
        ? "Done. Nothing was copied."
        : "Done. Nothing needed copying.";
    case "cancelled":
      return list ? `Cancelled. ${list} before you stopped.` : "Cancelled before anything was copied.";
    case "diskFull": {
      const full = `Stopped: ${names[report.end.side]} is full.`;
      return list ? `${full} ${list}.` : full;
    }
  }
}

function problemText(kind: ProblemKind, n: number): string {
  const one = n === 1;
  const skipped = `${files(n)} ${one ? "was" : "were"} skipped because`;
  switch (kind) {
    case "inUse":
      return `${skipped} another program is using ${one ? "it" : "them"}`;
    case "accessDenied":
      return `${skipped} access was denied`;
    case "sourceChanged":
      return `${skipped} ${one ? "it" : "they"} changed during the sync. Compare again to copy ${one ? "it" : "them"}.`;
    case "verifyFailed":
      return `${skipped} the copy didn't match the original`;
    case "notEmpty":
      return `${plural(n, "folder wasn't", "folders weren't")} removed because ${one ? "it still holds" : "they still hold"} files`;
    case "inTheWay":
      return `${plural(n, "item was", "items were")} skipped because something with the same name is in the way`;
    case "diskFull":
      return `${skipped} the disk is full`;
    case "other":
      return `${skipped} of an error`;
  }
}

/** The skipped files, grouped by kind, in the order the plan met them. */
export function problemLines(
  problems: ProblemView[],
): { text: string; paths: string[]; details: string[] }[] {
  const groups = new Map<ProblemKind, ProblemView[]>();
  for (const problem of problems) {
    const group = groups.get(problem.kind);
    if (group) group.push(problem);
    else groups.set(problem.kind, [problem]);
  }
  return [...groups].map(([kind, group]) => ({
    text: problemText(kind, group.length),
    paths: group.map((p) => p.path.replaceAll("/", "\\")),
    details: group.map((p) => p.detail),
  }));
}

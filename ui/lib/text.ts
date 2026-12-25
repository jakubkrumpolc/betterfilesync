import type { Category } from "../bindings/Category";
import type { CompareView } from "../bindings/CompareView";
import type { DeviceKind } from "../bindings/DeviceKind";
import type { DoneCountsView } from "../bindings/DoneCountsView";
import type { EjectOutcome } from "../bindings/EjectOutcome";
import type { FolderRowView } from "../bindings/FolderRowView";
import type { GuardView } from "../bindings/GuardView";
import type { HistoryView } from "../bindings/HistoryView";
import type { ItemRowView } from "../bindings/ItemRowView";
import type { LogRowView } from "../bindings/LogRowView";
import type { Mode } from "../bindings/Mode";
import type { ProblemKind } from "../bindings/ProblemKind";
import type { ProblemView } from "../bindings/ProblemView";
import type { ReviewView } from "../bindings/ReviewView";
import type { RunEndView } from "../bindings/RunEndView";
import type { RunStateView } from "../bindings/RunStateView";
import type { SettingsError } from "../bindings/SettingsError";
import type { SettingsProblem } from "../bindings/SettingsProblem";
import type { Side } from "../bindings/Side";
import type { Sides } from "../bindings/Sides";
import type { SpaceView } from "../bindings/SpaceView";
import type { TransferOptions } from "../bindings/TransferOptions";
import type { WarningView } from "../bindings/WarningView";
import type { UpdateFailure } from "../bindings/UpdateFailure";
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
      return "New and newer files are copied to the right. No files are removed.";
    case "twoWay":
      return "Changes on either side are copied to the other.";
  }
}

/** What becomes of old versions, under the choice on the start screen. */
export function oldVersionsSentence(keepOld: boolean, mode: Mode): string {
  const which = mode === "update" ? "Replaced files" : "Replaced and removed files";
  return keepOld
    ? `${which} can be restored for 30 days.`
    : `${which} are deleted for good. This needs less space.`;
}

/** What happens after copying, under the choice on the start screen. */
export const checkSentence = (checkCopies: boolean): string =>
  checkCopies
    ? "Reads every copy back and compares it with the original. Takes longer."
    : "Only the size and date of each copy are checked.";

/** How a pair in Recent was synced, if not in the usual way. */
export function optionsNote(options: TransferOptions | null): string | null {
  const notes = [
    ...(options?.keepOld === false ? ["overwrite"] : []),
    ...(options?.checkCopies ? ["check files"] : []),
  ];
  return notes.length > 0 ? notes.join(", ") : null;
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
      // The drive of an internal device is missing, not the PC.
      return plain(
        `${panel.memo && panel.memo.kind !== "internal" ? panel.memo.name : "This drive"} isn't connected.`,
      );
    case "notFound":
      return plain("This folder can't be found.");
    case "notAFolder":
      return plain("That's a file, not a folder.");
    case "noAccess":
      return { title: "FastFileSync isn't allowed to open this folder.", hint: uncHint };
    case "cantReach":
      return { title: `Can't reach ${status.server ?? status.path}.`, hint: uncHint };
    case "timedOut":
      return plain(`${status.server ?? status.path} didn't answer within 60 seconds.`);
    case "other":
      return plain(`Can't open this folder: ${status.reason.detail}`);
  }
}

/** The line under a side while it is being compared. */
export function scanLine(name: string, entries: number | undefined, kind: DeviceKind): string {
  if (entries !== undefined) return `Scanning ${name}… ${fmtCount(entries)} items`;
  switch (kind) {
    case "network":
      return `Waking ${name}…`;
    case "external":
      return `Waiting for ${name}…`;
    case "internal":
      return "Starting…";
  }
}

/** The labels of the totals tiles; `conflicts` is null where there is no tile. */
export function totalsLabels(mode: Mode) {
  const across = mode === "twoWay";
  return {
    new: across ? "New files to copy across" : "New files to copy",
    moved: "Files to move or rename",
    changed: across ? "Changed files to copy across" : "Changed files to replace",
    remove: "Files to remove",
    same: "Already the same",
    conflicts: across ? "Conflicts to choose" : null,
  };
}

/**
 * How much a sync will copy, and the room there is for it on each side that
 * gets files. Replaced and removed files free space only when old versions
 * aren't kept.
 */
export function transferSize(view: CompareView): {
  heading: string;
  lines: { text: string; room: string | null }[];
} {
  const { writeBytes, writeFiles, freeBytes, needBytes, old, totals } = view.review;
  const names = sideNames(view);
  const { moved } = totals;
  const moves =
    moved.files > 0
      ? [{ text: `${files(moved.files)} (${fmtBytes(moved.bytes)}) will only be moved`, room: null }]
      : [];
  const to = (["left", "right"] as const).filter((side) => writeFiles[side] > 0);
  if (to.length === 0) return { heading: "Nothing to copy", lines: moves };

  const room = (side: Side): string | null => {
    const free = freeBytes[side];
    if (free === null) return null;
    const now = fmtBytes(free);
    if (free < needBytes[side]) return `only ${now} free`;
    const freed = view.options.keepOld ? 0 : old[side].bytes;
    const after = fmtBytes(free - writeBytes[side] + freed);
    // With files going both ways, both folders may be on the same drive.
    return to.length > 1 || after === now ? `${now} free` : `${now} free, about ${after} after`;
  };
  return {
    heading: `${fmtBytes(writeBytes.left + writeBytes.right)} to copy`,
    lines: [
      ...to.map((side) => {
        const count = files(writeFiles[side]);
        const text =
          to.length > 1
            ? `${fmtBytes(writeBytes[side])} to ${names[side]}, ${count}`
            : `${count} to ${names[side]}`;
        return { text, room: room(side) };
      }),
      ...moves,
    ],
  };
}

const files = (n: number) => plural(n, "file", "files");
const folders = (n: number) => plural(n, "folder", "folders");
const emptyFolders = (n: number) => plural(n, "empty folder", "empty folders");

/** `a`, `a and b`, `a, b and c`. */
const joined = (parts: string[]) =>
  parts.length < 2 ? parts.join("") : `${parts.slice(0, -1).join(", ")} and ${parts.at(-1)}`;

/** `3 files`, `2 empty folders`, or both. */
const removals = (n: number, dirs: number) =>
  joined([...(n > 0 ? [files(n)] : []), ...(dirs > 0 ? [emptyFolders(dirs)] : [])]);

/** One entry of the warning box. */
export function warningText(
  w: WarningView,
  names: Sides<string>,
  mode: Mode,
  keepOld = true,
): { strong: string; rest: string; files: string } {
  const more = w.count + (w.type === "removes" ? w.folders : 0) - w.first.length;
  const list = w.first.join(", ") + (more > 0 ? ` and ${fmtCount(more)} more` : "");
  switch (w.type) {
    case "removes": {
      const other = names[w.side === "left" ? "right" : "left"];
      const one = w.count + w.folders === 1;
      const why =
        mode === "twoWay"
          ? `${one ? "it was" : "they were"} removed from ${other} since the last sync`
          : `${one ? "it's" : "they're"} no longer on ${other}`;
      return {
        strong: `${removals(w.count, w.folders)} will be removed from ${names[w.side]}`,
        rest: ` because ${why}.${keepOld ? ` You can restore ${one ? "it" : "them"} for 30 days.` : ""}`,
        files: list,
      };
    }
    case "replacesNewer":
      return {
        strong: `${files(w.count)} on ${names.right} ${w.count === 1 ? "is" : "are"} newer`,
        rest: ` and will be replaced.${keepOld ? " You can restore the old versions for 30 days." : ""}`,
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

/** How much is lost when old versions aren't kept; null when nothing is. */
export function goneText(view: CompareView): { strong: string; rest: string } | null {
  if (view.options.keepOld) return null;
  const { old, removeFiles } = view.review;
  const names = sideNames(view);
  const sides = (["left", "right"] as const).filter((side) => old[side].files > 0);
  if (sides.length === 0) return null;
  const removed = removeFiles.left + removeFiles.right;
  const replaced = old.left.files + old.right.files - removed;
  const how = [
    ...(replaced > 0 ? [`${fmtCount(replaced)} replaced`] : []),
    ...(removed > 0 ? [`${fmtCount(removed)} removed`] : []),
  ];
  return {
    strong: `${joined(sides.map((side) => `${files(old[side].files)} on ${names[side]}`))} will be deleted for good`,
    rest: `: ${joined(how)}. Old versions aren't kept, so you can't restore them.`,
  };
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

/** What a sync will do, as "copy 2 GB to HOMENAS", "add 1 folder" and so on. */
function plannedWork(view: CompareView): string[] {
  const { review } = view;
  const { writeBytes, writeFiles, freeBytes } = review;
  const names = sideNames(view);
  const sides = ["left", "right"] as const;

  const withBytes = sides.filter((side) => writeBytes[side] > 0);
  if (withBytes.length > 0) {
    // The rest is small beside this; the totals and the warnings have it.
    const free =
      view.mode === "twoWay" || freeBytes.right === null
        ? ""
        : `, which has ${fmtBytes(freeBytes.right)} free`;
    const to = withBytes.map((side) => `${fmtBytes(writeBytes[side])} to ${names[side]}`);
    return [`copy ${joined(to)}${free}`];
  }

  const work: string[] = [];
  // Empty files write no bytes.
  const withFiles = sides.filter((side) => writeFiles[side] > 0);
  if (withFiles.length > 0) {
    work.push(
      `copy ${joined(withFiles.map((side) => `${files(writeFiles[side])} to ${names[side]}`))}`,
    );
  }
  if (review.totals.moved.files > 0) work.push(`move ${files(review.totals.moved.files)}`);
  const both = (n: Sides<number>) => n.left + n.right;
  const added = both(review.newFolders);
  if (added > 0) work.push(`add ${folders(added)}`);
  const renamed = [
    ...(review.renameFiles > 0 ? [files(review.renameFiles)] : []),
    ...(review.renameFolders > 0 ? [folders(review.renameFolders)] : []),
  ];
  if (renamed.length > 0) work.push(`rename ${joined(renamed)}`);
  const removed = both(review.removeFiles);
  const removedFolders = both(review.removeFolders);
  if (removed + removedFolders > 0) {
    const from = removed > 0 && view.mode !== "twoWay" ? ` from ${names.right}` : "";
    work.push(`remove ${removals(removed, removedFolders)}${from}`);
  }
  return work;
}

/**
 * The sentence beside Sync, and whether Sync can be pressed. After a sync
 * that broke off, `outOfDate` says the numbers no longer hold.
 */
export function bottomBarText(
  view: CompareView,
  outOfDate = false,
): { text: string; canSync: boolean } {
  const { guards, differs } = view.review;
  const names = sideNames(view);
  const off = (text: string) => ({ text, canSync: false });

  if (outOfDate) return off("Compare again to see what is left to sync.");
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
  const work = plannedWork(view);
  if (work.length > 0) return { text: `Will ${joined(work)}.`, canSync: true };
  return off(differs ? "Nothing to sync." : "Everything is already the same.");
}

/** What the folder list says about a row. */
export function rowDescription(row: FolderRowView, alwaysLeftOut: boolean): string {
  if (row.leftOut) return alwaysLeftOut ? "Always left out" : "Left out this time";
  const parts: string[] = [];
  if (row.new > 0) parts.push(`${fmtCount(row.new)} new`);
  if (row.moved > 0) parts.push(`${fmtCount(row.moved)} moved`);
  if (row.changed > 0) parts.push(`${fmtCount(row.changed)} changed`);
  if (row.remove > 0) parts.push(`${fmtCount(row.remove)} to remove`);
  if (row.conflicts > 0) parts.push(plural(row.conflicts, "conflict", "conflicts"));
  if (parts.length === 0) {
    // Folders only matter where no file says what will happen.
    if (row.newFolders > 0) parts.push(plural(row.newFolders, "new folder", "new folders"));
    if (row.removeFolders > 0) parts.push(`${emptyFolders(row.removeFolders)} to remove`);
  }
  if (row.partlyLeftOut) parts.push(parts.length === 0 ? "Some left out" : "some left out");
  return parts.join(", ") || "No changes";
}

/** Why the settings are back to their defaults. The names matter most: files are copied for lack of them. */
export function settingsProblemText(p: SettingsProblem): { strong: string; rest: string } {
  switch (p) {
    case "unreadable":
      return {
        strong: 'Your "Always leave out" names couldn\'t be read',
        rest: ", so they aren't being left out, and the other settings are at their defaults. Another program may be using the settings file.",
      };
    case "damaged":
      return {
        strong: 'Your "Always leave out" list was damaged',
        rest: " and is empty now, and the other settings are back to their defaults. Look through them in Settings.",
      };
  }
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

export function updateFailureText(f: UpdateFailure): string {
  switch (f.type) {
    case "busy":
      return "A transfer is running. Update when it's done.";
    case "download":
      return "Couldn't download the update. Check your internet connection and try again.";
    case "notTrusted":
      return "The download isn't a genuine FastFileSync update, so it wasn't installed.";
    case "install":
      return `Couldn't install the update: ${f.detail}`;
  }
}

export type LargeRemoval = Extract<GuardView, { type: "largeRemoval" }>;

/** The question asked before a large removal. */
export function confirmText(g: LargeRemoval, names: Sides<string>, keepOld = true) {
  const share = `That's ${Math.round((g.count / g.of) * 100)}% of the files there.`;
  if (!keepOld) {
    return {
      title: `Delete ${files(g.count)} from ${names[g.side]} for good?`,
      body: `${share} You can't restore them afterwards.`,
    };
  }
  return {
    title: `Remove ${files(g.count)} from ${names[g.side]}?`,
    body: `${share} They go to the restore folder and can be restored for 30 days.`,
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
      if (category === "remove") return `Replace with a folder on ${names[action.on]}`;
      return `Replace on ${names[action.on]}`;
    case "remove":
      return `Remove from ${names[action.from]}`;
    case "move":
      return `Move on ${names[action.on]}, from ${row.movedFrom ?? "another folder"}`;
    case "moveAway":
      return `Moves to its new place on ${names[action.on]}`;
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

/** The heading of the Syncing screen. `copies` is false when no file is copied. */
export function syncHeading(
  mode: Mode,
  state: RunStateView,
  names: Sides<string>,
  copies = true,
): string {
  switch (state.type) {
    case "connecting":
      return mode === "twoWay" ? "Connecting…" : `Connecting to ${names.right}…`;
    case "running":
      return mode === "twoWay"
        ? `Syncing ${names.left} and ${names.right}`
        : `${copies ? "Copying to" : "Updating"} ${names.right}`;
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
  "FastFileSync couldn't save what was synced, so the next compare may show some of these changes again.";

/**
 * What a sync did, in one line. `past` is for one in the history, whose old
 * files may be gone by now. Without `keepOld` they are gone already, but for
 * `keptAnyway`.
 */
export function doneLine(
  report: { end: RunEndView; counts: DoneCountsView; keptAnyway?: number },
  names: Sides<string>,
  { past = false, keepOld = true } = {},
): string {
  const { copied, replaced, moved, renamed, removed, removedFolders, createdFolders, skipped } =
    report.counts;
  const kept = report.keptAnyway ?? 0;
  const parts: string[] = [];
  /** The first part says what is counted; the rest are bare numbers. */
  const count = (n: number) => (parts.length === 0 ? files(n) : fmtCount(n));
  if (copied > 0) parts.push(`${count(copied)} copied`);
  if (replaced > 0) {
    const restorable = removed === 0 && !past && keepOld ? " (old versions restorable for 30 days)" : "";
    parts.push(`${count(replaced)} replaced${restorable}`);
  }
  if (moved > 0) parts.push(`${count(moved)} moved`);
  if (removed > 0) {
    const fate = keepOld ? " (restorable for 30 days)" : kept > 0 ? "" : " for good";
    parts.push(`${count(removed)} removed${past ? "" : fate}`);
  }
  if (removedFolders > 0) {
    parts.push(`${plural(removedFolders, "empty folder", "empty folders")} removed`);
  }
  // These may be files or folders.
  if (renamed > 0) parts.push(`${plural(renamed, "item", "items")} renamed`);
  // Beside files, the folders made for them say nothing new.
  if (createdFolders > 0 && copied + replaced + moved === 0) {
    parts.push(`${plural(createdFolders, "new folder", "new folders")} created`);
  }
  const list = parts.join(", ");

  switch (report.end.type) {
    case "completed":
      if (list) return `Done. ${list}.`;
      // "Nothing needed copying" would be untrue if files were skipped.
      return skipped > 0
        ? "Done. Nothing was copied."
        : "Done. Nothing needed copying.";
    case "cancelled":
      if (past) return list ? `Cancelled. ${list}.` : "Cancelled before anything was copied.";
      return list ? `Cancelled. ${list} before you stopped.` : "Cancelled before anything was copied.";
    case "diskFull": {
      const full = `Stopped: ${names[report.end.side]} is full.`;
      return list ? `${full} ${list}.` : full;
    }
  }
}

/** After overwriting: the old files that were kept to be safe. */
export const keptAnywayText = (n: number): string | null =>
  n === 0
    ? null
    : `${plural(n, "old file was", "old files were")} kept in the restore folder, to be safe: ${n === 1 ? "it" : "they"} changed after the comparison, or had to be copied instead of moved.`;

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

const SKIP_REASONS: Record<ProblemKind, string> = {
  inUse: "another program is using it",
  accessDenied: "access was denied",
  sourceChanged: "it changed during the sync",
  verifyFailed: "the copy didn't match the original",
  notEmpty: "it still holds files",
  inTheWay: "something with the same name is in the way",
  diskFull: "the disk is full",
  other: "there was an error",
};

/** What the log says about an entry. */
export function logText(row: LogRowView, names: Sides<string>): string {
  const { action, result } = row;
  const on = names[row.to];
  switch (result.type) {
    case "skipped":
      return `Skipped: ${SKIP_REASONS[result.kind]}`;
    case "kept":
      return "Folder kept: it still holds something";
    case "done":
      switch (action) {
        case "copy":
          return `Copied to ${on}`;
        case "replace":
          return `Replaced on ${on}`;
        case "move":
          return `Moved on ${on}${row.movedFrom === null ? "" : `, from ${row.movedFrom}`}`;
        case "remove":
          return `Removed from ${on}`;
        case "removeFolder":
          return `Empty folder removed from ${on}`;
        case "createFolder":
          return `Folder created on ${on}`;
        case "rename":
          return `Renamed on ${on}`;
      }
    case "notDone":
      switch (action) {
        case "copy":
        case "replace":
          return "Not copied";
        case "move":
          return "Not moved";
        case "remove":
        case "removeFolder":
          return "Not removed";
        case "createFolder":
          return "Not created";
        case "rename":
          return "Not renamed";
      }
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

/** What came of "Safely remove"; null once the drive can be unplugged. */
export function ejectProblem(outcome: EjectOutcome, name: string): string | null {
  switch (outcome.type) {
    case "removed":
      return null;
    case "inUse":
      return `Another program is still using ${name}. Close what is open on it, then try again.`;
    case "notRemovable":
      return `Windows can't remove ${name} safely from here. Try the icon in the taskbar.`;
    case "gone":
      return `FastFileSync can't find the folder on ${name} any more. It may be unplugged already.`;
    case "failed":
      return `Couldn't remove ${name}: ${outcome.detail}`;
  }
}

/** A past transfer at a glance: how much it did, and what went wrong. */
export function historySummary(h: HistoryView): { did: string; problem: string | null } {
  const { copied, replaced, moved, removed, renamed, removedFolders, createdFolders, skipped } =
    h.counts;
  const written = copied + replaced;
  const did = (): string => {
    if (written > 0) {
      const size = h.bytesCopied === null ? "" : `${fmtBytes(h.bytesCopied)}, `;
      const also = moved > 0 ? `, ${fmtCount(moved)} moved` : "";
      return `${size}${files(written)}${also}`;
    }
    if (moved > 0) return `${files(moved)} moved`;
    if (removed > 0) return `${files(removed)} removed`;
    if (renamed > 0) return `${plural(renamed, "item", "items")} renamed`;
    if (removedFolders + createdFolders > 0) return "Only folders";
    return "Nothing copied";
  };
  const problem = (): string | null => {
    if (h.end.type === "diskFull") return `${h[h.end.side].device.name} was full`;
    if (h.end.type === "cancelled") return "Cancelled";
    return skipped > 0 ? plural(skipped, "problem", "problems") : null;
  };
  return { did: did(), problem: problem() };
}

export const RECENT_PROBLEM =
  "This transfer couldn't be saved in Recent, so what you leave out may not be remembered.";

// The demo's file list: 100,000 files, each made when its page is asked for.
import type { ActionView } from "../bindings/ActionView";
import type { Category } from "../bindings/Category";
import type { ItemPage } from "../bindings/ItemPage";
import type { ItemQueryView } from "../bindings/ItemQueryView";
import type { ItemRowView } from "../bindings/ItemRowView";

const COUNT = 100_000;
const FOLDERS = ["assets\\img", "assets\\video", "docs", "src\\components", "src\\lib"];
const NAMES = ["hero-banner", "intro", "brief", "Button", "format"];
const EXTENSIONS = ["png", "mp4", "docx", "tsx", "ts"];
const CHANGES: Category[] = ["new", "changed", "replacesNewer", "remove", "leftAlone"];

const ACTIONS: Partial<Record<Category, ActionView>> = {
  new: { type: "copy", to: "right" },
  changed: { type: "replace", on: "right" },
  replacesNewer: { type: "replace", on: "right" },
  remove: { type: "remove", from: "right" },
};

const PER_FOLDER = COUNT / FOLDERS.length;
const folderOf = (i: number) => Math.floor(i / PER_FOLDER);
const pathOf = (i: number) => {
  const f = folderOf(i);
  return `${FOLDERS[f]}\\${NAMES[f]}-${String(i).padStart(6, "0")}.${EXTENSIONS[f]}`;
};
const keyOf = (path: string) => path.replaceAll("\\", "/").toLowerCase();
const sizeOf = (i: number) => 4_000 + ((i * 7919) % 90_000_000);

/** Whether `key` or a folder above it is left out. */
const isOut = (key: string, leftOut: ReadonlySet<string>) =>
  key.split("/").some((_, i, parts) => leftOut.has(parts.slice(0, i + 1).join("/")));

function file(i: number, categories: Category[], leftOut: ReadonlySet<string>): ItemRowView {
  const path = pathOf(i);
  const key = keyOf(path);
  const category = categories[i % categories.length];
  const included = !isOut(key, leftOut);
  const meta = (days: number) => ({
    size: sizeOf(i),
    modifiedMs: Date.now() - days * 86_400_000 - (i % 1440) * 60_000,
  });
  return {
    path,
    key,
    kind: "file",
    movedFrom: null,
    category,
    action: (included && ACTIONS[category]) || { type: "nothing" },
    note: category === "replacesNewer" ? { type: "replacesNewer" } : null,
    resolution: null,
    included,
    folderLeftOut: isOut(key.slice(0, key.lastIndexOf("/")), leftOut),
    left: category === "remove" ? null : meta(3 + (i % 20)),
    right: category === "new" ? null : meta(30 + (i % 200)),
    depth: path.split("\\").length - 1,
    parent: null,
    folder: null,
  };
}

/** A folder that is on both sides, with the files in it. */
function folder(path: string, files: number[], open: boolean, leftOut: ReadonlySet<string>) {
  const key = keyOf(path);
  const above = key.slice(0, Math.max(0, key.lastIndexOf("/")));
  const included = !isOut(key, leftOut);
  const kept = files.filter((i) => !isOut(keyOf(pathOf(i)), leftOut));
  const counted = kept.length > 0 ? kept : files;
  const row: ItemRowView = {
    path,
    key,
    kind: "dir",
    movedFrom: null,
    category: "same",
    action: { type: "nothing" },
    note: null,
    resolution: null,
    included,
    folderLeftOut: isOut(above, leftOut),
    left: { size: 0, modifiedMs: 0 },
    right: { size: 0, modifiedMs: 0 },
    depth: path.split("\\").length - 1,
    parent: null,
    folder: {
      open,
      matches: false,
      files: counted.length,
      folders: 0,
      bytes: counted.reduce((sum, i) => sum + sizeOf(i), 0),
      partlyLeftOut: included && kept.length < files.length,
    },
  };
  return row;
}

export function demoItems(q: ItemQueryView, leftOut: ReadonlySet<string>): ItemPage {
  const categories = q.categories.length > 0 ? q.categories : CHANGES;
  const needle = q.search.toLowerCase();
  const inFolder = FOLDERS.map((_, f) =>
    Array.from({ length: PER_FOLDER }, (_, i) => f * PER_FOLDER + i).filter((i) =>
      keyOf(pathOf(i)).includes(needle),
    ),
  );
  const isOpen = (path: string) => q.open !== q.toggled.includes(keyOf(path));

  const rows: ItemRowView[] = [];
  let total = 0;
  const add = (parent: number | null, make: () => ItemRowView) => {
    if (total >= q.offset && rows.length < q.limit) rows.push({ ...make(), parent });
    return total++;
  };
  for (const top of new Set(FOLDERS.map((path) => path.split("\\")[0]))) {
    const under = FOLDERS.flatMap((path, f) =>
      path.split("\\")[0] === top && inFolder[f].length > 0 ? [f] : [],
    );
    if (under.length === 0) continue;
    const all = under.flatMap((f) => inFolder[f]);
    const topRow = add(null, () => folder(top, all, isOpen(top), leftOut));
    if (!isOpen(top)) continue;
    for (const f of under) {
      let parent = topRow;
      if (FOLDERS[f] !== top) {
        const open = isOpen(FOLDERS[f]);
        parent = add(topRow, () => folder(FOLDERS[f], inFolder[f], open, leftOut));
        if (!open) continue;
      }
      for (const i of inFolder[f]) add(parent, () => file(i, categories, leftOut));
    }
  }
  return { rows, total, found: inFolder.reduce((n, files) => n + files.length, 0) };
}

// The demo's file list: 100,000 items, each made when its page is asked for.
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

const pathOf = (i: number) => {
  const f = Math.floor((i * FOLDERS.length) / COUNT);
  return `${FOLDERS[f]}\\${NAMES[f]}-${String(i).padStart(6, "0")}.${EXTENSIONS[f]}`;
};
const keyOf = (path: string) => path.replaceAll("\\", "/").toLowerCase();

function row(i: number, categories: Category[], leftOut: ReadonlySet<string>): ItemRowView {
  const path = pathOf(i);
  const key = keyOf(path);
  const category = categories[i % categories.length];
  const included = !leftOut.has(key);
  const meta = (days: number) => ({
    size: 4_000 + ((i * 7919) % 90_000_000),
    modifiedMs: Date.now() - days * 86_400_000 - (i % 1440) * 60_000,
  });
  return {
    path,
    key,
    kind: "file",
    category,
    action: (included && ACTIONS[category]) || { type: "nothing" },
    note: category === "replacesNewer" ? { type: "replacesNewer" } : null,
    resolution: null,
    included,
    left: category === "remove" ? null : meta(3 + (i % 20)),
    right: category === "new" ? null : meta(30 + (i % 200)),
  };
}

export function demoItems(q: ItemQueryView, leftOut: ReadonlySet<string>): ItemPage {
  const categories = q.categories.length > 0 ? q.categories : CHANGES;
  const needle = q.search.toLowerCase();
  const rows: ItemRowView[] = [];
  let total = needle ? 0 : COUNT;
  const add = (i: number) => rows.push(row(i, categories, leftOut));
  if (!needle) {
    for (let i = q.offset; i < Math.min(COUNT, q.offset + q.limit); i++) add(i);
  } else {
    for (let i = 0; i < COUNT; i++) {
      if (!keyOf(pathOf(i)).includes(needle)) continue;
      if (total >= q.offset && rows.length < q.limit) add(i);
      total++;
    }
  }
  return { rows, total };
}

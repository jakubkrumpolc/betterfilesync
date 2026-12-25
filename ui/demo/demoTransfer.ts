// The demo's sync: 1,191 files, worked through in order.
import type { LiveFolderPage } from "../bindings/LiveFolderPage";
import type { LiveFolderView } from "../bindings/LiveFolderView";
import type { LogPage } from "../bindings/LogPage";
import type { LogQuery } from "../bindings/LogQuery";
import type { LogRowView } from "../bindings/LogRowView";
import type { SpeedView } from "../bindings/SpeedView";

/** Folder, name, extension, files, bytes in all. */
const GROUPS: [string, string, string, number, number][] = [
  ["assets\\img\\icons", "icon", "svg", 212, 9e6],
  ["assets\\img", "photo", "jpg", 250, 2.7e9],
  ["assets\\video", "clip", "mp4", 112, 14.2e9],
  ["docs\\2025", "report", "pdf", 210, 120e6],
  ["docs", "note", "docx", 180, 90e6],
  ["src\\components", "Part", "tsx", 140, 700e3],
  ["src", "util", "ts", 81, 1.18e9],
  ["", "Readme", "md", 6, 2e6],
];

const files: LogRowView[] = GROUPS.flatMap(([folder, name, extension, count, bytes]) =>
  Array.from({ length: count }, (_, i): LogRowView => {
    const removed = folder === "docs" && i < 6;
    return {
      path: `${folder && `${folder}\\`}${name}-${String(i + 1).padStart(3, "0")}.${extension}`,
      movedFrom: folder === "src" && i % 5 === 0 ? `old\\${name}-${i + 1}.${extension}` : null,
      action: removed
        ? "remove"
        : folder === "src" && i % 5 === 0
          ? "move"
          : i % 9 === 4
            ? "replace"
            : "copy",
      to: "right",
      size: removed ? null : Math.round((bytes / count) * (0.5 + ((i * 37) % 100) / 100)),
      result:
        folder === "assets\\video" && i < 7
          ? { type: "skipped", kind: "inUse", detail: "The process cannot access the file." }
          : { type: "done" },
    };
  }),
);

/** How much of it is through, from 0 to 1. */
let through = 0.48;
export function setThrough(part: number) {
  through = part;
}
const ended = () => Math.floor(files.length * through);

const TOP = ["assets", "docs", "src"];
const INSIDE: Record<string, string[]> = {
  assets: ["assets\\img", "assets\\video"],
  "assets\\img": ["assets\\img\\icons"],
  docs: ["docs\\2025"],
  src: ["src\\components"],
};

function folder(path: string, level: number, loose: boolean, open: boolean): LiveFolderView {
  const is = (f: LogRowView) => {
    const parent = f.path.slice(0, Math.max(0, f.path.lastIndexOf("\\")));
    return loose ? parent === path : f.path.startsWith(`${path}\\`);
  };
  const all = files.filter(is);
  const done = files.slice(0, ended()).filter(is);
  const bytes = (rows: LogRowView[]) => rows.reduce((sum, f) => sum + (f.size ?? 0), 0);
  const written = done.filter((f) => f.result.type === "done");
  return {
    path,
    name: loose ? "" : path.slice(path.lastIndexOf("\\") + 1),
    level,
    looseFiles: loose,
    hasSubfolders: !loose && path in INSIDE,
    open,
    files: all.length,
    filesDone: done.length,
    bytes: bytes(all),
    bytesDone: bytes(written),
    problems: done.length - written.length,
    state: done.length === 0 ? "waiting" : done.length === all.length ? "done" : "running",
  };
}

export function demoFolders(expanded: string[], offset: number, limit: number): LiveFolderPage {
  const rows: LiveFolderView[] = [];
  const add = (paths: string[], parent: string, level: number) => {
    for (const path of paths) {
      const open = path in INSIDE && expanded.includes(path);
      rows.push(folder(path, level, false, open));
      if (open) add(INSIDE[path], path, level + 1);
    }
    const loose = folder(parent, level, true, false);
    if (loose.files > 0) rows.push(loose);
  };
  add(TOP, "", 1);
  return { rows: rows.slice(offset, offset + limit), total: rows.length };
}

export function demoLog(q: LogQuery): LogPage {
  const log = files.slice(0, ended());
  const problems = log.filter((f) => f.result.type === "skipped");
  const needle = q.search.toLowerCase();
  const pool = q.filter === "all" ? log : q.filter === "problems" ? problems : [];
  const found = pool.filter((f) => f.path.toLowerCase().includes(needle));
  const offset = q.offset ?? Math.max(0, found.length - q.limit);
  return {
    offset,
    rows: found.slice(offset, offset + q.limit),
    total: found.length,
    problems: problems.length,
    notDone: 0,
  };
}

export function demoSpeed(): SpeedView {
  const wave = (i: number) => 104 + 14 * Math.sin(i / 5) + 9 * Math.sin(i / 1.7) - (i % 23 === 9 ? 48 : 0);
  const buckets = Math.round(82 * through);
  return { bucketSeconds: 2, bytes: Array.from({ length: buckets }, (_, i) => wave(i) * 2e6) };
}

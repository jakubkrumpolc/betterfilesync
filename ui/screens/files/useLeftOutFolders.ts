import { useEffect, useReducer, useRef } from "react";
import { useApi } from "../../api";
import type { FolderRowView } from "../../bindings/FolderRowView";
import type { ItemRowView } from "../../bindings/ItemRowView";

type Answers = Map<string, FolderRowView[] | "failed">;
type Store = { version: unknown; answers: Answers; old: Answers; pending: Set<string> };

const parentKey = (row: ItemRowView) => row.key.slice(0, Math.max(0, row.key.lastIndexOf("/")));
/** The folder whose rows list the row's folder. */
const grandparent = (row: ItemRowView) => row.path.split("\\").slice(0, -2).join("\\");
/** Only an item that isn't included, and has a folder above it, can be held back by one. */
const inQuestion = (row: ItemRowView) => !row.included && parentKey(row) !== "";

/**
 * Whether a row is left out because a folder above it is, which ticking the
 * row can't undo. The row itself doesn't say, but the folder rows do:
 * `leftOut` there covers every folder above.
 */
export function useLeftOutFolders(rows: ItemRowView[], version: unknown) {
  const api = useApi();
  const [, render] = useReducer((n: number) => n + 1, 0);
  const ref = useRef<Store | null>(null);
  const last = ref.current;
  if (last === null || last.version !== version) {
    ref.current = {
      version,
      answers: new Map(),
      old: last === null ? new Map() : new Map([...last.old, ...last.answers]),
      pending: new Set(),
    };
  }
  const store = ref.current!;

  useEffect(() => {
    for (const row of rows.filter(inQuestion)) {
      const folder = grandparent(row);
      if (store.answers.has(folder) || store.pending.has(folder)) continue;
      store.pending.add(folder);
      const settle = (answer: FolderRowView[] | "failed") => {
        if (ref.current !== store) return;
        store.answers.set(folder, answer);
        render();
      };
      api.folderRows(folder).then(settle, (error) => {
        console.error("FileSync: could not read a folder", error);
        settle("failed");
      });
    }
  });

  return (row: ItemRowView): "yes" | "no" | "checking" => {
    if (!inQuestion(row)) return "no";
    const folder = grandparent(row);
    const answer = store.answers.get(folder) ?? store.old.get(folder);
    if (answer === undefined) return "checking";
    if (answer === "failed") return "no";
    const parent = answer.find((r) => !r.looseFiles && r.key === parentKey(row));
    return parent?.leftOut ? "yes" : "no";
  };
}

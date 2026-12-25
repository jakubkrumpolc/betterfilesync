import { useReducer, useRef } from "react";
import { useApi } from "../../api";
import type { Category } from "../../bindings/Category";
import type { ItemRowView } from "../../bindings/ItemRowView";

export const PAGE_SIZE = 200;
/** A screen shows at most two pages. More at once would only queue behind them. */
const AT_ONCE = 2;

/** Which folders are open: all or none, except those whose key is in `toggled`. */
export type Folds = { open: boolean; toggled: string[] };

/** The pages of one list: one filter and search, at one state of the selection and folders. */
type Store = {
  query: string;
  folds: Folds;
  version: unknown;
  pages: Map<number, ItemRowView[]>;
  /** The same list's rows before the selection or a folder changed, shown until new ones come. */
  old: Map<number, ItemRowView[]>;
  total: number | null;
  found: number | null;
  pending: Set<number>;
  failed: Set<number>;
};

/**
 * The rows of the file list, fetched a page at a time. An answer belongs to
 * the list that asked for it: after another filter, search, compare, change of
 * the selection (`version`) or opened or closed folder, it is dropped.
 */
export function useItemPages(
  categories: Category[],
  search: string,
  folds: Folds,
  version: unknown,
) {
  const api = useApi();
  const [, render] = useReducer((n: number) => n + 1, 0);
  const query = JSON.stringify([categories, search]);
  const ref = useRef<Store | null>(null);
  const last = ref.current;
  if (
    last === null ||
    last.query !== query ||
    last.folds !== folds ||
    last.version !== version
  ) {
    const same = last !== null && last.query === query;
    ref.current = {
      query,
      folds,
      version,
      pages: new Map(),
      old: same ? new Map([...last.old, ...last.pages]) : new Map(),
      total: same ? last.total : null,
      found: same ? last.found : null,
      pending: new Set(),
      failed: new Set(),
    };
  }
  const store = ref.current!;

  /** Asks for those of `wanted` that are neither here nor on their way. */
  const load = (wanted: Iterable<number>) => {
    for (const n of wanted) {
      if (store.pending.size >= AT_ONCE) return;
      if (store.pages.has(n) || store.pending.has(n) || store.failed.has(n)) continue;
      store.pending.add(n);
      const settle = (apply: () => void) => {
        if (ref.current !== store) return;
        store.pending.delete(n);
        apply();
        render();
      };
      const page = { offset: n * PAGE_SIZE, limit: PAGE_SIZE };
      api.queryItems({ categories, search, ...folds, ...page }).then(
        ({ rows, total, found }) =>
          settle(() => {
            store.pages.set(n, rows);
            store.total = total;
            store.found = found;
          }),
        (error) =>
          settle(() => {
            console.error("FastFileSync: could not list the files", error);
            // Not asked for again until "Try again"; old rows would be wrong.
            store.failed.add(n);
            store.old.delete(n);
          }),
      );
    }
  };

  return {
    /** Rows in the list. */
    total: store.total,
    /** Matching items, in closed folders too. */
    found: store.found,
    failed: store.failed.size > 0,
    row(index: number): ItemRowView | undefined {
      const n = Math.floor(index / PAGE_SIZE);
      return (store.pages.get(n) ?? store.old.get(n))?.[index % PAGE_SIZE];
    },
    load,
    retry() {
      store.failed.clear();
      render();
    },
  };
}

import { useReducer, useRef } from "react";
import { useApi } from "../../api";
import type { Category } from "../../bindings/Category";
import type { ItemRowView } from "../../bindings/ItemRowView";

export const PAGE_SIZE = 200;
/** A screen shows at most two pages. More at once would only queue behind them. */
const AT_ONCE = 2;

/** The pages of one list: one filter and search, at one state of the selection. */
type Store = {
  query: string;
  version: unknown;
  pages: Map<number, ItemRowView[]>;
  /** The same list's rows before the selection changed, shown until new ones come. */
  old: Map<number, ItemRowView[]>;
  total: number | null;
  pending: Set<number>;
  failed: Set<number>;
};

/**
 * The rows of the file list, fetched a page at a time. An answer belongs to
 * the list that asked for it: after another filter, search, compare or change
 * of the selection (`version`), it is dropped.
 */
export function useItemPages(categories: Category[], search: string, version: unknown) {
  const api = useApi();
  const [, render] = useReducer((n: number) => n + 1, 0);
  const query = JSON.stringify([categories, search]);
  const ref = useRef<Store | null>(null);
  const last = ref.current;
  if (last === null || last.query !== query || last.version !== version) {
    const same = last !== null && last.query === query;
    ref.current = {
      query,
      version,
      pages: new Map(),
      old: same ? new Map([...last.old, ...last.pages]) : new Map(),
      total: same ? last.total : null,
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
      api.queryItems({ categories, search, offset: n * PAGE_SIZE, limit: PAGE_SIZE }).then(
        ({ rows, total }) =>
          settle(() => {
            store.pages.set(n, rows);
            store.total = total;
          }),
        (error) =>
          settle(() => {
            console.error("FileSync: could not list the files", error);
            // Not asked for again until "Try again"; old rows would be wrong.
            store.failed.add(n);
            store.old.delete(n);
          }),
      );
    }
  };

  return {
    total: store.total,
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

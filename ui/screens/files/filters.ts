import type { Category } from "../../bindings/Category";
import type { CompareView } from "../../bindings/CompareView";
import { sideNames } from "../../state";

export type Filter = { label: string; categories: Category[] };

/** The filter chips that apply to this compare; the shown one stays. */
export function filtersFor(view: CompareView, shown: Category[]): Filter[] {
  const names = sideNames(view);
  const all: (Filter & { applies?: boolean })[] = [
    { label: "Changes", categories: [] },
    { label: "New", categories: ["new"] },
    { label: "Moved", categories: ["moved"], applies: view.review.totals.moved.files > 0 },
    { label: "Changed", categories: ["changed", "replacesNewer"] },
    { label: "Remove", categories: ["remove"] },
    { label: "Conflicts", categories: ["conflict"], applies: view.mode === "twoWay" },
    {
      label: `Deleted on ${names.right}`,
      categories: ["deletedOnRight"],
      applies: view.review.deletedOnRight > 0,
    },
    { label: "Left alone", categories: ["leftAlone"] },
    { label: "Skipped", categories: ["skipped"] },
    { label: "Same", categories: ["same"] },
  ];
  return all.filter((f) => f.applies !== false || isShown(f, shown));
}

/** `shown` can be part of a chip's categories: Review opens only the newer files. */
export function isShown(filter: Filter, shown: Category[]): boolean {
  if (shown.length === 0) return filter.categories.length === 0;
  return shown.every((c) => filter.categories.includes(c));
}

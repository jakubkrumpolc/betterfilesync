import { defaultRangeExtractor, type Range, useVirtualizer } from "@tanstack/react-virtual";
import {
  type Dispatch,
  type KeyboardEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useApi } from "../../api";
import type { CompareView } from "../../bindings/CompareView";
import type { ItemRowView } from "../../bindings/ItemRowView";
import { Banner, Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { plural } from "../../lib/format";
import { type Action, type AppState, sideNames, type View } from "../../state";
import { resolveRow, tickRow } from "./changes";
import FileRow, { ROW_HEIGHT } from "./FileRow";
import "./files.css";
import { filtersFor, isShown } from "./filters";
import { PAGE_SIZE, useItemPages } from "./useItemPages";
import { useLeftOutFolders } from "./useLeftOutFolders";

const SEARCH_DELAY_MS = 200;
const OVERSCAN = 10;
/** Room a row's menu needs below it. */
const MENU_HEIGHT = 160;

export default function FileList(p: {
  state: AppState;
  view: CompareView;
  preset: Extract<View, { name: "files" }>;
  dispatch: Dispatch<Action>;
}) {
  const { state, view, preset, dispatch } = p;
  const api = useApi();
  const names = sideNames(view);
  const [categories, setCategories] = useState(preset.categories);
  const [text, setText] = useState("");
  const [search, setSearch] = useState("");

  // `view` is a new object after a compare and after every answered change of
  // the selection, so rows fetched for an earlier one are never kept.
  const pages = useItemPages(categories, search, view);
  const count = pages.total ?? 0;

  /** The row the keyboard is on; it stays mounted when scrolled away. */
  const [active, setActive] = useState<number | null>(null);
  const activeIndex = active === null || count === 0 ? null : Math.min(active, count - 1);
  const rangeExtractor = useCallback(
    (range: Range) => {
      const shown = defaultRangeExtractor(range);
      if (activeIndex === null || shown.includes(activeIndex)) return shown;
      return [...shown, activeIndex].sort((a, b) => a - b);
    },
    [activeIndex],
  );
  const scroller = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: OVERSCAN,
    initialRect: { width: 1000, height: 600 },
    rangeExtractor,
  });
  const items = virtualizer.getVirtualItems();
  const { startIndex = 0, endIndex = 0 } = virtualizer.range ?? {};

  // Pages for what is in view; the active row, when scrolled away, is not.
  const wanted = new Set(
    items
      .filter((i) => i.index >= startIndex - OVERSCAN && i.index <= endIndex + OVERSCAN)
      .map((i) => Math.floor(i.index / PAGE_SIZE)),
  );
  if (pages.total === null) wanted.add(0);
  useEffect(() => pages.load(wanted));

  const covered = useLeftOutFolders(
    items.map((i) => pages.row(i.index)).filter((r): r is ItemRowView => r !== undefined),
    view,
  );

  /** For another filter or search. */
  const toTop = () => {
    setActive(null);
    virtualizer.scrollToOffset(0);
  };
  useEffect(() => {
    // Keys are slash-separated, and the search is over keys.
    const next = text.replaceAll("\\", "/");
    if (next === search) return;
    const timer = setTimeout(() => {
      setSearch(next);
      toTop();
    }, SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
    // Only another keystroke restarts the wait, never a mere re-render.
  }, [text]);

  const elements = useRef(new Map<number, HTMLDivElement>());
  /** The row, or control in one, that last had the focus. */
  const focused = useRef<Element | null>(null);
  /** A row to focus once it is mounted, if the focus is still where it was. */
  const toFocus = useRef<{ index: number; from: Element | null } | null>(null);
  const chips = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    // Only a removal loses the focus; the user may put it down on purpose.
    const lost =
      focused.current?.isConnected === false && document.activeElement === document.body;
    const asked = toFocus.current;
    toFocus.current = null;
    // The user may have moved on since: then the request no longer counts.
    const stillThere =
      asked !== null &&
      (document.activeElement === asked.from ||
        (asked.from?.isConnected === false && document.activeElement === document.body));
    const target = stillThere ? asked.index : lost ? activeIndex : null;
    if (target !== null) {
      elements.current.get(target)?.focus({ preventScroll: true });
    } else if (lost && pages.total === 0) {
      chips.current?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus();
    }
  });

  const tick = (row: ItemRowView, checked: boolean) =>
    tickRow(api, dispatch, state, row, checked);

  // `row` and `rowCovered` are what is on screen. The page store can be ahead
  // of it, and a key must never act on a file the user can't see yet.
  const onKeyDown = (
    index: number,
    row: ItemRowView | undefined,
    rowCovered: "yes" | "no" | "checking",
  ) => (e: KeyboardEvent<HTMLDivElement>) => {
    // A menu inside the row has used the key.
    if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey) return;
    const perScreen = Math.max(1, endIndex - startIndex);
    const moves: Record<string, number> = {
      ArrowUp: index - 1,
      ArrowDown: index + 1,
      PageUp: index - perScreen,
      PageDown: index + perScreen,
      Home: 0,
      End: count - 1,
    };
    if (e.key in moves) {
      const to = Math.max(0, Math.min(moves[e.key], count - 1));
      // A mounted row takes the focus now: nothing may render again to do it.
      const mounted = elements.current.get(to);
      if (mounted) mounted.focus({ preventScroll: true });
      else toFocus.current = { index: to, from: document.activeElement };
      setActive(to);
      virtualizer.scrollToIndex(to);
    } else if (e.key === " " && e.target === e.currentTarget) {
      // Nothing is ticked out of sight.
      virtualizer.scrollToIndex(index);
      if (row && !e.repeat && row.category !== "skipped" && rowCovered === "no") {
        tick(row, !row.included);
      }
    } else return;
    e.preventDefault();
  };

  const filters = filtersFor(view, categories);
  const title = categories.join() === preset.categories.join() ? preset.title : "All files";
  const tabStop = activeIndex ?? startIndex;
  const viewport = virtualizer.scrollRect?.height ?? 0;
  const scrolled = virtualizer.scrollOffset ?? 0;

  return (
    <div className="files">
      <header className="files-head">
        <button
          type="button"
          className="back"
          aria-label="Back"
          onClick={() => dispatch({ type: "goTo", view: { name: "compare" } })}
        >
          <Icon name="back" />
        </button>
        <h1>{title}</h1>
        <span className="files-count">
          {pages.total !== null && plural(pages.total, "item", "items")}
        </span>
      </header>

      {state.banner !== null && (
        <Banner text={state.banner} onClose={() => dispatch({ type: "setBanner", text: null })} />
      )}

      <div className="files-tools">
        <div className="chips" role="group" aria-label="Filter" ref={chips}>
          {filters.map((f) => (
            <button
              key={f.label}
              type="button"
              className="chip"
              aria-pressed={isShown(f, categories)}
              onClick={() => {
                setCategories(f.categories);
                toTop();
              }}
            >
              {f.label}
            </button>
          ))}
        </div>
        <label className="search">
          <Icon name="search" />
          <input
            type="search"
            placeholder="Search by name"
            aria-label="Search by name"
            spellCheck={false}
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
        </label>
      </div>

      {pages.failed && (
        <div className="files-failed" role="alert">
          <Icon name="warning" />
          <span>Couldn't load the files.</span>
          <Button variant="secondary" onClick={pages.retry}>
            Try again
          </Button>
        </div>
      )}

      <div
        className="file-grid"
        role="grid"
        aria-label={title}
        aria-rowcount={pages.total === null ? -1 : count + 1}
      >
        <div role="rowgroup" className="file-head">
          <div role="row" aria-rowindex={1} className="file-cols">
            <span role="columnheader" aria-label="Included" />
            <span role="columnheader">Name</span>
            <span role="columnheader">Folder</span>
            <span role="columnheader">Action</span>
            <span role="columnheader" className="file-size">
              Size
            </span>
            <span role="columnheader">Modified on {names.left}</span>
            <span role="columnheader">Modified on {names.right}</span>
          </div>
        </div>
        <div
          role="rowgroup"
          className="file-scroll"
          ref={scroller}
          // Not a Tab stop of its own: the rows are.
          tabIndex={-1}
          onFocus={(e) => {
            focused.current = e.target;
          }}
        >
          <div role="presentation" style={{ height: virtualizer.getTotalSize() }}>
            {items.map((item) => {
              const row = pages.row(item.index);
              const rowCovered = row ? covered(row) : "no";
              return (
                <FileRow
                  key={item.index}
                  index={item.index}
                  top={item.start}
                  row={row}
                  failed={pages.failed}
                  names={names}
                  twoWay={view.mode === "twoWay"}
                  covered={rowCovered}
                  tabIndex={item.index === tabStop ? 0 : -1}
                  low={
                    item.end - scrolled > viewport - MENU_HEIGHT &&
                    item.start - scrolled > MENU_HEIGHT
                  }
                  register={(el) => {
                    if (el) elements.current.set(item.index, el);
                    else elements.current.delete(item.index);
                  }}
                  onFocus={() => setActive(item.index)}
                  onKeyDown={onKeyDown(item.index, row, rowCovered)}
                  onTick={(checked) => row && tick(row, checked)}
                  onResolve={(resolution) =>
                    row && resolveRow(api, dispatch, state, row, resolution)
                  }
                />
              );
            })}
          </div>
        </div>
        {pages.total === 0 && <p className="files-none">No files match.</p>}
        {pages.total === null && !pages.failed && <p className="files-none">Loading…</p>}
      </div>
    </div>
  );
}

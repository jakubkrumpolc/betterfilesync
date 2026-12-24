import { useVirtualizer } from "@tanstack/react-virtual";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { fmtCount } from "../../lib/format";
import type { LiveRows, Page } from "./useLiveRows";

const OVERSCAN = 10;
/**
 * A browser's boxes end at 33 million pixels of the display, which may have
 * four for each of ours. Of a longer list only the end is there.
 */
const MAX_ROWS = 250_000;
/** Rows leave at the start this many at a time, so that the list rarely moves. */
const SKIP_STEP = 50_000;

/** A table over [`useLiveRows`] that only makes the rows in view. */
export default function LiveTable<P extends Page>(p: {
  label: string;
  /** The class with the columns' widths. */
  columns: string;
  heads: string[];
  rowHeight: number;
  list: LiveRows<P>;
  /** Rows are added at the end, and the end stays in view until scrolled away. */
  follow: boolean;
  /** Another value is another list: it starts at its beginning, or its end. */
  listKey: string;
  empty: string;
  /** Said when the list is too long to show all of it. */
  cutHint?: string;
  /** The row's cells. */
  cells(row: P["rows"][number]): ReactNode;
  onRowClick?(row: P["rows"][number]): void;
}) {
  const { page, failed, show, retry } = p.list;
  const total = page?.total ?? 0;
  const skipped = Math.ceil(Math.max(0, total - MAX_ROWS) / SKIP_STEP) * SKIP_STEP;
  const listed = total - skipped;
  const scroller = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: listed,
    getScrollElement: () => scroller.current,
    estimateSize: () => p.rowHeight,
    overscan: OVERSCAN,
    initialRect: { width: 1000, height: 600 },
  });

  const [atEnd, setAtEnd] = useState(true);
  const following = p.follow && atEnd;
  const shownKey = useRef(p.listKey);
  useLayoutEffect(() => {
    if (shownKey.current === p.listKey) return;
    shownKey.current = p.listKey;
    setAtEnd(true);
    if (!p.follow) scroller.current!.scrollTop = 0;
  }, [p.listKey, p.follow]);
  useLayoutEffect(() => {
    if (following) scroller.current!.scrollTop = scroller.current!.scrollHeight;
  }, [following, total]);
  const lastSkipped = useRef({ key: p.listKey, skipped });
  useLayoutEffect(() => {
    const before = lastSkipped.current;
    lastSkipped.current = { key: p.listKey, skipped };
    if (following || before.key !== p.listKey) return;
    // What is in view stays there.
    scroller.current!.scrollTop -= (skipped - before.skipped) * p.rowHeight;
  }, [following, skipped, p.listKey, p.rowHeight]);

  const first = skipped + (virtualizer.range?.startIndex ?? 0);
  const last = skipped + (virtualizer.range?.endIndex ?? Math.ceil(600 / p.rowHeight));
  useLayoutEffect(
    () => show({ first: following ? null : first, count: last - first + 1 }),
    [show, following, first, last],
  );

  return (
    <div className="live-table">
      {failed && (
        <div className="live-failed" role="alert">
          <Icon name="warning" />
          <span>Couldn't load the list.</span>
          <Button variant="secondary" onClick={retry}>
            Try again
          </Button>
        </div>
      )}
      {skipped > 0 && (
        <p className="live-cut">
          Only the last {fmtCount(listed)} of {fmtCount(total)} are listed. {p.cutHint}
        </p>
      )}
      <div
        role="table"
        aria-label={p.label}
        aria-rowcount={page === null ? -1 : total + 1}
        className="live-grid"
      >
        <div role="rowgroup" className="live-head">
          <div role="row" aria-rowindex={1} className={p.columns}>
            {p.heads.map((head) => (
              <span key={head} role="columnheader">
                {head}
              </span>
            ))}
          </div>
        </div>
        <div
          role="rowgroup"
          className="live-scroll"
          ref={scroller}
          // So that the arrow keys and Page Down can scroll it.
          tabIndex={0}
          onScroll={(e) => {
            const el = e.currentTarget;
            setAtEnd(el.scrollHeight - el.scrollTop - el.clientHeight < p.rowHeight);
          }}
        >
          <div role="presentation" style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((item) => {
              const index = skipped + item.index;
              const row = page?.rows[index - page.offset];
              return (
                <div
                  key={index}
                  role="row"
                  aria-rowindex={index + 2}
                  className={`live-row ${p.columns}`}
                  style={{ top: item.start, height: p.rowHeight }}
                  onClick={row !== undefined && p.onRowClick ? () => p.onRowClick!(row) : undefined}
                >
                  {row !== undefined && p.cells(row)}
                </div>
              );
            })}
          </div>
        </div>
        {total === 0 && !failed && (
          <p className="live-none">{page === null ? "Loading…" : p.empty}</p>
        )}
      </div>
    </div>
  );
}

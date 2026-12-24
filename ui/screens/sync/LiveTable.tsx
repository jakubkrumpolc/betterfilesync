import { useVirtualizer } from "@tanstack/react-virtual";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import type { LiveRows, Page } from "./useLiveRows";

const OVERSCAN = 10;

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
  /** The row's cells. */
  cells(row: P["rows"][number]): ReactNode;
  onRowClick?(row: P["rows"][number]): void;
}) {
  const { page, failed, show, retry } = p.list;
  const total = page?.total ?? 0;
  const scroller = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: total,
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

  const first = virtualizer.range?.startIndex ?? 0;
  const last = virtualizer.range?.endIndex ?? Math.ceil(600 / p.rowHeight);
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
              const row = page?.rows[item.index - page.offset];
              return (
                <div
                  key={item.index}
                  role="row"
                  aria-rowindex={item.index + 2}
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

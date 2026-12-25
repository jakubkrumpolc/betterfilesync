import { useCallback, useEffect, useRef, useState } from "react";

/** How often the rows are asked for again while the sync runs. */
const EVERY_MS = 500;
/** Rows kept ready above and below the ones in view. */
const MARGIN = 40;

export type Page = {
  /** Where the first of `rows` is in the whole list. */
  offset: number;
  rows: unknown[];
  total: number;
};

/** The rows in view; `first` is null for the newest ones, wherever they are. */
type Wanted = { first: number | null; count: number };

type Source<P extends Page> = {
  /** `offset` is null for the newest rows. */
  ask(offset: number | null, limit: number): Promise<P>;
  /** Changes with whatever `ask` asks for besides the place in the list. */
  key: string;
  live: boolean;
};

export type LiveRows<P extends Page> = {
  page: P | null;
  failed: boolean;
  /** Says which rows are in view, and fetches them if they are missing. */
  show(wanted: Wanted): void;
  retry(): void;
};

/**
 * The rows in view of a list that lives in the backend and grows there.
 * While `live` they are asked for again and again, never two requests at
 * once; when that ends they are asked for one last time. The old rows stay
 * until the new ones come, and an answer to an older question is dropped.
 */
export function useLiveRows<P extends Page>(source: Source<P>): LiveRows<P> {
  const [page, setPage] = useState<P | null>(null);
  const [failed, setFailed] = useState(false);
  const latest = useRef(source);
  latest.current = source;
  const wanted = useRef<Wanted>({ first: 0, count: 0 });
  const fetcher = useRef<{ look(): void; send(): void } | null>(null);

  useEffect(() => {
    let stopped = false;
    let busy = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    /** The last question, so that a bad answer isn't asked for in a loop. */
    let asked = "";
    let got: { page: P; key: string; live: boolean; newest: boolean } | null = null;

    const question = () => {
      const { key, live } = latest.current;
      const { first, count } = wanted.current;
      return {
        key,
        live,
        offset: first === null ? null : Math.max(0, first - MARGIN),
        limit: count + (first === null ? MARGIN : 2 * MARGIN),
      };
    };
    const missing = () => {
      const { key, live } = latest.current;
      if (got === null || got.key !== key || got.live !== live) return true;
      const { first, count } = wanted.current;
      if (first === null) return !got.newest;
      const end = got.page.offset + got.page.rows.length;
      return first < got.page.offset || end < Math.min(first + count, got.page.total);
    };
    const send = () => {
      if (busy || stopped) return;
      clearTimeout(timer);
      busy = true;
      const q = question();
      asked = JSON.stringify(q);
      latest.current.ask(q.offset, q.limit).then(
        (answer) => {
          busy = false;
          if (stopped) return;
          if (q.key === latest.current.key) {
            got = { page: answer, key: q.key, live: q.live, newest: q.offset === null };
            setPage(answer);
            setFailed(false);
          }
          next();
        },
        (error) => {
          busy = false;
          if (stopped) return;
          console.error("FastFileSync: could not load the sync's list", error);
          setFailed(true);
          next();
        },
      );
    };
    const look = () => {
      if (!busy && missing() && JSON.stringify(question()) !== asked) send();
    };
    const next = () => {
      look();
      if (!busy && latest.current.live) timer = setTimeout(send, EVERY_MS);
    };

    fetcher.current = { look, send };
    send();
    return () => {
      stopped = true;
      clearTimeout(timer);
      fetcher.current = null;
    };
  }, []);

  // The question may have changed with this render.
  useEffect(() => fetcher.current?.look());

  const show = useCallback((w: Wanted) => {
    wanted.current = w;
    fetcher.current?.look();
  }, []);
  const retry = useCallback(() => fetcher.current?.send(), []);
  return { page, failed, show, retry };
}

import { type Dispatch, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { HistoryView } from "../../bindings/HistoryView";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { fmtTime, relativeTime } from "../../lib/format";
import { historySummary, modeLabel } from "../../lib/text";
import type { Action } from "../../state";
import "../compare/compare.css";
import { End } from "../start/RecentList";
import "../start/start.css";
import "./history.css";
import PastTransfer from "./PastTransfer";

/** Past transfers, and one of them when it is opened. */
export default function HistoryScreen(p: { dispatch: Dispatch<Action> }) {
  const { dispatch } = p;
  const api = useApi();
  const [list, setList] = useState<HistoryView[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [open, setOpen] = useState<HistoryView | null>(null);

  const load = useCallback(() => {
    let live = true;
    setFailed(false);
    api.historyList().then(
      (all) => live && setList(all),
      (error) => {
        console.error("FastFileSync: could not read the history", error);
        if (live) setFailed(true);
      },
    );
    return () => {
      live = false;
    };
  }, [api]);
  useEffect(load, [load]);

  // Back in the list, the place in it and the focus are where they were.
  const last = useRef<string | null>(null);
  const rows = useRef(new Map<string, HTMLButtonElement>());
  const back = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (open !== null) return;
    if (last.current === null) {
      // The button that opened the list is gone, and the focus with it.
      back.current?.focus();
      return;
    }
    const row = rows.current.get(last.current);
    row?.scrollIntoView?.({ block: "center" });
    row?.focus();
  }, [open]);

  if (open !== null) {
    return <PastTransfer past={open} onBack={() => setOpen(null)} dispatch={dispatch} />;
  }
  const now = Date.now();
  return (
    <div className="start">
      <header className="history-head">
        <button
          ref={back}
          type="button"
          className="back"
          aria-label="Back"
          onClick={() => dispatch({ type: "goTo", view: { name: "start" } })}
        >
          <Icon name="back" />
        </button>
        <h1>History</h1>
      </header>
      {failed && (
        <div className="history-failed" role="alert">
          <span>Couldn't load the history.</span>
          <Button variant="secondary" onClick={load}>
            Try again
          </Button>
        </div>
      )}
      {list === null && !failed && <p className="recent-empty">Loading…</p>}
      {list?.length === 0 && <p className="recent-empty">Your transfers show up here.</p>}
      {list !== null && list.length > 0 && (
        <ul className="recent" aria-label="Past transfers">
          {list.map((h) => {
            const { did, problem } = historySummary(h);
            return (
              <li key={h.id}>
                <button
                  ref={(el) => {
                    if (el) rows.current.set(h.id, el);
                    else rows.current.delete(h.id);
                  }}
                  type="button"
                  className="recent-open history-open"
                  onClick={() => {
                    last.current = h.id;
                    setOpen(h);
                  }}
                >
                  <End side={h.left} />
                  <span className="recent-arrow">
                    <Icon name={h.mode === "twoWay" ? "arrowBoth" : "arrowRight"} />
                  </span>
                  <End side={h.right} />
                  <span className="history-did">
                    {did}
                    {problem !== null && <span className="bad">{problem}</span>}
                  </span>
                  <span className="recent-mode">
                    {modeLabel(h.mode)}
                    {h.scheduled && <span className="history-by">Scheduled</span>}
                  </span>
                  <span className="recent-when" title={fmtTime(h.startedMs)}>
                    {relativeTime(h.startedMs, now)}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

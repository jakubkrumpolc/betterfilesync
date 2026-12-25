import { useEffect, useState } from "react";
import type { LogAction } from "../../bindings/LogAction";
import type { LogFilter } from "../../bindings/LogFilter";
import type { LogPage } from "../../bindings/LogPage";
import type { LogQuery } from "../../bindings/LogQuery";
import type { LogRowView } from "../../bindings/LogRowView";
import type { Sides } from "../../bindings/Sides";
import { Icon, type IconName } from "../../components/Icon";
import { fmtBytes, fmtCount } from "../../lib/format";
import { logText } from "../../lib/text";
import LiveTable from "./LiveTable";
import { useLiveRows } from "./useLiveRows";

const SEARCH_DELAY_MS = 200;
const ROW_HEIGHT = 30;

export type LogView = { search: string; filter: LogFilter };

const ACTION_ICONS: Record<LogAction, [IconName, string]> = {
  copy: ["plus", "new"],
  createFolder: ["plus", "new"],
  replace: ["pencil", "changed"],
  rename: ["pencil", "changed"],
  move: ["arrowRight", "changed"],
  remove: ["minus", "remove"],
  removeFolder: ["minus", "remove"],
};

function iconOf(row: LogRowView): [IconName, string] {
  switch (row.result.type) {
    case "done":
      return ACTION_ICONS[row.action];
    case "skipped":
      return ["warning", "bad"];
    case "kept":
      return ["info", "quiet"];
    case "notDone":
      return ["close", "quiet"];
  }
}

export default function TransferLog(p: {
  live: boolean;
  /** Where the log comes from. */
  ask(query: LogQuery): Promise<LogPage>;
  names: Sides<string>;
  view: LogView;
  onView(change: Partial<LogView>): void;
}) {
  const { live, ask, names, onView } = p;
  const { search, filter } = p.view;
  const [text, setText] = useState(search);
  useEffect(() => {
    if (text === search) return;
    const timer = setTimeout(() => onView({ search: text }), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [text, search, onView]);

  const key = `${filter}|${search}`;
  const list = useLiveRows({
    key,
    live,
    ask: (offset, limit) => ask({ search, filter, offset, limit }),
  });
  const problems = list.page?.problems ?? 0;
  const notDone = list.page?.notDone ?? 0;
  const filters: { value: LogFilter; label: string }[] = [
    { value: "all", label: "All" },
    // Without an answer there is no number.
    { value: "problems", label: list.page ? `Problems (${fmtCount(problems)})` : "Problems" },
  ];
  if (notDone > 0 || filter === "notDone") {
    filters.push({ value: "notDone", label: `Not done (${fmtCount(notDone)})` });
  }

  return (
    <>
      <div className="log-tools">
        <div className="chips" role="group" aria-label="Filter">
          {filters.map((f) => (
            <button
              key={f.value}
              type="button"
              className="chip"
              aria-pressed={f.value === filter}
              onClick={() => onView({ filter: f.value })}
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
      <LiveTable
        label="Files"
        columns="log-cols"
        heads={["Name", "Folder", "What happened", "Size"]}
        rowHeight={ROW_HEIGHT}
        list={list}
        follow={live}
        listKey={key}
        cutHint="Search looks through all of them."
        empty={
          search || filter !== "all" ? "No files match." : live ? "Nothing yet." : "Nothing here."
        }
        cells={(row) => {
          const cut = row.path.lastIndexOf("\\");
          const name = row.path.slice(cut + 1);
          const folder = row.path.slice(0, Math.max(cut, 0));
          const [icon, tone] = iconOf(row);
          const what = logText(row, names);
          const why = row.result.type === "skipped" ? row.result.detail : "";
          return (
            <>
              <span role="cell" className="live-name">
                <span className={`tone ${tone}`}>
                  <Icon name={icon} />
                </span>
                <span className="cut path" title={name}>
                  {name}
                </span>
              </span>
              <span role="cell" className="cut path quiet" title={folder}>
                {folder}
              </span>
              <span
                role="cell"
                className={row.result.type === "skipped" ? "cut bad" : "cut"}
                title={why || what}
              >
                {what}
              </span>
              <span role="cell" className="live-n">
                {row.size !== null && fmtBytes(row.size)}
              </span>
            </>
          );
        }}
      />
    </>
  );
}

import type { LiveFolderView } from "../../bindings/LiveFolderView";
import { useApi } from "../../api";
import { Bar } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { fmtBytes, fmtCount, plural } from "../../lib/format";
import { workFraction } from "../../lib/rate";
import LiveTable from "./LiveTable";
import { useLiveRows } from "./useLiveRows";

const ROW_HEIGHT = 36;
const INDENT = 20;

/** `4 of 10` while it is under way, `10` before and after. */
function part(f: LiveFolderView, done: number, all: number, fmt: (n: number) => string): string {
  if (all === 0) return "";
  // Rounded, a little less can read the same.
  const [some, whole] = [fmt(done), fmt(all)];
  return f.state === "waiting" || some === whole ? whole : `${some} of ${whole}`;
}

/** 0 to 1. A folder that is through is full, whatever was skipped in it. */
function fraction(f: LiveFolderView): number {
  if (f.state === "done") return 1;
  const all = { bytes: f.bytes, ops: f.files };
  return workFraction({ bytes: f.bytesDone, ops: f.filesDone }, all);
}

function stateText(f: LiveFolderView): string {
  switch (f.state) {
    case "waiting":
      return "Waiting";
    case "running":
      // 100% is for a folder that is through.
      return `${Math.min(99, Math.floor(fraction(f) * 100))}%`;
    case "done":
      return f.problems > 0 ? "" : "Done";
    case "notDone":
      return "Not finished";
  }
}

export default function FolderProgress(p: {
  live: boolean;
  /** Display paths of the open folders. */
  expanded: string[];
  onToggle(path: string, open: boolean): void;
}) {
  const { live, expanded, onToggle } = p;
  const api = useApi();
  const list = useLiveRows({
    key: expanded.join("|"),
    live,
    ask: async (offset, limit) => ({
      offset: offset ?? 0,
      ...(await api.syncFolders(expanded, offset ?? 0, limit)),
    }),
  });

  return (
    <LiveTable
      label="Folders"
      columns="folder-cols"
      heads={["Folder", "Progress", "Size", "Files", "Status"]}
      rowHeight={ROW_HEIGHT}
      list={list}
      follow={false}
      listKey=""
      empty={live ? "Nothing yet." : "Nothing here."}
      onRowClick={(f) => f.hasSubfolders && onToggle(f.path, !f.open)}
      cells={(f) => {
        const name = f.looseFiles ? "Loose files" : f.name;
        const problems = f.problems > 0 ? plural(f.problems, "problem", "problems") : "";
        const state = stateText(f);
        return (
          <>
            <span
              role="cell"
              className="live-name"
              style={{ paddingLeft: (f.level - 1) * INDENT }}
            >
              <span className="live-chev">
                {f.hasSubfolders && (
                  <button
                    type="button"
                    className="chev"
                    aria-expanded={f.open}
                    aria-label={`${f.open ? "Collapse" : "Expand"} ${name}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onToggle(f.path, !f.open);
                    }}
                  >
                    <Icon name={f.open ? "chevronDown" : "chevronRight"} />
                  </button>
                )}
              </span>
              <span className={f.looseFiles ? "quiet" : "fold"}>
                <Icon name={f.looseFiles ? "file" : "folder"} />
              </span>
              <span className="cut path" title={f.path || name}>
                {name}
              </span>
            </span>
            <span role="cell">
              <Bar label={name} height={4} fraction={fraction(f)} />
            </span>
            <span role="cell" className="live-n">
              {part(f, f.bytesDone, f.bytes, fmtBytes)}
            </span>
            <span role="cell" className="live-n">
              {part(f, f.filesDone, f.files, fmtCount)}
            </span>
            <span role="cell" className={`live-state ${f.state}`}>
              {state}
              {state && problems && ", "}
              {problems && <span className="bad">{problems}</span>}
            </span>
          </>
        );
      }}
    />
  );
}

import { memo, useCallback, useMemo, useState } from "react";
import { useApi } from "../../api";
import type { CompareView } from "../../bindings/CompareView";
import { Segmented } from "../../components/controls";
import { sideNames } from "../../state";
import FolderProgress from "./FolderProgress";
import TransferLog, { type LogView } from "./TransferLog";
import "../files/files.css";
import "./details.css";

type Tab = "folders" | "files";
const TABS: { value: Tab; label: string }[] = [
  { value: "folders", label: "Folders" },
  { value: "files", label: "Files" },
];

/**
 * What the sync does and did, folder by folder and file by file. The same
 * one stays from the start of a sync to its summary, so the tab, the open
 * folders and the place in the log stay too. Memoised: it asks for its own
 * rows, and has nothing to do with each progress event.
 */
export default memo(function TransferDetails(p: { view: CompareView; live: boolean }) {
  const api = useApi();
  const names = useMemo(() => sideNames(p.view), [p.view]);
  const [tab, setTab] = useState<Tab>("folders");
  const [expanded, setExpanded] = useState<string[]>([]);
  const [log, setLog] = useState<LogView>({ search: "", filter: "all" });
  const toggle = useCallback(
    (path: string, open: boolean) =>
      setExpanded((all) =>
        open
          ? [...all.filter((x) => x !== path), path]
          : all.filter((x) => x !== path && !x.startsWith(`${path}\\`)),
      ),
    [],
  );
  const changeLog = useCallback(
    (change: Partial<LogView>) => setLog((v) => ({ ...v, ...change })),
    [],
  );

  return (
    <section className="details">
      <Segmented<Tab> label="Show" options={TABS} value={tab} onChange={setTab} />
      {tab === "folders" ? (
        <FolderProgress live={p.live} expanded={expanded} onToggle={toggle} />
      ) : (
        <TransferLog
          live={p.live}
          ask={api.syncLog}
          names={names}
          view={log}
          onView={changeLog}
        />
      )}
    </section>
  );
});

import { useRef } from "react";
import type { ActiveFileView } from "../../bindings/ActiveFileView";
import type { LogAction } from "../../bindings/LogAction";
import { Bar } from "../../components/controls";
import { fmtBytes } from "../../lib/format";

const DOING: Record<Exclude<LogAction, "copy" | "replace">, string> = {
  move: "Moving",
  remove: "Removing",
  removeFolder: "Removing",
  createFolder: "Creating",
  rename: "Renaming",
};

function File({ file }: { file: ActiveFileView }) {
  const { path, action } = file;
  const name = path.slice(path.lastIndexOf("\\") + 1);
  const copying = action === "copy" || action === "replace";
  const progress = file.checking
    ? "Checking the copy"
    : `${fmtBytes(file.done)} of ${fmtBytes(file.size)}`;
  return (
    <>
      <span className="cut path" title={path}>
        {name}
      </span>
      <span className="now-n">
        {copying ? progress : DOING[action]}
      </span>
      {/* Another file's bar starts over instead of running back. */}
      {copying && (
        <Bar key={path} label={name} height={4} fraction={file.size > 0 ? file.done / file.size : 0} />
      )}
    </>
  );
}

/** The files being worked on. Each keeps its place until it is done. */
export default function CopyingNow(p: {
  title: string;
  active: ActiveFileView[];
  /** Shown instead of the files. */
  note: string | null;
}) {
  const most = useRef(0);
  most.current = Math.max(most.current, ...p.active.map((f) => f.slot + 1));
  return (
    <section className="live-card now">
      <h2>{p.title}</h2>
      {p.note !== null ? (
        <p className="live-card-note" role="status">
          {p.note}
        </p>
      ) : (
        <ul>
          {Array.from({ length: most.current }, (_, slot) => {
            const file = p.active.find((f) => f.slot === slot);
            return <li key={slot}>{file && <File file={file} />}</li>;
          })}
        </ul>
      )}
    </section>
  );
}

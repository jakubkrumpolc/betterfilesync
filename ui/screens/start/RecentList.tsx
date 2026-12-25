import type { HistorySideView } from "../../bindings/HistorySideView";
import type { RecentView } from "../../bindings/RecentView";
import { Icon } from "../../components/Icon";
import { middleTruncate, relativeTime } from "../../lib/format";
import { modeLabel } from "../../lib/text";
import { DEVICE_ICONS } from "./FolderPanel";

/** A device and its folder, in a row of a list. */
export function End({ side }: { side: HistorySideView }) {
  return (
    <span className="recent-end">
      <Icon name={DEVICE_ICONS[side.device.kind]} />
      <span className="recent-device">{side.device.name}</span>{" "}
      <span className="recent-path">{middleTruncate(side.shortPath, 32)}</span>
    </span>
  );
}

export default function RecentList(p: {
  recent: RecentView[];
  onOpen(entry: RecentView): void;
  onRemove(id: string): void;
}) {
  const now = Date.now();
  return (
    <section>
      <h2 className="recent-heading">Recent</h2>
      {p.recent.length === 0 ? (
        <p className="recent-empty">Folders you compare show up here.</p>
      ) : (
        <ul className="recent">
          {p.recent.map((entry) => (
            <li key={entry.id}>
              <button type="button" className="recent-open" onClick={() => p.onOpen(entry)}>
                <End side={entry.left} />
                <span className="recent-arrow">
                  <Icon name={entry.mode === "twoWay" ? "arrowBoth" : "arrowRight"} />
                </span>
                <End side={entry.right} />
                <span className="recent-mode">{modeLabel(entry.mode)}</span>
                <span className="recent-when">{relativeTime(entry.usedAtMs, now)}</span>
              </button>
              <button
                type="button"
                className="recent-remove"
                aria-label="Remove from Recent"
                onClick={() => p.onRemove(entry.id)}
              >
                <Icon name="close" />
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

import { useRef } from "react";
import type { QueueView } from "../../bindings/QueueView";
import type { SideView } from "../../bindings/SideView";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { pairText, queuedWork } from "../../lib/jobs";
import { modeLabel, optionsNote } from "../../lib/text";
import { useRemovalFocus } from "../../lib/useRemovalFocus";
import { End } from "../start/RecentList";
import "./queue.css";

export const endOf = ({ device, path }: SideView) => ({ device, shortPath: path });

/** What waits, on the start screen. Not there while nothing does. */
export default function QueueList(p: {
  queue: QueueView[];
  onStart(): void;
  /** Onto the compare screen. */
  onOpen(queued: QueueView): void;
  onRemove(id: string): void;
}) {
  const list = useRef<HTMLOListElement>(null);
  const removed = useRemovalFocus(list, p.queue.length);
  if (p.queue.length === 0) return null;
  return (
    <section className="queue">
      <header>
        <div>
          <h2 className="recent-heading">Queue</h2>
          <p>They run one after another. Closing FastFileSync empties the queue.</p>
        </div>
        <Button
          variant="primary"
          disabled={p.queue.every((q) => q.outdated)}
          onClick={p.onStart}
        >
          Start queue
        </Button>
      </header>
      <ol ref={list} className="recent" aria-label="Queue">
        {p.queue.map((q, i) => {
          const note = optionsNote(q.options);
          const about = pairText(q);
          return (
            <li key={q.id}>
              <div className="queue-row">
                <End side={endOf(q.left)} />
                <span className="recent-arrow">
                  <Icon name={q.mode === "twoWay" ? "arrowBoth" : "arrowRight"} />
                </span>
                <End side={endOf(q.right)} />
                <span className="recent-how">
                  <span className={q.outdated ? "queue-old" : undefined}>
                    {q.outdated ? "Its folders have changed" : queuedWork(q)}
                  </span>
                  <span className="recent-mode">
                    {modeLabel(q.mode)}
                    {note !== null && `, ${note}`}
                  </span>
                </span>
              </div>
              <Button
                variant="secondary"
                aria-label={`${q.outdated ? "Compare" : "Open"} ${about}${q.outdated ? " again" : ""}`}
                title={
                  q.outdated
                    ? "Another transfer has changed its folders since it was compared, so it won't run as it is"
                    : "Look at it or change it"
                }
                onClick={() => p.onOpen(q)}
              >
                {q.outdated ? "Compare again" : "Open"}
              </Button>
              <button
                type="button"
                className="recent-remove"
                aria-label={`Remove ${about} from the queue`}
                onClick={() => {
                  removed(i);
                  p.onRemove(q.id);
                }}
              >
                <Icon name="close" />
              </button>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

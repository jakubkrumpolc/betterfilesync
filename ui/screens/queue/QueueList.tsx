import type { QueueView } from "../../bindings/QueueView";
import type { SideView } from "../../bindings/SideView";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { pairText, queuedWork } from "../../lib/jobs";
import { modeLabel, optionsNote } from "../../lib/text";
import { End } from "../start/RecentList";
import "./queue.css";

export const endOf = ({ device, path }: SideView) => ({ device, shortPath: path });

/** What waits, on the start screen. Not there while nothing does. */
export default function QueueList(p: {
  queue: QueueView[];
  onStart(): void;
  /** Takes it out of the queue, onto the compare screen. */
  onOpen(id: string): void;
  onRemove(id: string): void;
}) {
  if (p.queue.length === 0) return null;
  return (
    <section className="queue">
      <header>
        <div>
          <h2 className="recent-heading">Queue</h2>
          <p>They run one after another. Closing FastFileSync empties the queue.</p>
        </div>
        <Button variant="primary" onClick={p.onStart}>
          Start queue
        </Button>
      </header>
      <ol className="recent" aria-label="Queue">
        {p.queue.map((q) => {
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
                  <span>{queuedWork(q)}</span>
                  <span className="recent-mode">
                    {modeLabel(q.mode)}
                    {note !== null && `, ${note}`}
                  </span>
                </span>
              </div>
              <Button
                variant="secondary"
                aria-label={`Open ${about}`}
                title="Takes it out of the queue, to look at it or change it"
                onClick={() => p.onOpen(q.id)}
              >
                Open
              </Button>
              <button
                type="button"
                className="recent-remove"
                aria-label={`Remove ${about} from the queue`}
                onClick={() => p.onRemove(q.id)}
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

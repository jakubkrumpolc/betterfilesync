import type { CompareView } from "../../bindings/CompareView";
import { Button } from "../../components/controls";
import { bottomBarText } from "../../lib/text";

export default function BottomBar(p: {
  view: CompareView;
  /** The selection is changing, so the numbers are about to be replaced. */
  busy?: boolean;
  /** Only a new compare can tell what is left to sync. */
  outOfDate?: boolean;
  onCompare(): void;
  onQueue(): void;
  onSync(): void;
}) {
  const { text, canSync } = bottomBarText(p.view, p.outOfDate);
  return (
    <footer className="foot">
      <p>{text}</p>
      <Button variant="secondary" onClick={p.onCompare}>
        Compare again
      </Button>
      <Button
        variant="secondary"
        disabled={!canSync || p.busy}
        title="To run it later, together with others"
        onClick={p.onQueue}
      >
        Add to queue
      </Button>
      <Button variant="primary" disabled={!canSync || p.busy} onClick={p.onSync}>
        Sync
      </Button>
    </footer>
  );
}

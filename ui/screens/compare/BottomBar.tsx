import type { CompareView } from "../../bindings/CompareView";
import { Button } from "../../components/controls";
import { bottomBarText } from "../../lib/text";

export default function BottomBar(p: {
  view: CompareView;
  /** The selection is changing, so the numbers are about to be replaced. */
  busy?: boolean;
  onCompare(): void;
  onSync(): void;
}) {
  const { text, canSync } = bottomBarText(p.view);
  return (
    <footer className="foot">
      <p>{text}</p>
      <Button variant="secondary" onClick={p.onCompare}>
        Compare again
      </Button>
      <Button variant="primary" disabled={!canSync || p.busy} onClick={p.onSync}>
        Sync
      </Button>
    </footer>
  );
}

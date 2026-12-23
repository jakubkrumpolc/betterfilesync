import type { CompareView } from "../../bindings/CompareView";
import { Button } from "../../components/controls";
import { bottomBarText } from "../../lib/text";

export default function BottomBar(p: { view: CompareView; onCompare(): void; onSync(): void }) {
  const { text, canSync } = bottomBarText(p.view);
  return (
    <footer className="foot">
      <p>{text}</p>
      <Button variant="secondary" onClick={p.onCompare}>
        Compare again
      </Button>
      <Button variant="primary" disabled={!canSync} onClick={p.onSync}>
        Sync
      </Button>
    </footer>
  );
}

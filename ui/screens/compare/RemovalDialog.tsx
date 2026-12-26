import type { Sides } from "../../bindings/Sides";
import { Button, Dialog } from "../../components/controls";
import { confirmText, type LargeRemoval } from "../../lib/text";

/** Asks before a large removal; in Two-way both sides can have one. */
export default function RemovalDialog(p: {
  removals: LargeRemoval[];
  names: Sides<string>;
  /** Without it, what is removed is gone for good. */
  keepOld: boolean;
  busy: boolean;
  /** It is for later, not for now. */
  queue: boolean;
  onConfirm(): void;
  onClose(): void;
}) {
  const texts = p.removals.map((g) => confirmText(g, p.names, p.keepOld));
  const one = texts.length === 1;
  return (
    <Dialog
      title={one ? texts[0].title : p.keepOld ? "Remove files from both folders?" : "Delete files from both folders?"}
      onClose={p.onClose}
    >
      <div className="removal">
        {texts.map((t, i) => (
          // Both folders can be on one drive, so the titles may be equal.
          <div key={i}>
            {!one && <p className="confirm-sub">{t.title}</p>}
            <p>{t.body}</p>
          </div>
        ))}
        <div className="confirm-actions">
          <Button variant="primary" disabled={p.busy} onClick={p.onConfirm}>
            {p.queue ? "Add to queue" : p.keepOld ? "Remove and sync" : "Delete and sync"}
          </Button>
          <Button variant="secondary" onClick={p.onClose}>
            Cancel
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

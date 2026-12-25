import { useId, useState } from "react";
import { Button } from "../components/controls";
import { useUpdates } from "./Updates";

/** On the start screen: a newer version is there, with what's new in it. */
export default function UpdateNotice() {
  const { found, hidden, later, install } = useUpdates();
  const [open, setOpen] = useState(false);
  const newsId = useId();
  if (found === null || hidden) return null;
  return (
    <section className="update" aria-label="Update">
      <div className="update-row">
        <p role="status">FastFileSync {found.version} is available</p>
        {found.notes.length > 0 && (
          <Button
            variant="link"
            aria-expanded={open}
            aria-controls={open ? newsId : undefined}
            onClick={() => setOpen(!open)}
          >
            What's new
          </Button>
        )}
        <div className="update-actions">
          <Button variant="secondary" onClick={later}>
            Later
          </Button>
          <Button variant="primary" onClick={install}>
            Update and restart
          </Button>
        </div>
      </div>
      {open && (
        <ul id={newsId}>
          {found.notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
      )}
    </section>
  );
}

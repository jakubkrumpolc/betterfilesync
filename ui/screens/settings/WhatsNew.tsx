import { Dialog } from "../../components/controls";
import { fmtDay } from "../../lib/format";
import { RELEASES } from "../../lib/releases";

/** What changed in each version of FastFileSync. */
export default function WhatsNew(p: { onClose(): void }) {
  const list = (items: string[]) => (
    <ul>
      {items.map((text) => (
        <li key={text}>{text}</li>
      ))}
    </ul>
  );
  return (
    <Dialog title="What's new in FastFileSync" onClose={p.onClose}>
      <div className="news">
        {RELEASES.map((r) => (
          <section key={r.version}>
            <header>
              <h3>Version {r.version}</h3>
              <time dateTime={r.date}>{fmtDay(r.date)}</time>
            </header>
            {r.added.length > 0 && list(r.added)}
            {r.fixed.length > 0 && (
              <>
                <h4>Fixed</h4>
                {list(r.fixed)}
              </>
            )}
          </section>
        ))}
      </div>
    </Dialog>
  );
}

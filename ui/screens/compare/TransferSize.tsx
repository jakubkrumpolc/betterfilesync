import type { CompareView } from "../../bindings/CompareView";
import { transferSize } from "../../lib/text";

/** The number to glance at before pressing Sync. */
export default function TransferSize({ view }: { view: CompareView }) {
  const { heading, lines } = transferSize(view);
  return (
    <div className="tsize">
      <h2>{heading}</h2>
      {lines.length > 0 && (
        <ul>
          {lines.map(({ text, room }) => (
            <li key={text}>
              <span>{text}</span>
              {room !== null && <span className="tsize-room">{room}</span>}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

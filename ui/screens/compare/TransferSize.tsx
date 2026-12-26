import type { CompareView } from "../../bindings/CompareView";
import { estimateHint, estimateText } from "../../lib/jobs";
import { transferSize } from "../../lib/text";

/** The number to glance at before pressing Sync. */
export default function TransferSize(p: {
  view: CompareView;
  /** How long it takes is being found out. */
  measuring: boolean;
}) {
  const { view } = p;
  const { estimate } = view.review;
  const { heading, lines } = transferSize(view);
  return (
    <div className="tsize">
      <div>
        <h2>{heading}</h2>
        <p className="tsize-time" role="status" title={estimate ? estimateHint(estimate) : undefined}>
          {estimate ? estimateText(estimate) : p.measuring && "Testing the speed…"}
        </p>
      </div>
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

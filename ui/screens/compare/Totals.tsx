import type { Mode } from "../../bindings/Mode";
import type { TotalsView } from "../../bindings/TotalsView";
import { Icon, type IconName } from "../../components/Icon";
import type { CountView } from "../../bindings/CountView";
import { fmtBytes, fmtCount } from "../../lib/format";
import { totalsLabels } from "../../lib/text";

export default function Totals({ mode, totals }: { mode: Mode; totals: TotalsView }) {
  const labels = totalsLabels(mode);
  const tile = (kind: string, icon: IconName, n: number, label: string, bytes = 0) => (
    <li key={kind}>
      <span className={`dot ${kind}`}>
        <Icon name={icon} />
      </span>
      <div>
        <div className="total-n">{fmtCount(n)}</div>
        <div className="total-l">{label}</div>
        {bytes > 0 && <div className="total-size">{fmtBytes(bytes)}</div>}
      </div>
    </li>
  );
  return (
    <ul className="totals" aria-label="Totals">
      {tile("new", "plus", totals.new.files, labels.new, totals.new.bytes)}
      {totals.moved.files > 0 &&
        tile("changed moved", "arrowRight", totals.moved.files, labels.moved, totals.moved.bytes)}
      {tile("changed", "pencil", totals.changed.files, labels.changed, totals.changed.bytes)}
      {tile("remove", "minus", totals.remove.files, labels.remove, totals.remove.bytes)}
      {tile("same", "equals", totals.same.files, labels.same, totals.same.bytes)}
      {labels.conflicts !== null &&
        tile("conflicts", "warning", totals.conflicts, labels.conflicts)}
    </ul>
  );
}

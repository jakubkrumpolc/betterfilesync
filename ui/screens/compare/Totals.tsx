import type { Mode } from "../../bindings/Mode";
import type { TotalsView } from "../../bindings/TotalsView";
import { Icon, type IconName } from "../../components/Icon";
import { fmtCount } from "../../lib/format";
import { totalsLabels } from "../../lib/text";

export default function Totals({ mode, totals }: { mode: Mode; totals: TotalsView }) {
  const labels = totalsLabels(mode);
  const tile = (kind: string, icon: IconName, n: number, label: string) => (
    <li key={kind}>
      <span className={`dot ${kind}`}>
        <Icon name={icon} />
      </span>
      <div>
        <div className="total-n">{fmtCount(n)}</div>
        <div className="total-l">{label}</div>
      </div>
    </li>
  );
  return (
    <ul className="totals" aria-label="Totals">
      {tile("new", "plus", totals.new.files, labels.new)}
      {tile("changed", "pencil", totals.changed.files, labels.changed)}
      {tile("remove", "minus", totals.remove.files, labels.remove)}
      {tile("same", "equals", totals.same.files, labels.same)}
      {labels.conflicts !== null &&
        tile("conflicts", "warning", totals.conflicts, labels.conflicts)}
    </ul>
  );
}

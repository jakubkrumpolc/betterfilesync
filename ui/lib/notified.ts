import type { ReportView } from "../bindings/ReportView";

/** The reports already notified about, so each sync notifies once. */
const notified = new WeakSet<ReportView>();

/** Whether it was before; from now on it is. */
export function wasNotified(report: ReportView): boolean {
  if (notified.has(report)) return true;
  notified.add(report);
  return false;
}

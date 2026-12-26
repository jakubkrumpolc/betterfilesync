import type { ScheduleView } from "../../bindings/ScheduleView";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { endText, pairText } from "../../lib/jobs";
import "./schedules.css";

/** On the start screen: a schedule had a problem that nobody has read about. */
export default function ScheduleNotice(p: { schedules: ScheduleView[]; onShow(): void }) {
  const bad = p.schedules.flatMap((s) => {
    if (s.last === null || s.last.seen) return [];
    const names = { left: s.left.device.name, right: s.right.device.name };
    const { text, problem } = endText(s.last.end, names);
    return problem ? [`${pairText(s)}: ${text}`] : [];
  });
  if (bad.length === 0) return null;
  return (
    <section className="sched-notice" aria-label="Scheduled transfers">
      <Icon name="warning" />
      <p role="status">
        {bad.length === 1
          ? `Scheduled transfer, ${bad[0]}`
          : `${bad.length} scheduled transfers need a look.`}
      </p>
      <Button variant="secondary" onClick={p.onShow}>
        Show schedules
      </Button>
    </section>
  );
}

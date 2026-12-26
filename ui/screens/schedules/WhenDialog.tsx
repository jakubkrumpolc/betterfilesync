import { type FormEvent, useEffect, useRef, useState } from "react";
import type { ScheduleResult } from "../../bindings/ScheduleResult";
import type { ScheduleView } from "../../bindings/ScheduleView";
import type { When } from "../../bindings/When";
import { Button, Dialog } from "../../components/controls";
import { clock, DAYS, SCHEDULE_RULES, scheduleErrorText } from "../../lib/jobs";
import "./schedules.css";

const EVERY_DAY: When = { days: [0, 1, 2, 3, 4, 5, 6], hour: 18, minute: 0 };

/** Asks on which days and when a transfer runs, and saves it. */
export default function WhenDialog(p: {
  title: string;
  /** What will run. */
  about: string;
  /** Without it, it is a new schedule. */
  when?: When;
  save(when: When): Promise<ScheduleResult>;
  onSaved(list: ScheduleView[]): void;
  onClose(): void;
}) {
  const start = p.when ?? EVERY_DAY;
  const [days, setDays] = useState(start.days);
  const [time, setTime] = useState(clock(start));
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  const toggle = (day: number) => {
    setError(null);
    setDays((now) =>
      now.includes(day) ? now.filter((d) => d !== day) : [...now, day].sort((a, b) => a - b),
    );
  };
  const save = async (e: FormEvent) => {
    e.preventDefault();
    if (saving) return;
    const [hour, minute] = time.split(":").map(Number);
    if (days.length === 0 || time === "") {
      setError(scheduleErrorText({ type: "noDays" }));
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const result = await p.save({ days, hour, minute });
      // Another screen has come meanwhile; it must not be taken away.
      if (!live.current) return;
      if (result.type === "saved") {
        p.onSaved(result.list);
        return;
      }
      setError(scheduleErrorText(result.error));
    } catch (reason) {
      console.error("FastFileSync: could not save a schedule", reason);
      setError("Couldn't save the schedule.");
    }
    setSaving(false);
  };

  return (
    // Closing it now would not keep the schedule from being made.
    <Dialog title={p.title} onClose={saving ? undefined : p.onClose}>
      <form className="when" onSubmit={save}>
        <p>{p.about}</p>
        <div className="when-days" role="group" aria-label="Days">
          {DAYS.map((name, day) => {
            const on = days.includes(day);
            return (
              <button
                key={name}
                type="button"
                aria-pressed={on}
                className={on ? "when-day on" : "when-day"}
                onClick={() => toggle(day)}
              >
                {name}
              </button>
            );
          })}
        </div>
        <label className="when-time">
          At
          <input
            type="time"
            required
            value={time}
            onChange={(e) => {
              setTime(e.target.value);
              setError(null);
            }}
          />
        </label>
        <p className="when-rules">{SCHEDULE_RULES}</p>
        {error !== null && (
          <p className="when-error" role="alert">
            {error}
          </p>
        )}
        <div className="when-actions">
          <Button variant="secondary" disabled={saving} onClick={p.onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" disabled={saving}>
            {saving ? "Saving…" : p.when ? "Save" : "Schedule"}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

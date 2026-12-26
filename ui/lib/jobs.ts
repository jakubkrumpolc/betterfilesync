// The words for drives, the time estimate, the queue and the schedules.
import type { CompareView } from "../bindings/CompareView";
import type { DeviceKind } from "../bindings/DeviceKind";
import type { EstimateView } from "../bindings/EstimateView";
import type { GuardView } from "../bindings/GuardView";
import type { HealthView } from "../bindings/HealthView";
import type { NotRun } from "../bindings/NotRun";
import type { QueueOutcome } from "../bindings/QueueOutcome";
import type { QueueView } from "../bindings/QueueView";
import type { ScheduledEnd } from "../bindings/ScheduledEnd";
import type { SettingsProblem } from "../bindings/SettingsProblem";
import type { ScheduleError } from "../bindings/ScheduleError";
import type { Sides } from "../bindings/Sides";
import type { SpeedTestOutcome } from "../bindings/SpeedTestOutcome";
import type { SyncOutcome } from "../bindings/SyncOutcome";
import type { When } from "../bindings/When";
import { sideNames } from "../state";
import { fmtBytes, fmtCount, fmtSpan, plural } from "./format";
import { doneLine } from "./text";

const files = (n: number) => plural(n, "file", "files");

// Drives.

/** How a drive is, in a word or two, and what else it says. */
export function healthText(
  health: HealthView | null,
  kind: DeviceKind,
): { level: "good" | "warn" | "bad" | "none"; title: string; detail: string | null } {
  if (kind === "network") {
    return {
      level: "none",
      title: "Checked by the NAS",
      detail: "It looks after its own disks. Its settings page says how they are.",
    };
  }
  if (health === null || health.level === "unknown") {
    const detail = kind === "external" ? "Many USB drives don't pass that on." : null;
    return { level: "none", title: "Doesn't say how healthy it is", detail };
  }
  const { usedPercent, celsius, bytesWritten, hoursOn, mediaErrors } = health;
  const told = [
    ...(usedPercent === null ? [] : [`${usedPercent}% worn`]),
    ...(celsius === null ? [] : [`${celsius} °C`]),
    ...(bytesWritten === null ? [] : [`${fmtBytes(bytesWritten)} written`]),
    ...(hoursOn === null ? [] : [`on for ${plural(hoursOn, "hour", "hours")}`]),
    ...(mediaErrors ? [plural(mediaErrors, "read error", "read errors")] : []),
  ];
  const detail = told.length > 0 ? told.join(", ") : null;
  switch (health.level) {
    case "healthy":
      // Its own numbers say more than that Windows has heard no complaint.
      return usedPercent === null
        ? {
            level: "good",
            title: "No problems reported",
            detail: detail ?? "It doesn't say more, which is usual for USB drives.",
          }
        : { level: "good", title: "Healthy", detail };
    case "wearing":
      return {
        level: "warn",
        title: "Wearing out. Plan to replace it.",
        detail,
      };
    case "failing":
      return {
        level: "bad",
        title: "Failing. Copy what you need from it now.",
        detail,
      };
  }
}

/** Why there is no speed; null when there is, or when it was stopped. */
export function speedProblem(outcome: SpeedTestOutcome, name: string): string | null {
  switch (outcome.type) {
    case "done":
    case "stopped":
      return null;
    case "noRoom":
      return `${name} has too little free space for a test.`;
    case "notWritable":
      return `FastFileSync isn't allowed to write to ${name}, so it can't test it.`;
    case "gone":
      return `${name} isn't connected any more.`;
    case "failed":
      return `Couldn't test ${name}: ${outcome.detail}`;
  }
}

/** A test's speeds, each with what it is. */
export function speedText(
  speed: Extract<SpeedTestOutcome, { type: "done" }>,
): { label: string; value: string }[] {
  const small = Math.max(1, Math.round(speed.smallFiles));
  return [
    { label: "Writing", value: `${fmtBytes(speed.write)}/s` },
    { label: "Reading", value: `${fmtBytes(speed.read)}/s` },
    { label: "Small files", value: `${fmtCount(small)} a second` },
  ];
}

/** `Samsung T7 to HOMENAS`: the two drives of a transfer. */
export const pairText = (t: {
  left: { device: { name: string } };
  right: { device: { name: string } };
}): string => `${t.left.device.name} to ${t.right.device.name}`;

// The time estimate.

/** `About 12 min`. The longer it is, the rounder. */
export function estimateText({ seconds }: EstimateView): string {
  if (seconds < 10) return "A few seconds";
  const step = seconds < 60 ? 10 : seconds < 1200 ? 60 : seconds < 3600 ? 300 : 900;
  return `About ${fmtSpan(Math.round(seconds / step) * step)}`;
}

export const estimateHint = ({ tested }: EstimateView): string =>
  tested
    ? "From a speed test just now"
    : "From your last transfer between these drives";

// The queue.

/** What a transfer in the queue will do. */
export function queuedWork({ copy, removeFiles, moved }: QueueView): string {
  const work = [
    ...(copy.files > 0 ? [`${fmtBytes(copy.bytes)}, ${files(copy.files)}`] : []),
    ...(removeFiles > 0
      ? [`${copy.files > 0 ? fmtCount(removeFiles) : files(removeFiles)} removed`]
      : []),
    ...(moved > 0 ? [`${fmtCount(moved)} moved or renamed`] : []),
  ];
  return work.length > 0 ? work.join(", ") : "Only small changes";
}

/** Why it can't go into the queue; null for what the screen already says. */
export function queueProblem(outcome: QueueOutcome, names: Sides<string>): string | null {
  switch (outcome.type) {
    case "clash":
      return `A transfer in the queue uses the same folder on ${names[outcome.side]}. Run the queue first, then compare these again.`;
    case "noRoom":
      return `Together with the queue this needs ${fmtBytes(outcome.need)} on ${names[outcome.side]}, which has only ${fmtBytes(outcome.free)} free.`;
    default:
      return null;
  }
}

/** One transfer of a queue that has ended. */
export type QueueResult = Pick<CompareView, "sides" | "mode"> & {
  text: string;
  /** It didn't run, or not everything went well. */
  problem: boolean;
  /** It is still in the queue. */
  kept: boolean;
};

function guardReason(guards: GuardView[], names: Sides<string>): string {
  const space = guards.find((g) => g.type === "notEnoughSpace");
  if (space) return `${names[space.side]} has too little free space.`;
  const many = guards.find((g) => g.type === "largeRemoval");
  if (many) return `It would remove ${files(many.count)} from ${names[many.side]} by now.`;
  return "The folder to copy from is empty.";
}

/** How a transfer of the queue ended; null for one that failed altogether. */
export function queueResult(view: CompareView, outcome: SyncOutcome | null): QueueResult {
  const names = sideNames(view);
  const about = { sides: view.sides, mode: view.mode };
  const not = (why: string) => ({
    ...about,
    text: `Didn't run. ${why}`,
    problem: true,
    kept: true,
  });
  if (outcome === null) {
    const text = "It didn't finish. Compare the folders again to see where things stand.";
    return { ...about, text, problem: true, kept: false };
  }
  switch (outcome.type) {
    case "done": {
      const { report } = outcome;
      const bad = report.end.type !== "completed" || report.problems.length > 0;
      const text = doneLine(report, names, { keepOld: view.options.keepOld });
      const problems = plural(report.problems.length, "problem", "problems");
      return {
        ...about,
        text: report.problems.length > 0 ? `${text} ${problems}.` : text,
        problem: bad || report.stateError !== null,
        kept: false,
      };
    }
    case "blocked":
    case "needsConfirmation":
      return not(guardReason(outcome.guards, names));
    case "folderGone":
      return not(`The folder on ${names[outcome.side]} can't be reached.`);
    case "folderChanged":
      return not(`The folder on ${names[outcome.side]} is on a different drive now.`);
    case "cancelledBeforeStart":
      return not("It was cancelled.");
  }
}

/** One that another sync has made out of date, so that it isn't run. */
export const outdatedResult = ({ left, right, mode }: QueueView): QueueResult => ({
  sides: { left, right },
  mode,
  text: "Didn't run. Another transfer has changed these folders since. Compare them again.",
  problem: true,
  kept: true,
});

export function queueDoneText(results: QueueResult[], stopped: boolean): string {
  if (stopped) return `Queue stopped after ${plural(results.length, "transfer", "transfers")}.`;
  const bad = results.filter((r) => r.problem).length;
  if (bad === 0) return `Queue done: ${plural(results.length, "transfer", "transfers")}.`;
  const of = plural(results.length, "transfer", "transfers");
  return `Queue done: ${bad} of ${of} ${bad === 1 ? "needs" : "need"} a look.`;
}

// The schedules.

export const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** `18:05`, as a time field wants it. */
export const clock = ({ hour, minute }: Pick<When, "hour" | "minute">): string =>
  `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;

/** `Every day at 6:00 PM`, in the way of the user's system. */
export function whenText(when: When, locale?: string): string {
  const { days } = when;
  const is = (wanted: number[]) =>
    days.length === wanted.length && wanted.every((d) => days.includes(d));
  const which = () => {
    if (days.length === 7) return "Every day";
    if (is([0, 1, 2, 3, 4])) return "Weekdays";
    if (is([5, 6])) return "Weekends";
    return days.map((d) => DAYS[d]).join(", ");
  };
  return `${which()} at ${timeOfDay(new Date(2026, 0, 1, when.hour, when.minute), locale)}`;
}

const timeOfDay = (at: Date, locale?: string) =>
  at.toLocaleTimeString(locale, { hour: "numeric", minute: "2-digit" });

/** `today at 18:00`, `Friday at 18:00`; also for up to a week ago. */
export function dayAndTime(ms: number, nowMs: number, locale?: string): string {
  const at = new Date(ms);
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((midnight(at) - midnight(new Date(nowMs))) / 86_400_000);
  const day =
    { "-1": "yesterday", "0": "today", "1": "tomorrow" }[String(days)] ??
    (Math.abs(days) < 7
      ? at.toLocaleDateString("en-US", { weekday: "long" })
      : at.toLocaleDateString("en-US", { month: "short", day: "numeric" }));
  return `${day} at ${timeOfDay(at, locale)}`;
}

function notRunReason(why: NotRun, names: Sides<string>): string {
  switch (why.type) {
    case "folderGone":
      return `The folder on ${names[why.side]} couldn't be reached.`;
    case "otherDrive":
      return `The folder on ${names[why.side]} is on a different drive now.`;
    case "manyRemovals":
      return `It would have removed ${fmtCount(why.count)} of ${files(why.of)} from ${names[why.side]}. Compare the folders to check that this is right.`;
    case "emptySource":
      return `The folder on ${names.left} is empty, so everything on ${names.right} would have been removed.`;
    case "noRoom":
      return `It needs ${fmtBytes(why.need)} on ${names[why.side]}, which had ${fmtBytes(why.free)} free.`;
    case "settingsUnreadable":
      return "The names you always leave out couldn't be read. Look through them in Settings.";
    case "closed":
      return "FastFileSync was closed or updated before it was done.";
    case "failed":
      return why.detail;
  }
}

/** How a scheduled transfer ended. */
export function endText(
  end: ScheduledEnd,
  names: Sides<string>,
): { text: string; problem: boolean } {
  const bad = (text: string) => ({ text, problem: true });
  const leftAlone = (n: { conflicts: number; unread: number }) => [
    ...(n.conflicts > 0
      ? [`${plural(n.conflicts, "conflict was", "conflicts were")} left for you to decide.`]
      : []),
    ...(n.unread > 0 ? [`${plural(n.unread, "item", "items")} couldn't be read.`] : []),
  ];
  switch (end.type) {
    case "done": {
      const did = [
        ...(end.copied > 0 ? [`${files(end.copied)} copied`] : []),
        ...(end.moved > 0 ? [`${files(end.moved)} moved`] : []),
        ...(end.removed > 0 ? [`${files(end.removed)} removed`] : []),
      ];
      const rest = [
        ...(end.problems > 0 ? [`${plural(end.problems, "item was", "items were")} skipped.`] : []),
        ...leftAlone(end),
      ];
      const first = did.length > 0 ? `${did.join(", ")}.` : "Done.";
      return { text: [first, ...rest].join(" "), problem: end.problems > 0 || end.unread > 0 };
    }
    case "nothingToDo":
      return {
        text: ["Nothing to sync.", ...leftAlone(end)].join(" "),
        problem: end.unread > 0,
      };
    case "stopped":
      return bad("It was cancelled.");
    case "lostConnection":
      return bad(`Stopped: the connection to ${names[end.side]} was lost for too long.`);
    case "diskFull":
      return bad(`Stopped: ${names[end.side]} is full.`);
    case "notRun":
      return bad(`Didn't run. ${notRunReason(end.why, names)}`);
  }
}

export function scheduleErrorText(error: ScheduleError): string {
  switch (error.type) {
    case "noDays":
      return "Choose at least one day and a time.";
    case "overlap":
      return "These folders overlap: one is inside the other.";
    case "unreachable":
      return `The ${error.side === "left" ? "From" : "To"} folder can't be reached.`;
    case "system":
      return `Windows couldn't schedule it: ${error.detail}`;
    case "couldNotSave":
      return `Couldn't save it: ${error.detail}`;
  }
}

/** Why schedules are missing. */
export const schedulesProblemText = (problem: SettingsProblem): string =>
  problem === "damaged"
    ? "The list of your scheduled transfers was damaged, so they are gone. Please make them again."
    : "Your scheduled transfers couldn't be read, so none of them runs. Close FastFileSync and open it again.";

export const SCHEDULE_RULES =
  "It runs without asking you anything, while you are signed in to Windows. Old versions are always kept for 30 days. If many files would be removed, it doesn't run and tells you instead.";

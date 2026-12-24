export type Stat = { label: string; value: string; sub?: string };

/** The big numbers, side by side. */
export default function Stats({ stats }: { stats: Stat[] }) {
  return (
    <dl className="stats">
      {stats.map((s) => (
        <div key={s.label} className="stat">
          <dt>{s.label}</dt>
          {/* Words are no number to read from across the room. */}
          <dd className={/^\d/.test(s.value) ? "stat-n" : "stat-n words"}>{s.value}</dd>
          {s.sub !== undefined && <dd className="stat-sub">{s.sub}</dd>}
        </div>
      ))}
    </dl>
  );
}

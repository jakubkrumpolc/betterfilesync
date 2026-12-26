import { useEffect, useRef } from "react";
import { Icon } from "./Icon";

/** The top of a screen that was opened from the start screen. */
export default function BackHead(p: { title: string; onBack(): void }) {
  const back = useRef<HTMLButtonElement>(null);
  // The button that opened the screen is gone, and the focus with it.
  useEffect(() => back.current?.focus(), []);
  return (
    <header className="history-head">
      <button ref={back} type="button" className="back" aria-label="Back" onClick={p.onBack}>
        <Icon name="back" />
      </button>
      <h1>{p.title}</h1>
    </header>
  );
}

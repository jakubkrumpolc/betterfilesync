import {
  useEffect,
  useId,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { Icon } from "./Icon";

type ButtonProps = {
  variant: "primary" | "secondary" | "link";
} & Omit<ButtonHTMLAttributes<HTMLButtonElement>, "className">;

export function Button({ variant, type = "button", ...rest }: ButtonProps) {
  return <button type={type} className={`btn btn-${variant}`} {...rest} />;
}

export function Segmented<T extends string>(p: {
  options: { value: T; label: string }[];
  value: T;
  onChange(v: T): void;
  label: string;
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const move = (from: number, step: number) => {
    const n = p.options.length;
    const next = (from + step + n) % n;
    p.onChange(p.options[next].value);
    refs.current[next]?.focus();
  };
  const onKeyDown = (i: number) => (e: KeyboardEvent) => {
    if (e.key === "ArrowRight" || e.key === "ArrowDown") move(i, 1);
    else if (e.key === "ArrowLeft" || e.key === "ArrowUp") move(i, -1);
    else return;
    e.preventDefault();
  };
  return (
    <div className="segmented" role="radiogroup" aria-label={p.label}>
      {p.options.map((o, i) => {
        const on = o.value === p.value;
        return (
          <button
            key={o.value}
            ref={(el) => {
              refs.current[i] = el;
            }}
            type="button"
            role="radio"
            aria-checked={on}
            tabIndex={on ? 0 : -1}
            className={on ? "seg on" : "seg"}
            onClick={() => p.onChange(o.value)}
            onKeyDown={onKeyDown(i)}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}

/** A held Enter must not press a button again and again. */
function ignoreHeldEnter(e: KeyboardEvent) {
  if (e.key === "Enter" && e.repeat) e.preventDefault();
}

export function Checkbox(p: {
  checked: boolean;
  /** Checked, but not everything in it is. A click unchecks it. */
  mixed?: boolean;
  disabled?: boolean;
  /** Why it can't be changed here. Unlike `disabled`, it keeps the focus. */
  unavailable?: string;
  onChange(v: boolean): void;
  label: string;
  tabIndex?: number;
}) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={p.checked && p.mixed ? "mixed" : p.checked}
      aria-label={p.label}
      disabled={p.disabled}
      aria-disabled={p.unavailable !== undefined || undefined}
      title={p.unavailable}
      tabIndex={p.tabIndex}
      className={p.checked ? "cb on" : "cb"}
      onKeyDown={ignoreHeldEnter}
      onClick={() => {
        if (!p.disabled && p.unavailable === undefined) p.onChange(!p.checked);
      }}
    >
      {p.checked && <Icon name={p.mixed ? "minus" : "check"} />}
    </button>
  );
}

/** Something that is on or off, and takes effect at once. */
export function Switch(p: { on: boolean; onChange(on: boolean): void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={p.on}
      aria-label={p.label}
      className={p.on ? "switch on" : "switch"}
      onKeyDown={ignoreHeldEnter}
      onClick={() => p.onChange(!p.on)}
    >
      <i />
    </button>
  );
}

export function Bar({
  fraction,
  height = 6,
  label,
}: {
  fraction: number;
  height?: number;
  label?: string;
}) {
  const f = Number.isFinite(fraction) ? Math.min(1, Math.max(0, fraction)) : 0;
  return (
    <div
      className="bar"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(f * 100)}
      style={{ height }}
    >
      <i style={{ width: `${f * 100}%` }} />
    </div>
  );
}

const FOCUSABLE =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function Dialog(p: {
  title: string;
  /** Without it the dialog can't be closed. */
  onClose?(): void;
  children: ReactNode;
}) {
  const titleId = useId();
  const box = useRef<HTMLDivElement>(null);
  const onClose = useRef(p.onClose);
  onClose.current = p.onClose;

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const first = box.current?.querySelector<HTMLElement>(FOCUSABLE);
    (first ?? box.current)?.focus();
    return () => opener?.focus();
  }, []);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose.current?.();
    } else if (e.key === "Tab" && box.current) {
      const items = [...box.current.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
        (el) => el.tabIndex >= 0,
      );
      if (items.length === 0) {
        e.preventDefault();
        return;
      }
      const firstItem = items[0];
      const lastItem = items[items.length - 1];
      const active = document.activeElement;
      if (e.shiftKey && (active === firstItem || active === box.current)) {
        e.preventDefault();
        lastItem.focus();
      } else if (!e.shiftKey && active === lastItem) {
        e.preventDefault();
        firstItem.focus();
      }
    }
  };

  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && p.onClose?.()}>
      <div
        ref={box}
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onKeyDown={onKeyDown}
      >
        <div className="dialog-head">
          <h2 id={titleId}>{p.title}</h2>
          {p.onClose && (
            <button type="button" className="dialog-x" aria-label="Close" onClick={p.onClose}>
              <Icon name="close" />
            </button>
          )}
        </div>
        <div className="dialog-body">{p.children}</div>
      </div>
    </div>
  );
}

export function Menu(p: {
  label: string;
  items: { label: string; onSelect(): void }[];
  tabIndex?: number;
  /** Opens above the button, for one near the bottom of a scrolling box. */
  up?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const items = useRef<(HTMLButtonElement | null)[]>([]);

  useEffect(() => {
    if (open) items.current[0]?.focus();
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  const close = () => {
    setOpen(false);
    button.current?.focus();
  };

  const onMenuKey = (e: KeyboardEvent) => {
    const n = p.items.length;
    const at = items.current.findIndex((el) => el === document.activeElement);
    if (e.key === "ArrowDown") items.current[(at + 1) % n]?.focus();
    else if (e.key === "ArrowUp") items.current[(at - 1 + n) % n]?.focus();
    else if (e.key === "Escape") close();
    else if (e.key === "Tab") setOpen(false);
    else return;
    if (e.key !== "Tab") {
      e.preventDefault();
      e.stopPropagation();
    }
  };

  return (
    <div className={p.up ? "menu up" : "menu"} ref={root} onKeyDown={ignoreHeldEnter}>
      <button
        ref={button}
        type="button"
        className="btn btn-secondary"
        aria-haspopup="menu"
        aria-expanded={open}
        tabIndex={p.tabIndex}
        onClick={() => setOpen((o) => !o)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" && !open) {
            e.preventDefault();
            setOpen(true);
          }
        }}
      >
        {p.label}
        <Icon name="chevronDown" />
      </button>
      {open && (
        <div className="menu-list" role="menu" aria-label={p.label} onKeyDown={onMenuKey}>
          {p.items.map((it, i) => (
            <button
              key={it.label}
              ref={(el) => {
                items.current[i] = el;
              }}
              type="button"
              role="menuitem"
              className="menu-item"
              onClick={() => {
                setOpen(false);
                button.current?.focus();
                it.onSelect();
              }}
            >
              {it.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** Something that went wrong, until the user closes it. */
export function Banner(p: { text: string; onClose(): void }) {
  return (
    <div className="banner" role="alert">
      <Icon name="warning" />
      <span>{p.text}</span>
      <button type="button" aria-label="Close" onClick={p.onClose}>
        <Icon name="close" />
      </button>
    </div>
  );
}

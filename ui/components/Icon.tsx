import type { ReactNode } from "react";

export type IconName =
  | "pc"
  | "drive"
  | "server"
  | "swap"
  | "back"
  | "arrowRight"
  | "arrowBoth"
  | "folder"
  | "chevronRight"
  | "chevronDown"
  | "check"
  | "warning"
  | "info"
  | "plus"
  | "pencil"
  | "minus"
  | "equals"
  | "gear"
  | "history"
  | "calendar"
  | "close"
  | "search"
  | "file"
  | "link";

const dot = (cx: number, cy: number, r: number) => (
  <circle key={`${cx}-${cy}`} cx={cx} cy={cy} r={r} fill="currentColor" stroke="none" />
);

// 24x24 line icons. The ones from the mockups are copied; the rest match their style.
const SHAPES: Record<IconName, ReactNode> = {
  pc: (
    <>
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <path d="M8.5 20h7M12 16v4" />
    </>
  ),
  drive: (
    <>
      <rect x="2.5" y="6.5" width="19" height="11" rx="2.5" />
      <path d="M6 12h7" />
      {dot(17.5, 12, 1.1)}
    </>
  ),
  server: (
    <>
      <rect x="4" y="3" width="16" height="18" rx="2.5" />
      <path d="M4 9h16M4 15h16M11 6h6M11 12h6M11 18h6" />
      {dot(7.5, 6, 0.9)}
      {dot(7.5, 12, 0.9)}
      {dot(7.5, 18, 0.9)}
    </>
  ),
  swap: <path d="M5 8h14M15 4l4 4-4 4M19 16H5M9 12l-4 4 4 4" />,
  back: <path d="M20 12H5M10 7l-5 5 5 5" />,
  arrowRight: <path d="M4 12h15M14 7l5 5-5 5" />,
  arrowBoth: <path d="M4 12h16M8 8l-4 4 4 4M16 8l4 4-4 4" />,
  folder: (
    <path d="M3 7.5A1.5 1.5 0 0 1 4.5 6h4l2 2h9A1.5 1.5 0 0 1 21 9.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z" />
  ),
  chevronRight: <path d="M10 7l5 5-5 5" />,
  chevronDown: <path d="M7 10l5 5 5-5" />,
  check: <path d="M5 12.5l4.5 4.5L19 7.5" />,
  warning: (
    <>
      <path d="M12 3.5 2.5 20h19z" />
      <path d="M12 10v4.5" />
      {dot(12, 17.2, 0.9)}
    </>
  ),
  info: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11v5.5" />
      {dot(12, 7.8, 0.9)}
    </>
  ),
  plus: <path d="M12 5v14M5 12h14" />,
  pencil: <path d="M4 20h4L19 9l-4-4L4 16z" />,
  minus: <path d="M5 12h14" />,
  equals: <path d="M5 9h14M5 15h14" />,
  gear: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M10.3 5.1L10.7 2.5L13.3 2.5L13.7 5.1L15.7 5.9L17.8 4.3L19.7 6.2L18.1 8.3L18.9 10.3L21.5 10.7L21.5 13.3L18.9 13.7L18.1 15.7L19.7 17.8L17.8 19.7L15.7 18.1L13.7 18.9L13.3 21.5L10.7 21.5L10.3 18.9L8.3 18.1L6.2 19.7L4.3 17.8L5.9 15.7L5.1 13.7L2.5 13.3L2.5 10.7L5.1 10.3L5.9 8.3L4.3 6.2L6.2 4.3L8.3 5.9z" />
    </>
  ),
  history: <path d="M4 12a8 8 0 1 0 2.6-5.9L4 8.5M4 4v4.5h4.5M12 7.5V12l3 2" />,
  calendar: (
    <>
      <rect x="3.5" y="5" width="17" height="15.5" rx="2" />
      <path d="M3.5 10h17M8 3v4M16 3v4" />
    </>
  ),
  close: <path d="M6 6l12 12M18 6L6 18" />,
  search: (
    <>
      <circle cx="10.5" cy="10.5" r="6.5" />
      <path d="M15.5 15.5L21 21" />
    </>
  ),
  file: (
    <>
      <path d="M6 3h8l5 5v11.5A1.5 1.5 0 0 1 17.5 21h-11A1.5 1.5 0 0 1 5 19.5v-15A1.5 1.5 0 0 1 6.5 3z" />
      <path d="M14 3v5h5" />
    </>
  ),
  link: (
    <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />
  ),
};

export function Icon({ name }: { name: IconName }) {
  return (
    <svg
      className="ic"
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {SHAPES[name]}
    </svg>
  );
}

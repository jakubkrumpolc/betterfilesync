import type { CSSProperties, KeyboardEvent } from "react";
import type { ItemRowView } from "../../bindings/ItemRowView";
import type { Resolution } from "../../bindings/Resolution";
import type { Sides } from "../../bindings/Sides";
import { Checkbox, Menu } from "../../components/controls";
import { Icon, type IconName } from "../../components/Icon";
import { fmtBytes, fmtTime, plural } from "../../lib/format";
import { actionLabel } from "../../lib/text";

export const ROW_HEIGHT = 36;

/** The icon beside an action, and the class that colours it. */
function actionIcon(row: ItemRowView): [IconName, string] {
  if (row.category === "skipped") return ["info", "quiet"];
  if (!row.included) return ["close", "quiet"];
  switch (row.action.type) {
    case "copy":
      return ["plus", "new"];
    case "replace":
      return row.category === "remove" ? ["minus", "remove"] : ["pencil", "changed"];
    case "renameCase":
      return ["pencil", "changed"];
    case "move":
      return ["arrowRight", "changed"];
    case "moveAway":
      return ["arrowRight", "quiet"];
    case "remove":
      return ["minus", "remove"];
    case "keepBoth":
      return ["arrowBoth", "changed"];
    case "nothing":
      if (row.category === "conflict") return ["warning", "remove"];
      return row.category === "same" ? ["equals", "quiet"] : ["info", "quiet"];
  }
}

/** The size on the side the action takes the file from. */
function size(row: ItemRowView): string {
  if (row.folder) return row.folder.files > 0 ? fmtBytes(row.folder.bytes) : "";
  if (row.kind === "dir") return "";
  const { action } = row;
  const fromRight =
    (action.type === "copy" && action.to === "left") ||
    ((action.type === "replace" || action.type === "move") && action.on === "left");
  const meta = fromRight ? row.right : (row.left ?? row.right);
  return meta ? fmtBytes(meta.size) : "";
}

const FOLDER_LEFT_OUT = "Its folder is left out. Tick the folder to include it.";
/** Deeper folders are not indented further, or no room is left for names. */
const MAX_INDENT = 8;

/** What the action column says; `row.folder` adds what is in the folder. */
function rowLabel(row: ItemRowView, names: Sides<string>): string {
  const mismatch = row.note?.type === "conflict" && row.note.conflict.type === "kindMismatch";
  const own =
    mismatch && row.included
      ? "File on one side, folder on the other"
      : actionLabel(row, names);
  if (row.folder === null) return own;
  const { files, folders, matches } = row.folder;
  const inside =
    files > 0 ? plural(files, "file", "files") : plural(folders, "folder", "folders");
  // A folder that is only there for what is in it has nothing to say itself.
  return matches || !row.included ? `${own}, ${inside}` : inside;
}

export default function FileRow(p: {
  index: number;
  top: number;
  /** Undefined while its page is on the way, or after it failed. */
  row: ItemRowView | undefined;
  failed: boolean;
  names: Sides<string>;
  twoWay: boolean;
  /** 0 for the one row (and its controls) that Tab reaches. */
  tabIndex: number;
  /** Near the bottom, so its menu opens upwards. */
  low: boolean;
  register(el: HTMLDivElement | null): void;
  onFocus(): void;
  onKeyDown(e: KeyboardEvent<HTMLDivElement>): void;
  onTick(checked: boolean): void;
  onToggle(open: boolean): void;
  onResolve(resolution: Resolution | null): void;
}) {
  const { row, names, tabIndex } = p;
  const folder = row?.folder ?? null;
  const props = {
    ref: p.register,
    role: "row",
    "aria-rowindex": p.index + 2,
    "aria-level": row && row.depth + 1,
    "aria-expanded": folder?.open,
    tabIndex,
    style: { top: p.top, height: ROW_HEIGHT } as CSSProperties,
    onFocus: p.onFocus,
    onKeyDown: p.onKeyDown,
  };
  if (row === undefined) {
    return (
      <div {...props} className="file-row file-cols off">
        <span role="gridcell" />
        <span role="gridcell">{p.failed ? "" : "Loading…"}</span>
      </div>
    );
  }

  const cut = row.path.lastIndexOf("\\");
  const name = row.path.slice(cut + 1);
  const note = row.note?.type === "conflict" ? row.note.conflict.type : null;
  // A choice for a left-out item would change nothing.
  const choose = p.twoWay && note !== null && note !== "kindMismatch" && row.included;
  const label = rowLabel(row, names);
  const indent = Math.min(row.depth, MAX_INDENT) * 18;
  const [icon, tone] = actionIcon(row);
  const time = (ms: number | undefined) => {
    if (row.kind === "dir") return "";
    return ms === undefined ? "—" : fmtTime(ms);
  };
  // With one file there is nothing to keep two of; the engine would do nothing.
  const two = row.kind === "file" && row.left !== null && row.right !== null;
  const keep = (label: string, resolution: Resolution | null) => ({
    label,
    onSelect: () => p.onResolve(resolution),
  });

  return (
    <div {...props} className={row.included ? "file-row file-cols" : "file-row file-cols off"}>
      <span role="gridcell">
        {row.category !== "skipped" && (
          <Checkbox
            checked={row.included}
            mixed={folder?.partlyLeftOut}
            label={name}
            tabIndex={tabIndex}
            unavailable={row.folderLeftOut ? FOLDER_LEFT_OUT : undefined}
            onChange={p.onTick}
          />
        )}
      </span>
      <span
        role="gridcell"
        className={folder ? "file-name holds" : "file-name"}
        style={{ paddingLeft: indent }}
      >
        {folder ? (
          <button
            type="button"
            className="chev"
            // The arrow keys do the same on the row.
            tabIndex={-1}
            aria-label={`${folder.open ? "Collapse" : "Expand"} ${name}`}
            onClick={() => p.onToggle(!folder.open)}
          >
            <Icon name={folder.open ? "chevronDown" : "chevronRight"} />
          </button>
        ) : (
          <span className="chev-room" />
        )}
        <Icon name={folder || row.kind === "dir" ? "folder" : "file"} />
        <span
          className="cut path"
          title={row.path}
          onClick={folder ? () => p.onToggle(!folder.open) : undefined}
        >
          {name}
        </span>
      </span>
      <span role="gridcell" className="file-action">
        {(folder === null || folder.matches || !row.included) && (
          <span className={`tone ${tone}`}>
            <Icon name={icon} />
          </span>
        )}
        <span className="two-lines" title={label}>
          {label}
        </span>
        {choose && (
          // Keyed by item: an open menu must not move on to another file.
          <Menu
            key={row.key}
            label="Choose"
            tabIndex={tabIndex}
            up={p.low}
            items={[
              keep(`Keep ${names.left}'s`, "keepLeft"),
              keep(`Keep ${names.right}'s`, "keepRight"),
              ...(two ? [keep("Keep both", "keepBoth")] : []),
              keep("Leave alone", null),
            ]}
          />
        )}
      </span>
      <span role="gridcell" className="file-size">
        {size(row)}
      </span>
      <span role="gridcell" className="file-time two-lines">
        {time(row.left?.modifiedMs)}
      </span>
      <span role="gridcell" className="file-time two-lines">
        {time(row.right?.modifiedMs)}
      </span>
    </div>
  );
}

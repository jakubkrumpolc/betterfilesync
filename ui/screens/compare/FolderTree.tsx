import {
  type Dispatch,
  type KeyboardEvent,
  memo,
  useCallback,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useApi } from "../../api";
import type { FolderRowView } from "../../bindings/FolderRowView";
import { Bar, Button, Checkbox } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { fmtBytes } from "../../lib/format";
import { rowDescription, settingsErrorText } from "../../lib/text";
import { changeSelection, loadRows } from "../../runs";
import { type Action, type AppState, compareRun } from "../../state";

/** One row on screen, with where it sits in the tree. */
type Line = {
  id: string;
  row: FolderRowView;
  level: number;
  /** A folder above it is left out. */
  off: boolean;
  /** null when there is nothing to open. */
  open: boolean | null;
  /** The largest `transferBytes` among its siblings. */
  max: number;
};

/** The loose-files row has its folder's path and key, so those don't identify it. */
const idOf = (row: FolderRowView) => `${row.looseFiles ? "files" : "folder"}:${row.path}`;
const nameOf = (row: FolderRowView) =>
  row.looseFiles ? "Loose files" : row.path.slice(row.path.lastIndexOf("\\") + 1);
const unchanged = (row: FolderRowView) =>
  !row.leftOut &&
  !row.partlyLeftOut &&
  row.new +
    row.moved +
    row.changed +
    row.remove +
    row.conflicts +
    row.newFolders +
    row.removeFolders ===
    0;

/** The open part of the tree, in screen order. */
function lines(
  rowsByParent: AppState["rowsByParent"],
  expanded: Set<string>,
  showUnchanged: boolean,
): Line[] {
  const out: Line[] = [];
  const walk = (parent: string, level: number, off: boolean) => {
    const rows = rowsByParent[parent] ?? [];
    const max = rows.reduce((m, r) => Math.max(m, r.transferBytes), 0);
    for (const row of rows) {
      if (!showUnchanged && unchanged(row)) continue;
      const folder = !row.looseFiles && row.hasSubfolders;
      const open = folder ? expanded.has(row.path) : null;
      out.push({ id: idOf(row), row, level, off, open, max });
      if (open) walk(row.path, level + 1, off || row.leftOut);
    }
  };
  walk("", 1, false);
  return out;
}

type RowActions = {
  focused(id: string): void;
  keyDown(e: KeyboardEvent<HTMLDivElement>, id: string): void;
  tick(row: FolderRowView, included: boolean): void;
  toggle(row: FolderRowView, open: boolean): void;
  alwaysLeaveOut(row: FolderRowView): void;
  register(id: string, el: HTMLDivElement | null): void;
};

const Row = memo(function Row(
  p: Line & { active: boolean; always: boolean; error: string | undefined; actions: RowActions },
) {
  const { id, row, level, off, open, actions } = p;
  const name = nameOf(row);
  const out = off || row.leftOut;
  const descriptionId = useId();
  const tab = p.active ? 0 : -1;
  const offer = row.leftOut && !off && !row.looseFiles && !p.always;
  // Under a left-out folder nothing is copied, whatever the row itself says.
  const description = rowDescription({ ...row, leftOut: out }, p.always);
  const register = useCallback(
    (el: HTMLDivElement | null) => actions.register(id, el),
    [actions, id],
  );

  return (
    <div
      ref={register}
      role="treeitem"
      className={`frow${out ? " off" : ""}${row.looseFiles ? " loose" : ""}`}
      style={{ "--indent": `${(level - 1) * 24}px` } as React.CSSProperties}
      aria-label={name}
      aria-describedby={descriptionId}
      aria-level={level}
      aria-expanded={open ?? undefined}
      aria-checked={out ? false : row.partlyLeftOut ? "mixed" : true}
      aria-disabled={off || undefined}
      tabIndex={tab}
      onFocus={() => actions.focused(id)}
      onKeyDown={(e) => actions.keyDown(e, id)}
    >
      <Checkbox
        checked={!out}
        mixed={row.partlyLeftOut}
        disabled={off}
        label={name}
        tabIndex={-1}
        onChange={(v) => actions.tick(row, v)}
      />
      {open === null ? (
        <span />
      ) : (
        <button
          type="button"
          className="chev"
          tabIndex={-1}
          aria-label={`${open ? "Collapse" : "Expand"} ${name}`}
          onClick={() => actions.toggle(row, !open)}
        >
          <Icon name={open ? "chevronDown" : "chevronRight"} />
        </button>
      )}
      <span className="fold">{!row.looseFiles && <Icon name="folder" />}</span>
      <span className="fname" title={name}>
        {name}
      </span>
      <span className="what" id={descriptionId}>
        {description.split(", ").map((part, i) => (
          <span key={i}>
            {i > 0 && ", "}
            <span className={part.endsWith(" to remove") ? "d" : undefined}>{part}</span>
          </span>
        ))}
        {p.always && row.leftOut && (
          // Saved after this compare, so folders of that name elsewhere are
          // still in it.
          <span className="row-note">Compare again to leave it out everywhere.</span>
        )}
        {p.error !== undefined && (
          <span className="row-error" role="alert">
            {p.error}
          </span>
        )}
      </span>
      {offer ? (
        <span className="always">
          <Button variant="link" tabIndex={tab} onClick={() => actions.alwaysLeaveOut(row)}>
            Always leave out
          </Button>
        </span>
      ) : out ? (
        <span />
      ) : (
        <Bar fraction={p.max > 0 ? row.transferBytes / p.max : 0} />
      )}
      <span className="size">{fmtBytes(row.transferBytes)}</span>
    </div>
  );
});

export default function FolderTree(p: { state: AppState; dispatch: Dispatch<Action> }) {
  const { state, dispatch } = p;
  const api = useApi();
  const [showUnchanged, setShowUnchanged] = useState(false);
  const [active, setActive] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});

  const shown = useMemo(
    () => lines(state.rowsByParent, new Set(state.expanded), showUnchanged),
    [state.rowsByParent, state.expanded, showUnchanged],
  );
  const index = useMemo(() => new Map(shown.map((l, i) => [l.id, i])), [shown]);

  const elements = useRef(new Map<string, HTMLDivElement>());
  /** The row that has the focus, or had it when it left the screen. */
  const focused = useRef<string | null>(null);
  /** Where the active row was, to find its neighbour if it goes away. */
  const lastIndex = useRef(0);
  const at = active === null ? undefined : index.get(active);
  const activeId =
    at !== undefined ? active : (shown[Math.min(lastIndex.current, shown.length - 1)]?.id ?? null);

  useLayoutEffect(() => {
    if (activeId !== null) lastIndex.current = index.get(activeId) ?? 0;
    // A focused row that left the screen takes the focus with it.
    const lost = focused.current !== null && !index.has(focused.current);
    if (lost && document.activeElement === document.body && activeId !== null) {
      elements.current.get(activeId)?.focus();
    }
  }, [activeId, index]);

  // The rows keep one set of callbacks, so that only changed rows render again.
  const latest = useRef({ state, shown, index });
  latest.current = { state, shown, index };
  const adding = useRef(new Set<string>());

  const actions = useMemo<RowActions>(() => {
    const focus = (i: number) => {
      const line = latest.current.shown[i];
      if (line) elements.current.get(line.id)?.focus();
    };
    const tick = (row: FolderRowView, included: boolean) => {
      const { expanded } = latest.current.state;
      setErrors(({ [idOf(row)]: _, ...rest }) => rest);
      changeSelection(api, dispatch, compareRun(latest.current.state), () =>
        row.looseFiles
          ? api.setLooseFiles(row.path, included, expanded)
          : api.setLeftOut(row.key, !included, expanded),
      );
    };
    const toggle = (row: FolderRowView, open: boolean) => {
      if (!open) return dispatch({ type: "collapseFolder", path: row.path });
      dispatch({ type: "expandFolder", path: row.path });
      loadRows(api, dispatch, compareRun(latest.current.state), row.path);
    };
    return {
      tick,
      toggle,
      focused: (id) => {
        focused.current = id;
        setActive(id);
      },
      register: (id, el) => {
        if (el) elements.current.set(id, el);
        else elements.current.delete(id);
      },
      keyDown: (e, id) => {
        const { shown, index } = latest.current;
        const i = index.get(id);
        if (i === undefined || e.ctrlKey || e.altKey || e.metaKey) return;
        const { row, level, off, open } = shown[i];
        if (e.key === "ArrowDown") focus(i + 1);
        else if (e.key === "ArrowUp") focus(i - 1);
        else if (e.key === "ArrowRight") {
          if (open === false) toggle(row, true);
          else if (open && shown[i + 1]?.level > level) focus(i + 1);
        } else if (e.key === "ArrowLeft") {
          if (open) {
            toggle(row, false);
            // The key may have come from a control inside the row.
            focus(i);
          } else {
            let up = i - 1;
            while (up >= 0 && shown[up].level >= level) up--;
            focus(up);
          }
        } else if (e.key === " " && e.target === e.currentTarget) {
          // On a control inside the row, Space presses that control. A held
          // key must not flip the folder back and forth.
          if (!off && !e.repeat) tick(row, row.leftOut);
        } else return;
        e.preventDefault();
      },
      alwaysLeaveOut: (row) => {
        const id = idOf(row);
        if (adding.current.has(id)) return;
        adding.current.add(id);
        const run = compareRun(latest.current.state);
        api
          .settingsAdd(nameOf(row))
          .then(
            (result) => {
              if (result.type === "saved") {
                // The link is about to go; if it has the focus, the row takes it.
                const el = elements.current.get(id);
                if (el?.querySelector(".always")?.contains(document.activeElement)) el.focus();
                dispatch({ type: "alwaysLeftOut", run, key: row.key });
              } else {
                const text = settingsErrorText(result.error);
                setErrors((all) => ({ ...all, [id]: text }));
              }
            },
            (error) => {
              console.error("FastFileSync: could not save the setting", error);
              dispatch({ type: "setBanner", text: "Couldn't save the setting." });
            },
          )
          .finally(() => adding.current.delete(id));
      },
    };
  }, [api, dispatch]);

  const always = new Set(state.alwaysLeftOut);
  return (
    <section className="folders">
      <header className="fhead">
        <h2>Folders</h2>
        <span className="hint">Untick a folder to leave it out</span>
        <span className="toggle">
          <Button
            variant="link"
            aria-pressed={showUnchanged}
            onClick={() => setShowUnchanged((v) => !v)}
          >
            Show unchanged
          </Button>
        </span>
        <Button
          variant="link"
          onClick={() =>
            dispatch({
              type: "goTo",
              view: { name: "files", categories: [], title: "All files" },
            })
          }
        >
          Show all files
        </Button>
      </header>
      {shown.length > 0 && (
        <div
          className="flist"
          role="tree"
          aria-label="Folders"
          onBlur={(e) => {
            // Leaving for somewhere else; a removed row has no destination.
            if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) {
              focused.current = null;
            }
          }}
        >
          {shown.map((line) => (
            <Row
              key={line.id}
              {...line}
              active={line.id === activeId}
              always={!line.row.looseFiles && always.has(line.row.key)}
              error={errors[line.id]}
              actions={actions}
            />
          ))}
        </div>
      )}
    </section>
  );
}

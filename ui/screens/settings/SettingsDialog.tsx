import {
  type FormEvent,
  type KeyboardEvent,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useApi } from "../../api";
import type { SettingsResult } from "../../bindings/SettingsResult";
import type { SettingsView } from "../../bindings/SettingsView";
import type { ThemeChoice } from "../../bindings/ThemeChoice";
import { Button, Dialog, Segmented, Switch } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { settingsErrorText, settingsProblemText } from "../../lib/text";
import { useUpdates } from "../../updates/Updates";
import "./settings.css";
import { useSaved } from "./useSaved";
import WhatsNew from "./WhatsNew";

const THEMES: { value: ThemeChoice; label: string }[] = [
  { value: "auto", label: "Auto" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

function ChoiceError({ error }: { error: string | null }) {
  if (error === null) return null;
  return (
    <p className="settings-error" role="alert">
      {error}
    </p>
  );
}

/** A setting that is on or off, with what it does. */
function onOff(choice: ReturnType<typeof useSaved<boolean>>, name: string, what: string) {
  if (choice.value === null) return null;
  return (
    <section className="settings-choice">
      <div>
        <h3>{name}</h3>
        <p>{what}</p>
      </div>
      <Switch label={name} on={choice.value} onChange={choice.pick} />
      <ChoiceError error={choice.error} />
    </section>
  );
}

export default function SettingsDialog(p: { onClose(): void }) {
  const api = useApi();
  const [settings, setSettings] = useState<SettingsView | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const theme = useSaved(api.settingsSetTheme, (view) => view.theme);
  const findMoves = useSaved(api.settingsSetFindMoves, (view) => view.findMoves);
  const keepScreenOn = useSaved(api.settingsSetKeepScreenOn, (view) => view.keepScreenOn);
  const measureSpeed = useSaved(api.settingsSetMeasureSpeed, (view) => view.measureSpeed);
  const checkUpdates = useSaved(api.settingsSetCheckUpdates, (view) => view.checkUpdates);
  const updates = useUpdates();
  const [version, setVersion] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [showBuiltIn, setShowBuiltIn] = useState(false);
  const [showNews, setShowNews] = useState(false);
  const errorId = useId();
  const builtInId = useId();

  /** One change at a time: answers that overtake each other would show an old list. */
  const changing = useRef(false);
  const names = useRef<HTMLUListElement>(null);
  const input = useRef<HTMLInputElement>(null);
  /** Where the removed name was, until the focus has been moved on from it. */
  const removedAt = useRef<number | null>(null);

  useEffect(() => {
    let live = true;
    api.settingsGet().then(
      (view) => {
        if (!live) return;
        setSettings(view);
        for (const choice of [theme, findMoves, measureSpeed, keepScreenOn, checkUpdates]) {
          choice.loaded(view);
        }
      },
      (e) => {
        console.error("FastFileSync: could not read the settings", e);
        if (live) setLoadFailed(true);
      },
    );
    api.appVersion().then(
      (v) => {
        if (live) setVersion(v);
      },
      (e) => console.error("FastFileSync: could not read the version", e),
    );
    return () => {
      live = false;
    };
  }, [api]);

  // The focused remove button went with its name: take the one now in its
  // place, else the last one, else the input.
  useLayoutEffect(() => {
    const at = removedAt.current;
    if (at === null) return;
    removedAt.current = null;
    if (document.activeElement !== document.body) return;
    const buttons = names.current?.querySelectorAll("button") ?? [];
    (buttons[Math.min(at, buttons.length - 1)] ?? input.current)?.focus();
  }, [settings]);

  const change = async (call: () => Promise<SettingsResult>, onSaved: () => void) => {
    if (changing.current) return;
    changing.current = true;
    setError(null);
    try {
      const result = await call();
      if (result.type === "saved") {
        onSaved();
        setSettings(result.settings);
      } else {
        setError(settingsErrorText(result.error));
      }
    } catch (e) {
      console.error("FastFileSync: could not change the settings", e);
      setError(settingsErrorText({ type: "couldNotSave", detail: String(e) }));
    } finally {
      changing.current = false;
    }
  };

  const add = (e: FormEvent) => {
    e.preventDefault();
    const typed = name;
    change(
      () => api.settingsAdd(typed.trim()),
      // Whatever was typed meanwhile stays.
      () => setName((now) => (now === typed ? "" : now)),
    );
  };

  const remove = (gone: string, index: number) =>
    change(
      () => api.settingsRemove(gone),
      () => (removedAt.current = index),
    );

  const problem = settings?.problem && settingsProblemText(settings.problem);

  /** Held down, Enter would add again, or remove one name after another. */
  const ignoreHeldEnter = (e: KeyboardEvent) => {
    if (e.key === "Enter" && e.repeat) e.preventDefault();
  };

  return (
    <>
      <Dialog title="Settings" onClose={p.onClose}>
        <div className="settings" onKeyDown={ignoreHeldEnter}>
          {theme.value !== null && (
            <section className="settings-choice">
              <div>
                <h3>Theme</h3>
                <p>Auto follows Windows.</p>
              </div>
              <Segmented label="Theme" options={THEMES} value={theme.value} onChange={theme.pick} />
              <ChoiceError error={theme.error} />
            </section>
          )}
          {onOff(
            findMoves,
            "Recognise moved and renamed files",
            "Moves them on the other side too, instead of copying them again.",
          )}
          {onOff(
            measureSpeed,
            "Test the speed when comparing",
            "Says how long a transfer will take, also between drives you haven't used yet. Writes test files to the destination before you press Sync, and deletes them.",
          )}
          {onOff(
            keepScreenOn,
            "Keep the screen on during a transfer",
            "The PC itself always stays awake until the transfer is done.",
          )}
          {onOff(
            checkUpdates,
            "Look for updates",
            "Asks GitHub for a new version when FastFileSync opens. Nothing is installed until you say so.",
          )}
          <h3>Always leave out</h3>
          <p>
            Folders and files with these names are skipped in every transfer. Use * as a wildcard.
          </p>
          {loadFailed && (
            <p className="settings-error" role="alert">
              Couldn't load your settings.
            </p>
          )}
          {problem && (
            <div className="settings-problem">
              <p className="settings-error" role="alert">
                {problem.strong}
                {problem.rest}
              </p>
              {settings.problem === "damaged" && (
                <Button
                  variant="secondary"
                  onClick={() => change(api.settingsAcceptProblem, () => input.current?.focus())}
                >
                  I have looked through them
                </Button>
              )}
            </div>
          )}
          {settings && (
            <>
              {settings.alwaysLeaveOut.length > 0 && (
                <ul ref={names} className="settings-names" aria-label="Always leave out">
                  {settings.alwaysLeaveOut.map((n, i) => (
                    <li key={n}>
                      <span title={n}>{n}</span>
                      <button type="button" aria-label={`Remove ${n}`} onClick={() => remove(n, i)}>
                        <Icon name="close" />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              <form className="settings-add" onSubmit={add}>
                <input
                  ref={input}
                  type="text"
                  aria-label="Name to leave out"
                  aria-invalid={error !== null}
                  aria-describedby={error === null ? undefined : errorId}
                  placeholder="Name, such as node_modules"
                  spellCheck={false}
                  autoComplete="off"
                  value={name}
                  onChange={(e) => {
                    setName(e.target.value);
                    setError(null);
                  }}
                />
                <Button variant="secondary" type="submit">
                  Add
                </Button>
              </form>
              {error && (
                <p id={errorId} className="settings-error" role="alert">
                  {error}
                </p>
              )}
              <p className="settings-note">Changes apply the next time you compare.</p>
              <button
                type="button"
                className="settings-disclosure"
                aria-expanded={showBuiltIn}
                aria-controls={showBuiltIn ? builtInId : undefined}
                onClick={() => setShowBuiltIn((open) => !open)}
              >
                <Icon name={showBuiltIn ? "chevronDown" : "chevronRight"} />
                Show built-in names
              </button>
              {showBuiltIn && (
                <ul id={builtInId} className="settings-builtin" aria-label="Built-in names">
                  {settings.builtIn.map((n) => (
                    <li key={n}>{n}</li>
                  ))}
                </ul>
              )}
            </>
          )}
          <div className="settings-version">
            {version !== null && <span>FastFileSync {version}</span>}
            <div>
              <Button variant="link" onClick={updates.check}>
                Check for updates
              </Button>
              <Button variant="link" onClick={() => setShowNews(true)}>
                What's new
              </Button>
            </div>
          </div>
          <div className="settings-update" role="status">
            {updates.checking && "Checking…"}
            {!updates.checking && updates.answer}
            {!updates.checking && updates.found !== null && (
              <>
                <span>FastFileSync {updates.found.version} is available</span>
                <Button variant="primary" onClick={updates.install}>
                  Update and restart
                </Button>
              </>
            )}
          </div>
        </div>
      </Dialog>
      {showNews && <WhatsNew onClose={() => setShowNews(false)} />}
    </>
  );
}

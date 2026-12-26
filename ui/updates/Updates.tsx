import { createContext, type ReactNode, useContext, useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { UpdateProgress } from "../bindings/UpdateProgress";
import type { UpdateView } from "../bindings/UpdateView";
import { Bar, Button, Dialog } from "../components/controls";
import { subscription } from "../lib/subscribe";
import { updateFailureText } from "../lib/text";
import { holdSchedules } from "../runs";
import "./updates.css";

export type Updates = {
  /** The newer version, once a check has found one. */
  found: UpdateView | null;
  /** "Later": the start screen no longer mentions it until the app is opened again. */
  hidden: boolean;
  checking: boolean;
  /** What the last check the user asked for came to, if that isn't `found`. */
  answer: string | null;
  check(): void;
  later(): void;
  install(): void;
};

const none: Updates = {
  found: null,
  hidden: false,
  checking: false,
  answer: null,
  check: () => {},
  later: () => {},
  install: () => {},
};

export const UpdatesContext = createContext<Updates>(none);

export function useUpdates(): Updates {
  return useContext(UpdatesContext);
}

/** Looks for a new version when the app opens, and installs one when asked. */
export function UpdatesProvider(p: {
  /** Why it can't be installed now. */
  blocked?: string | null;
  children: ReactNode;
}) {
  const { blocked = null, children } = p;
  const api = useApi();
  const [found, setFound] = useState<UpdateView | null>(null);
  const [hidden, setHidden] = useState(false);
  const [checking, setChecking] = useState(false);
  const [answer, setAnswer] = useState<string | null>(null);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  /** One at a time, however fast the clicks. */
  const busy = useRef(false);

  // A check nobody asked for keeps its problems to itself.
  useEffect(() => {
    let live = true;
    api.updateCheck(false).then(
      (result) => {
        if (live && result.type === "available") setFound(result.update);
      },
      (error) => console.error("FastFileSync: could not check for updates", error),
    );
    return () => {
      live = false;
    };
  }, [api]);

  useEffect(
    () =>
      subscription(
        // One that comes after the end must not open the dialog again.
        api.onUpdateProgress((p) => setProgress((now) => (now === null ? null : p))),
      ),
    [api],
  );

  const check = async () => {
    if (busy.current) return;
    busy.current = true;
    setChecking(true);
    setAnswer(null);
    try {
      const result = await api.updateCheck(true);
      if (result.type === "available") {
        setFound(result.update);
        setHidden(false);
      } else if (result.type === "failed") {
        setAnswer("Couldn't check for updates. Check your internet connection and try again.");
      } else {
        setFound(null);
        setAnswer("You have the newest version.");
      }
    } catch (error) {
      console.error("FastFileSync: could not check for updates", error);
      setAnswer("Couldn't check for updates.");
    } finally {
      busy.current = false;
      setChecking(false);
    }
  };

  const install = async () => {
    if (busy.current) return;
    setFailure(blocked);
    setProgress({ done: 0, total: null });
    if (blocked !== null) return;
    busy.current = true;
    const release = holdSchedules(api);
    try {
      // The app closes before this comes back, unless something went wrong.
      const failed = await api.updateInstall();
      if (failed !== null) setFailure(updateFailureText(failed));
    } catch (error) {
      console.error("FastFileSync: could not install the update", error);
      setFailure("Couldn't install the update.");
    } finally {
      release();
      busy.current = false;
    }
  };

  const close = () => {
    setProgress(null);
    setFailure(null);
  };

  const updates: Updates = {
    found,
    hidden,
    checking,
    answer,
    check: () => void check(),
    later: () => setHidden(true),
    install: () => void install(),
  };
  return (
    <UpdatesContext.Provider value={updates}>
      {children}
      {progress !== null && found !== null && (
        <Dialog
          // A new one takes the focus, which its old buttons had.
          key={failure === null ? "updating" : "failed"}
          title={`Updating to ${found.version}`}
          onClose={failure === null ? undefined : close}
        >
          {failure === null ? (
            <div className="updating">
              <Bar
                label="Downloading the update"
                fraction={progress.total ? progress.done / progress.total : 0}
              />
              <p>FastFileSync closes to install the update, then opens again.</p>
            </div>
          ) : (
            <div className="updating">
              <p role="alert">{failure}</p>
              <div className="updating-actions">
                <Button variant="secondary" onClick={close}>
                  Not now
                </Button>
                <Button variant="primary" onClick={() => void install()}>
                  Try again
                </Button>
              </div>
            </div>
          )}
        </Dialog>
      )}
    </UpdatesContext.Provider>
  );
}

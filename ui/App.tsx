import { useEffect, useReducer, useRef } from "react";
import { type Api, ApiContext, realApi } from "./api";
import { Button, Dialog } from "./components/controls";
import { installNativeBehavior } from "./lib/native";
import { subscription } from "./lib/subscribe";
import { watchTheme } from "./lib/theme";
import CompareScreen from "./screens/compare/CompareScreen";
import Scanning from "./screens/compare/Scanning";
import FileList from "./screens/files/FileList";
import HistoryScreen from "./screens/history/HistoryScreen";
import SettingsDialog from "./screens/settings/SettingsDialog";
import DrivesScreen from "./screens/drives/DrivesScreen";
import QueueDone from "./screens/queue/QueueDone";
import SchedulesScreen from "./screens/schedules/SchedulesScreen";
import StartScreen from "./screens/start/StartScreen";
import TransferScreen from "./screens/sync/TransferScreen";
import { loadQueue } from "./runs";
import { type AppState, initialState, reducer } from "./state";
import { UpdatesProvider } from "./updates/Updates";
import { useSchedules } from "./useSchedules";

type Props = {
  api?: Api;
  /** The state to start in; demo mode passes a screen's state. */
  initial?: AppState;
  /** Forces the theme; demo mode only. */
  theme?: "light" | "dark";
};

const QUEUE_LOST =
  "An update closes FastFileSync, which empties the queue. Run the queue or remove what is in it, then update.";

const SCHEDULE_LOST =
  "A scheduled transfer is about to run, and an update closes FastFileSync. Update once it is done.";

export default function App({ api = realApi, initial = initialState, theme }: Props) {
  const [state, dispatch] = useReducer(reducer, initial);
  const shown = useRef(false);

  useEffect(() => {
    const removeNative = installNativeBehavior(window);
    const stopTheme = watchTheme(document.documentElement, api, theme);
    // After the first paint. The window must show whatever else fails.
    const frame = requestAnimationFrame(() => {
      if (shown.current) return;
      shown.current = true;
      api.showWindow().catch((error) => console.error("FastFileSync: could not show the window", error));
    });
    return () => {
      cancelAnimationFrame(frame);
      stopTheme();
      removeNative();
    };
  }, [api, theme]);

  // How the last new pair was checked is how the next one starts.
  useEffect(() => {
    api.settingsGet().then(
      ({ checkCopies }) => dispatch({ type: "settingsLoaded", checkCopies }),
      (error) => console.error("FastFileSync: could not read the settings", error),
    );
  }, [api]);

  useEffect(() => void loadQueue(api, dispatch), [api]);
  const scheduleWaits = useSchedules(api, state, dispatch);

  // The estimate was for the compare that has been left.
  const comparing = state.view.name === "compare" || state.view.name === "files";
  const unwanted = state.measuring && !comparing;
  useEffect(() => {
    if (!unwanted) return;
    api.stopSpeedTest().catch((error) => {
      console.error("FastFileSync: could not stop the speed test", error);
    });
  }, [api, unwanted]);

  // Here rather than on the Comparing screen, so no early event is missed.
  useEffect(
    () =>
      subscription(
        api.onCompareProgress(({ side, entries }) =>
          dispatch({ type: "scanProgress", side, entries }),
        ),
      ),
    [api],
  );

  // The first events can come before the Syncing screen is up.
  useEffect(
    () =>
      subscription(
        api.onSyncProgress((progress) => dispatch({ type: "syncProgress", progress })),
      ),
    [api],
  );

  const latest = useRef(state);
  latest.current = state;
  const mustWait = useRef(scheduleWaits);
  mustWait.current = scheduleWaits;
  useEffect(
    () =>
      subscription(
        api.onCloseRequested(() => {
          const { view, closeAfterSync, queue } = latest.current;
          const nothingWaits = queue.length === 0 && !mustWait.current;
          if (view.name !== "syncing" && (nothingWaits || closeAfterSync)) return true;
          if (!closeAfterSync) dispatch({ type: "askClose" });
          return false;
        }),
      ),
    [api],
  );

  /** "Stop and close", once the sync has ended however it ended. */
  const closing = state.closeAfterSync && state.view.name !== "syncing";
  const closed = useRef(false);
  useEffect(() => {
    if (!closing || closed.current) return;
    closed.current = true;
    api.closeWindow().catch((error) => {
      console.error("FastFileSync: could not close the window", error);
      closed.current = false;
      dispatch({ type: "closeFailed" });
    });
  }, [api, closing]);

  const screen = () => {
    // The window is on its way out; the next screen would only flash.
    if (closing) return null;
    switch (state.view.name) {
      case "start":
        return <StartScreen state={state} dispatch={dispatch} />;
      case "history":
        return <HistoryScreen dispatch={dispatch} />;
      case "drives":
        return <DrivesScreen dispatch={dispatch} />;
      case "schedules":
        return <SchedulesScreen state={state} dispatch={dispatch} />;
      case "queueDone":
        return <QueueDone {...state.view} dispatch={dispatch} />;
      case "comparing":
        return <Scanning state={state} dispatch={dispatch} />;
      case "compare":
        return (
          state.compare && (
            <CompareScreen state={state} view={state.compare} dispatch={dispatch} />
          )
        );
      case "files":
        return (
          state.compare && (
            <FileList state={state} view={state.compare} preset={state.view} dispatch={dispatch} />
          )
        );
      case "syncing":
      case "done":
        return (
          state.compare && (
            <TransferScreen state={state} view={state.compare} dispatch={dispatch} />
          )
        );
    }
  };

  return (
    <ApiContext.Provider value={api}>
      <UpdatesProvider
        blocked={state.queue.length > 0 ? QUEUE_LOST : scheduleWaits ? SCHEDULE_LOST : null}
      >
        <main data-view={state.view.name}>
          {screen()}
        </main>
        {state.closeAsk && state.view.name !== "syncing" && !closing && (
          <Dialog
            title={
              state.queue.length > 0 ? "Close and empty the queue?" : "Close before it has run?"
            }
            onClose={() => dispatch({ type: "keepSyncing" })}
          >
            {state.queue.length > 0 && (
              <p>The transfers in the queue haven't run. FastFileSync doesn't remember them.</p>
            )}
            {scheduleWaits && (
              <p>
                A scheduled transfer is due. It starts when you have left FastFileSync alone for a
                while. If you close it now, the transfer doesn't run this time.
              </p>
            )}
            <div className="when-actions">
              <Button variant="secondary" onClick={() => dispatch({ type: "stopAndClose" })}>
                Close anyway
              </Button>
              <Button variant="primary" onClick={() => dispatch({ type: "keepSyncing" })}>
                Keep open
              </Button>
            </div>
          </Dialog>
        )}
        {state.settingsOpen && (
          <SettingsDialog onClose={() => dispatch({ type: "closeSettings" })} />
        )}
      </UpdatesProvider>
    </ApiContext.Provider>
  );
}

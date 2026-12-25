import { useEffect, useReducer, useRef } from "react";
import { type Api, ApiContext, realApi } from "./api";
import { installNativeBehavior } from "./lib/native";
import { subscription } from "./lib/subscribe";
import { watchTheme } from "./lib/theme";
import CompareScreen from "./screens/compare/CompareScreen";
import Scanning from "./screens/compare/Scanning";
import FileList from "./screens/files/FileList";
import HistoryScreen from "./screens/history/HistoryScreen";
import SettingsDialog from "./screens/settings/SettingsDialog";
import StartScreen from "./screens/start/StartScreen";
import TransferScreen from "./screens/sync/TransferScreen";
import { type AppState, initialState, reducer } from "./state";
import { UpdatesProvider } from "./updates/Updates";

type Props = {
  api?: Api;
  /** The state to start in; demo mode passes a screen's state. */
  initial?: AppState;
  /** Forces the theme; demo mode only. */
  theme?: "light" | "dark";
};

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
  useEffect(
    () =>
      subscription(
        api.onCloseRequested(() => {
          const { view, closeAfterSync } = latest.current;
          if (view.name !== "syncing") return true;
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
      <UpdatesProvider>
        <main data-view={state.view.name}>
          {screen()}
        </main>
        {state.settingsOpen && (
          <SettingsDialog onClose={() => dispatch({ type: "closeSettings" })} />
        )}
      </UpdatesProvider>
    </ApiContext.Provider>
  );
}

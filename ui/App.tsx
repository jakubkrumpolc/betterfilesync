import { useEffect, useReducer, useRef } from "react";
import { type Api, ApiContext, realApi } from "./api";
import { installNativeBehavior } from "./lib/native";
import { subscription } from "./lib/subscribe";
import { watchTheme } from "./lib/theme";
import CompareScreen from "./screens/compare/CompareScreen";
import Scanning from "./screens/compare/Scanning";
import FileList from "./screens/files/FileList";
import StartScreen from "./screens/start/StartScreen";
import { type AppState, initialState, reducer } from "./state";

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
      api.showWindow().catch((error) => console.error("FileSync: could not show the window", error));
    });
    return () => {
      cancelAnimationFrame(frame);
      stopTheme();
      removeNative();
    };
  }, [api, theme]);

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

  const screen = () => {
    switch (state.view.name) {
      case "start":
        return <StartScreen state={state} dispatch={dispatch} />;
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
      default:
        // Placeholder: later tasks add the other screens.
        return (
          <>
            <h1>FileSync</h1>
            <p>{state.view.name} screen</p>
          </>
        );
    }
  };

  return (
    <ApiContext.Provider value={api}>
      <main data-view={state.view.name}>
        {screen()}
      </main>
    </ApiContext.Provider>
  );
}

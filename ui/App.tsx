import { useEffect, useReducer, useRef } from "react";
import { type Api, ApiContext, realApi } from "./api";
import { installNativeBehavior } from "./lib/native";
import { watchTheme } from "./lib/theme";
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

  return (
    <ApiContext.Provider value={api}>
      <main data-view={state.view.name}>
        {state.view.name === "start" ? (
          <StartScreen state={state} dispatch={dispatch} />
        ) : (
          // Placeholder: later tasks add the other screens.
          <>
            <h1>FileSync</h1>
            <p>{state.view.name} screen</p>
          </>
        )}
      </main>
    </ApiContext.Provider>
  );
}

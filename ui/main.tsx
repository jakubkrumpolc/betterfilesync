import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles/tokens.css";
import "./styles/base.css";

async function boot() {
  const root = createRoot(document.getElementById("root")!);
  const params = new URLSearchParams(window.location.search);
  const forced = params.get("theme");
  // Forcing a theme is for screenshots, so only in development.
  const theme =
    import.meta.env.DEV && (forced === "light" || forced === "dark") ? forced : undefined;
  const screen = params.get("demo");
  // Dead code in a production build: Vite replaces the flag with false, so
  // the demo chunk and its fixtures are never emitted.
  if (import.meta.env.DEV && screen) {
    const { demoApi, demoState } = await import("./demo/demoApi");
    root.render(
      <StrictMode>
        <App api={demoApi} initial={demoState(screen)} theme={theme} />
      </StrictMode>,
    );
    return;
  }
  root.render(
    <StrictMode>
      <App theme={theme} />
    </StrictMode>,
  );
}

void boot();

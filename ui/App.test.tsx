import { render, screen, waitFor } from "@testing-library/react";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, expect, test, vi } from "vitest";
import App from "./App";

afterEach(() => clearMocks());

test("shows the version", async () => {
  const shown = vi.fn();
  mockWindows("main");
  mockIPC((cmd) => {
    if (cmd === "app_version") return "0.1.0";
    if (cmd === "plugin:window|show") shown();
    return null;
  });
  render(<App />);
  expect(await screen.findByText("FileSync 0.1.0")).toBeInTheDocument();
  await waitFor(() => expect(shown).toHaveBeenCalled());
});

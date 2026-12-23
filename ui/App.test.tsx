import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "./App";
import { makeFakeApi } from "./test/fakeApi";

beforeEach(() => {
  document.documentElement.removeAttribute("data-theme");
  document.documentElement.removeAttribute("style");
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query.includes("dark"),
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
});
afterEach(() => vi.unstubAllGlobals());

test("starts on the Start view", () => {
  render(<App api={makeFakeApi()} />);
  expect(screen.getByRole("main")).toHaveAttribute("data-view", "start");
});

test("showWindow is called once after the first render, even in StrictMode", async () => {
  const api = makeFakeApi();
  render(
    <StrictMode>
      <App api={api} />
    </StrictMode>,
  );
  await waitFor(() => expect(api.showWindow).toHaveBeenCalled());
  await new Promise((r) => setTimeout(r, 50));
  expect(api.showWindow).toHaveBeenCalledTimes(1);
});

test("windowLook is applied to <html>", async () => {
  const api = makeFakeApi({
    windowLook: vi.fn().mockResolvedValue({ mica: true, accentLight: "#112233", accentDark: "#445566" }),
  });
  render(<App api={api} />);
  await waitFor(() =>
    expect(document.documentElement.style.getPropertyValue("--accent")).toBe("#445566"),
  );
  expect(document.documentElement.dataset.theme).toBe("dark");
  expect(document.documentElement.classList.contains("mica")).toBe(true);
});

test("the window is shown even when windowLook rejects", async () => {
  const api = makeFakeApi({ windowLook: vi.fn().mockRejectedValue(new Error("no look")) });
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  render(<App api={api} />);
  await waitFor(() => expect(api.showWindow).toHaveBeenCalledTimes(1));
  expect(document.documentElement.dataset.theme).toBe("dark");
  log.mockRestore();
});

test("the window is shown even when listening for focus rejects", async () => {
  const api = makeFakeApi({ onFocus: vi.fn().mockRejectedValue(new Error("no events")) });
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  render(<App api={api} />);
  await waitFor(() => expect(api.showWindow).toHaveBeenCalledTimes(1));
  log.mockRestore();
});

test("subscriptions are removed on unmount, even if unmount comes first", async () => {
  let resolve!: (un: () => void) => void;
  const unlisten = vi.fn();
  const api = makeFakeApi({
    onFocus: vi.fn(() => new Promise<() => void>((r) => (resolve = r))),
  });
  const { unmount } = render(<App api={api} />);
  unmount();
  await act(async () => resolve(unlisten));
  expect(unlisten).toHaveBeenCalledTimes(1);
});

test("the native behaviour is installed once and removed on unmount", () => {
  const { unmount } = render(<App api={makeFakeApi()} />);
  const blocked = () => {
    const e = new KeyboardEvent("keydown", { key: "F5", cancelable: true });
    window.dispatchEvent(e);
    return e.defaultPrevented;
  };
  expect(blocked()).toBe(true);
  unmount();
  expect(blocked()).toBe(false);
});

test("the gear opens Settings, and closing it returns to the gear", async () => {
  const user = userEvent.setup();
  render(<App api={makeFakeApi()} />);
  const gear = screen.getByRole("button", { name: "Settings" });
  await user.click(gear);
  expect(await screen.findByRole("dialog", { name: "Settings" })).toBeInTheDocument();
  expect(await screen.findByText("node_modules")).toBeInTheDocument();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(gear).toHaveFocus();
});

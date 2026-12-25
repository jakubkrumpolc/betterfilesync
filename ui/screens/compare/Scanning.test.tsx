import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import type { CompareOutcome } from "../../bindings/CompareOutcome";
import { fixtureCompare } from "../../demo/fixtures";
import { initialState } from "../../state";
import { makeFakeApi } from "../../test/fakeApi";
import { stubMatchMedia } from "../../test/stubs";
import { comparing, panels } from "./states";

beforeEach(stubMatchMedia);
afterEach(() => vi.unstubAllGlobals());

const main = () => screen.getByRole("main");
const button = (name: string) => screen.getByRole("button", { name });
const view = () => main().getAttribute("data-view");
const done: CompareOutcome = { type: "compared", view: fixtureCompare };

/** `startCompare` whose calls the test answers one by one. */
function held() {
  const calls: {
    resolve(o: CompareOutcome): Promise<void>;
    reject(e: unknown): Promise<void>;
  }[] = [];
  const startCompare = vi.fn<Api["startCompare"]>(
    () =>
      new Promise((resolve, reject) => {
        calls.push({
          resolve: (o) => act(async () => resolve(o)),
          reject: (e) => act(async () => reject(e)),
        });
      }),
  );
  return { calls, startCompare };
}

/** The app on Start with two ready folders, then Compare pressed. */
async function startComparing(api: Api) {
  render(
    <StrictMode>
      <App api={api} initial={{ ...initialState, panels }} />
    </StrictMode>,
  );
  await act(async () => {});
  await userEvent.click(button("Compare"));
}

test("shows waking then counts", async () => {
  const api = makeFakeApi();
  render(<App api={api} initial={comparing} />);
  await act(async () => {});
  expect(screen.getByRole("heading")).toHaveTextContent("Samsung T7 → HOMENAS");
  expect(screen.getByText("Waiting for Samsung T7…")).toBeInTheDocument();
  expect(screen.getByText("Waking HOMENAS…")).toBeInTheDocument();
  act(() => api.emit.compareProgress({ side: "right", entries: 41200 }));
  expect(screen.getByText("Scanning HOMENAS… 41,200 items")).toBeInTheDocument();
  expect(screen.getByText("Waiting for Samsung T7…")).toBeInTheDocument();
  act(() => api.emit.compareProgress({ side: "left", entries: 3 }));
  expect(screen.getByText("Scanning Samsung T7… 3 items")).toBeInTheDocument();
});

test("cancel calls cancelCompare and returns to start", async () => {
  const { calls, startCompare } = held();
  const api = makeFakeApi({ startCompare });
  await startComparing(api);
  await userEvent.click(button("Cancel"));
  expect(api.cancelCompare).toHaveBeenCalledTimes(1);
  expect(view()).toBe("start");
  await calls[0].resolve({ type: "cancelled" });
  expect(view()).toBe("start");
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test.each<CompareOutcome>([
  done,
  { type: "overlap" },
  { type: "unreachable", side: "right", detail: "x" },
])("a late $type outcome of a cancelled compare changes nothing", async (outcome) => {
  const { calls, startCompare } = held();
  await startComparing(makeFakeApi({ startCompare }));
  await userEvent.click(button("Cancel"));
  await calls[0].resolve(outcome);
  expect(view()).toBe("start");
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Check again" })).not.toBeInTheDocument();
});

test("comparing again right after a cancel stops the old one first, and works", async () => {
  const { calls, startCompare } = held();
  const api = makeFakeApi({ startCompare });
  await startComparing(api);
  await userEvent.click(button("Cancel"));
  await userEvent.click(button("Compare"));
  // Once for Cancel, once more because the first had not answered.
  expect(api.cancelCompare).toHaveBeenCalledTimes(2);
  expect(startCompare).toHaveBeenCalledTimes(2);
  await calls[0].resolve({ type: "cancelled" });
  expect(view()).toBe("comparing");
  await calls[1].resolve(done);
  expect(view()).toBe("compare");
});

test("a late result of an abandoned compare does not stand in for the new one", async () => {
  const { calls, startCompare } = held();
  await startComparing(makeFakeApi({ startCompare }));
  await userEvent.click(button("Cancel"));
  await userEvent.click(button("Compare"));
  await calls[0].resolve(done);
  expect(view()).toBe("comparing");
});

test("an abandoned compare finishing after the new one asks for a fresh compare", async () => {
  const { calls, startCompare } = held();
  await startComparing(makeFakeApi({ startCompare }));
  await userEvent.click(button("Cancel"));
  await userEvent.click(button("Compare"));
  await calls[1].resolve(done);
  expect(view()).toBe("compare");
  // The backend now holds the old pair, so Sync must not be offered.
  await calls[0].resolve(done);
  expect(view()).toBe("start");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "An earlier comparison finished late. Compare again.",
  );
});

test("overlap returns to Start with a banner", async () => {
  const api = makeFakeApi({ startCompare: vi.fn(async () => ({ type: "overlap" as const })) });
  await startComparing(api);
  expect(view()).toBe("start");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "These folders overlap: one is inside the other. Pick two separate folders.",
  );
});

test("unreachable has that panel checked again, for a plain reason", async () => {
  const api = makeFakeApi({
    inspectFolder: vi.fn(async (path: string) => ({
      type: "unreachable" as const,
      path,
      reason: { type: "notConnected" as const },
      server: null,
    })),
    startCompare: vi.fn(async () => ({
      type: "unreachable" as const,
      side: "right" as const,
      detail: "gone away",
    })),
  });
  await startComparing(api);
  expect(view()).toBe("start");
  expect(api.inspectFolder).toHaveBeenCalledTimes(1);
  expect(api.inspectFolder).toHaveBeenCalledWith("\\\\HOMENAS\\Backup\\Website");
  const to = screen.getByRole("group", { name: "To" });
  await waitFor(() => expect(to).toHaveTextContent("HOMENAS isn't connected."));
  expect(to).not.toHaveTextContent("gone away");
  expect(button("Compare")).toBeDisabled();
});

test("a rejected compare returns to Start with a banner", async () => {
  const { calls, startCompare } = held();
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  await startComparing(makeFakeApi({ startCompare }));
  await calls[0].reject({ type: "busy" });
  await waitFor(() => expect(view()).toBe("start"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't start the comparison.");
  log.mockRestore();
});

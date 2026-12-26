import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import App from "../App";
import type { Api } from "../api";
import type { UpdateFailure } from "../bindings/UpdateFailure";
import { isRunning } from "../runs";
import { initialState } from "../state";
import { makeFakeApi } from "../test/fakeApi";

const update = { version: "9.1.0", notes: ["Faster.", "Prettier."] };
const available = async () => ({ type: "available" as const, update });

function show(overrides: Partial<Api> = {}, settingsOpen = false) {
  const api = makeFakeApi(overrides);
  render(<App api={api} initial={{ ...initialState, settingsOpen }} />);
  return { api, user: userEvent.setup() };
}
const button = (name: string) => screen.getByRole("button", { name });

test("a new version is announced on the start screen, with what's new", async () => {
  const { api, user } = show({ updateCheck: vi.fn(available) });
  expect(await screen.findByText("FastFileSync 9.1.0 is available")).toBeInTheDocument();
  expect(api.updateCheck).toHaveBeenCalledExactlyOnceWith(false);
  expect(screen.queryByText("Faster.")).toBeNull();
  await user.click(button("What's new"));
  expect(screen.getByText("Faster.")).toBeInTheDocument();
  expect(screen.getByText("Prettier.")).toBeInTheDocument();
  expect(api.updateInstall).not.toHaveBeenCalled();
});

test("Later puts the notice away", async () => {
  const { api, user } = show({ updateCheck: vi.fn(available) });
  await user.click(await screen.findByRole("button", { name: "Later" }));
  expect(screen.queryByText("FastFileSync 9.1.0 is available")).toBeNull();
  expect(api.updateInstall).not.toHaveBeenCalled();
});

test("a check at the start that fails says nothing", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const { api } = show({ updateCheck: vi.fn(async () => Promise.reject("boom")) });
  await waitFor(() => expect(api.updateCheck).toHaveBeenCalled());
  await act(async () => {});
  expect(screen.queryByRole("region", { name: "Update" })).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("updating shows the download, and can't be closed", async () => {
  const { api, user } = show({
    updateCheck: vi.fn(available),
    updateInstall: vi.fn(() => new Promise<UpdateFailure | null>(() => {})),
  });
  await user.dblClick(await screen.findByRole("button", { name: "Update and restart" }));
  const dialog = screen.getByRole("dialog", { name: "Updating to 9.1.0" });
  act(() => api.emit.updateProgress({ done: 1, total: 4 }));
  expect(within(dialog).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "25");
  await user.keyboard("{Escape}");
  expect(dialog).toBeInTheDocument();
  expect(within(dialog).queryByRole("button")).toBeNull();
  expect(api.updateInstall).toHaveBeenCalledTimes(1);
});

test("a failed update says why, and can be tried again or left", async () => {
  const { api, user } = show({
    updateCheck: vi.fn(available),
    updateInstall: vi.fn(async () => ({ type: "download" as const, detail: "timed out" })),
  });
  await user.click(await screen.findByRole("button", { name: "Update and restart" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't download the update.");
  await user.click(button("Try again"));
  await waitFor(() => expect(api.updateInstall).toHaveBeenCalledTimes(2));
  // The clicked button is gone, but the focus stays in the dialog.
  expect(screen.getByRole("dialog")).toContainElement(document.activeElement as HTMLElement);
  await user.click(await screen.findByRole("button", { name: "Not now" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  // A late event doesn't bring it back.
  act(() => api.emit.updateProgress({ done: 4, total: 4 }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByText("FastFileSync 9.1.0 is available")).toBeInTheDocument();
});

test("Settings checks at once, whatever the answer", async () => {
  const updateCheck = vi
    .fn<Api["updateCheck"]>()
    .mockResolvedValueOnce({ type: "notNow" })
    .mockResolvedValueOnce({ type: "upToDate" })
    .mockResolvedValueOnce({ type: "failed", detail: "no route" })
    .mockResolvedValueOnce({ type: "available", update });
  const { user } = show({ updateCheck }, true);
  const settings = await screen.findByRole("dialog", { name: "Settings" });
  const check = within(settings).getByRole("button", { name: "Check for updates" });
  await user.click(check);
  expect(updateCheck).toHaveBeenLastCalledWith(true);
  expect(await within(settings).findByText("You have the newest version.")).toBeInTheDocument();
  await user.click(check);
  expect(await within(settings).findByText(/Couldn't check for updates/)).toBeInTheDocument();
  await user.click(check);
  expect(
    await within(settings).findByText("FastFileSync 9.1.0 is available"),
  ).toBeInTheDocument();
  expect(
    within(settings).getByRole("button", { name: "Update and restart" }),
  ).toBeInTheDocument();
});

test("automatic checks can be switched off", async () => {
  const { api, user } = show({}, true);
  const auto = await screen.findByRole("switch", { name: "Look for updates" });
  expect(auto).toBeChecked();
  await user.click(auto);
  expect(api.settingsSetCheckUpdates).toHaveBeenCalledExactlyOnceWith(false);
  expect(auto).not.toBeChecked();
});

test("no schedule starts while an update is installed, but after one that failed", async () => {
  let fail!: (f: UpdateFailure) => void;
  const { api, user } = show({
    updateCheck: vi.fn(available),
    updateInstall: vi.fn(() => new Promise<UpdateFailure | null>((r) => (fail = r))),
  });
  await user.click(await screen.findByRole("button", { name: "Update and restart" }));
  expect(isRunning(api)).toBe(true);
  await act(async () => fail({ type: "download", detail: "gone" }));
  expect(isRunning(api)).toBe(false);
});

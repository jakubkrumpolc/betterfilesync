import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import type { DeviceTile } from "../../bindings/DeviceTile";
import { fixtureDevices } from "../../demo/fixtures";
import { makeFakeApi } from "../../test/fakeApi";

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** A promise the test settles itself. */
function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

const panel = (name: "From" | "To") => within(screen.getByRole("group", { name }));
const dialog = () => screen.getByRole("dialog", { name: "Choose a folder" });
const tile = (name: RegExp | string) => within(dialog()).getByRole("button", { name });

/** The app with the chooser opened from a panel, its tiles loaded. */
async function open(api: Api = makeFakeApi(), side: "From" | "To" = "From") {
  render(<App api={api} />);
  await userEvent.click(panel(side).getByRole("button", { name: "Choose folder" }));
  await act(async () => {});
}

test("tiles show free space or Network", async () => {
  await open();
  const pc = tile(/This PC/);
  expect(pc).toHaveTextContent("210 GB free");
  expect(pc).toHaveTextContent("C:\\");
  expect(tile(/Samsung T7/)).toHaveTextContent("412 GB free");
  expect(tile(/HOMENAS/)).toHaveTextContent("Network");
  expect(tile(/HOMENAS/)).toHaveTextContent("\\\\HOMENAS\\Backup");
  expect(tile("Type a network path\u2026")).toBeEnabled();
  expect(tile("Browse\u2026")).toBeEnabled();
});

test("picking a tile opens the picker at its root and sets the panel", async () => {
  const api = makeFakeApi({ pickFolder: vi.fn(async () => "E:\\Photos") });
  await open(api, "To");
  await userEvent.click(tile(/Samsung T7/));
  expect(api.pickFolder).toHaveBeenCalledWith("E:\\");
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  expect(api.inspectFolder).toHaveBeenCalledExactlyOnceWith("E:\\Photos");
  expect(panel("To").getByText("Samsung T7")).toBeInTheDocument();
  expect(panel("From").getByRole("button", { name: "Choose folder" })).toBeInTheDocument();
});

test("cancelled picker keeps the dialog open", async () => {
  const api = makeFakeApi();
  await open(api);
  await userEvent.click(tile(/This PC/));
  expect(dialog()).toBeInTheDocument();
  expect(api.inspectFolder).not.toHaveBeenCalled();
  // The picker is closed again, so another one may open.
  await userEvent.click(tile(/This PC/));
  expect(api.pickFolder).toHaveBeenCalledTimes(2);
});

test("browse opens the picker without a default", async () => {
  const api = makeFakeApi({ pickFolder: vi.fn(async () => "D:\\Music") });
  await open(api);
  await userEvent.click(tile("Browse\u2026"));
  expect(api.pickFolder).toHaveBeenCalledWith(null);
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  expect(api.inspectFolder).toHaveBeenCalledWith("D:\\Music");
});

test("clicks while a picker is open do not open another", async () => {
  const picked = deferred<string | null>();
  const api = makeFakeApi({ pickFolder: vi.fn(() => picked.promise) });
  await open(api);
  await userEvent.click(tile(/This PC/));
  await userEvent.click(tile(/Samsung T7/));
  await userEvent.click(tile("Browse\u2026"));
  // Not from a reopened chooser either.
  await userEvent.click(tile("Close"));
  await userEvent.click(panel("To").getByRole("button", { name: "Choose folder" }));
  await userEvent.click(tile("Browse\u2026"));
  expect(api.pickFolder).toHaveBeenCalledTimes(1);
  await act(async () => picked.resolve(null));
  await userEvent.click(tile("Browse\u2026"));
  expect(api.pickFolder).toHaveBeenCalledTimes(2);
});

test("a folder picked after the chooser was closed is dropped", async () => {
  const picked = deferred<string | null>();
  const api = makeFakeApi({ pickFolder: vi.fn(() => picked.promise) });
  await open(api);
  await userEvent.click(tile(/Samsung T7/));
  await userEvent.click(tile("Close"));
  await act(async () => picked.resolve("E:\\Late"));
  expect(api.inspectFolder).not.toHaveBeenCalled();
  expect(screen.getAllByRole("button", { name: "Choose folder" })).toHaveLength(2);
});

test("a folder picked for one side never lands on the other", async () => {
  const picked = deferred<string | null>();
  const api = makeFakeApi({ pickFolder: vi.fn(() => picked.promise) });
  await open(api, "From");
  await userEvent.click(tile(/Samsung T7/));
  await userEvent.click(tile("Close"));
  await userEvent.click(panel("To").getByRole("button", { name: "Choose folder" }));
  await act(async () => picked.resolve("E:\\Late"));
  expect(api.inspectFolder).not.toHaveBeenCalled();
  expect(dialog()).toBeInTheDocument();
  expect(screen.getAllByRole("button", { name: "Choose folder" })).toHaveLength(2);
});

test("a picker that fails says so and leaves the ways on usable", async () => {
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  const api = makeFakeApi({ pickFolder: vi.fn().mockRejectedValue(new Error("boom")) });
  await open(api);
  await userEvent.click(tile("Browse\u2026"));
  expect(within(dialog()).getByRole("alert")).toHaveTextContent("Couldn't open the folder picker.");
  expect(log).toHaveBeenCalled();
  await userEvent.click(tile("Browse\u2026"));
  expect(api.pickFolder).toHaveBeenCalledTimes(2);
});

test("drives that can't be listed leave Browse and the network path", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  await open(makeFakeApi({ listDevices: vi.fn().mockRejectedValue(new Error("boom")) }));
  expect(within(dialog()).getByRole("alert")).toHaveTextContent("Couldn't list your drives.");
  expect(tile("Type a network path\u2026")).toBeEnabled();
  expect(tile("Browse\u2026")).toBeEnabled();
});

const pathInput = () => within(dialog()).getByRole("textbox", { name: "Network path" });

test("invalid network path shows the hint", async () => {
  const api = makeFakeApi();
  await open(api);
  await userEvent.click(tile("Type a network path\u2026"));
  expect(pathInput()).toHaveFocus();
  expect(pathInput()).toHaveAttribute("placeholder", "\\\\server\\share\\folder");
  await userEvent.type(pathInput(), "\\\\HOMENAS");
  await userEvent.click(tile("Use this folder"));
  expect(within(dialog()).getByRole("alert")).toHaveTextContent(
    "Type a path that starts with \\\\, such as \\\\HOMENAS\\Backup.",
    { normalizeWhitespace: false },
  );
  expect(api.inspectFolder).not.toHaveBeenCalled();
  await userEvent.type(pathInput(), "\\Backup");
  expect(within(dialog()).queryByRole("alert")).not.toBeInTheDocument();
});

test("Enter submits a network path without its spaces and quotes", async () => {
  const api = makeFakeApi();
  await open(api, "To");
  await userEvent.click(tile("Type a network path\u2026"));
  await userEvent.type(pathInput(), '  "\\\\HOMENAS\\Backup\\Web site"  {Enter}');
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(api.inspectFolder).toHaveBeenCalledExactlyOnceWith("\\\\HOMENAS\\Backup\\Web site");
});

test("tiles refresh on drives-changed", async () => {
  const stick: DeviceTile = {
    device: { kind: "external", name: "USB stick" },
    root: "F:\\",
    space: { free: 8e9, total: 16e9 },
    usedBefore: false,
  };
  const listDevices = vi.fn(async () => fixtureDevices);
  const api = makeFakeApi({ listDevices });
  await open(api);
  listDevices.mockResolvedValue([...fixtureDevices, stick]);
  await act(async () => api.emit.drivesChanged());
  expect(tile(/USB stick/)).toHaveTextContent("8 GB free");
});

test("a slow first answer does not overwrite a newer one", async () => {
  const first = deferred<DeviceTile[]>();
  const listDevices = vi.fn(async () => fixtureDevices);
  listDevices.mockImplementationOnce(() => first.promise);
  const api = makeFakeApi({ listDevices });
  await open(api);
  await act(async () => api.emit.drivesChanged());
  await act(async () => first.resolve([]));
  expect(tile(/Samsung T7/)).toBeInTheDocument();
});

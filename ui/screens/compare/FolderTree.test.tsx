import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import type { FolderRowView } from "../../bindings/FolderRowView";
import type { SelectionResult } from "../../bindings/SelectionResult";
import type { SettingsResult } from "../../bindings/SettingsResult";
import { fixtureCompare, fixtureRows, fixtureSettings } from "../../demo/fixtures";
import { changeSelection, runSync } from "../../runs";
import type { AppState } from "../../state";
import { makeFakeApi } from "../../test/fakeApi";
import { stubMatchMedia } from "../../test/stubs";
import { compared } from "./states";

beforeEach(stubMatchMedia);
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function show(api: Api, initial: AppState = compared()) {
  const view = render(
    <StrictMode>
      <App api={api} initial={initial} />
    </StrictMode>,
  );
  await act(async () => {});
  return view;
}

const tree = () => screen.getByRole("tree");
const items = () => within(tree()).queryAllByRole("treeitem");
const names = () => items().map((i) => i.getAttribute("aria-label"));
const item = (name: string) => within(tree()).getByRole("treeitem", { name });
const box = (name: string) => within(item(name)).getByRole("checkbox");
const button = (name: string) => screen.getByRole("button", { name });
const syncButton = () => button("Sync");
const press = (keys: string) => userEvent.keyboard(keys);

function row(path: string, more: Partial<FolderRowView> = {}): FolderRowView {
  return {
    path,
    key: path.replaceAll("\\", "/").toLowerCase(),
    looseFiles: false,
    new: 1,
    moved: 0,
    changed: 0,
    remove: 0,
    conflicts: 0,
    transferBytes: 1000,
    hasSubfolders: false,
    newFolders: 0,
    removeFolders: 0,
    leftOut: false,
    partlyLeftOut: false,
    ...more,
  };
}
const kids = [row("assets\\Img"), row("assets", { looseFiles: true })];

const reply = (
  rows: FolderRowView[],
  review: Partial<SelectionResult["review"]> = {},
): SelectionResult => ({
  review: { ...fixtureCompare.review, ...review },
  rows: [{ parent: "", rows }],
  recentProblem: null,
});
const withRow = (name: string, more: Partial<FolderRowView>) =>
  fixtureRows.map((r) => (r.path === name ? { ...r, ...more } : r));

/** A promise the test answers when it wants to. */
function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

test("lists the mockup's folders with their descriptions and sizes", async () => {
  await show(makeFakeApi());
  expect(names()).toEqual(["assets", "src", "docs", "node_modules", "Loose files"]);
  expect(item("assets")).toHaveTextContent("1,102 new, 12 changed, 2 to remove");
  expect(item("assets")).toHaveTextContent("16.9 GB");
  expect(item("node_modules")).toHaveTextContent("Left out this time");
  expect(item("node_modules")).toHaveTextContent("2.3 GB");
  expect(box("node_modules")).not.toBeChecked();
  expect(box("assets")).toBeChecked();
});

test("size bars are relative to the largest sibling", async () => {
  await show(makeFakeApi());
  expect(within(item("assets")).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "100");
  expect(within(item("src")).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "7");
});

test("untick calls setLeftOut with expanded", async () => {
  const api = makeFakeApi();
  await show(api);
  await userEvent.click(box("assets"));
  expect(api.setLeftOut).toHaveBeenCalledWith("assets", true, [""]);
});

test("ticking back calls setLeftOut with false", async () => {
  const api = makeFakeApi();
  await show(api);
  await userEvent.click(box("node_modules"));
  expect(api.setLeftOut).toHaveBeenCalledWith("node_modules", false, [""]);
});

test("loose files row calls setLooseFiles", async () => {
  const api = makeFakeApi();
  await show(api);
  await userEvent.click(box("Loose files"));
  expect(api.setLooseFiles).toHaveBeenCalledWith("", false, [""]);
  expect(api.setLeftOut).not.toHaveBeenCalled();
});

test("a folder with something left out inside has a mixed tick, which unticks it", async () => {
  const api = makeFakeApi();
  const state = compared();
  state.rowsByParent = { "": [row("assets", { partlyLeftOut: true }), row("src")] };
  await show(api, state);
  expect(item("assets")).toHaveAttribute("aria-checked", "mixed");
  expect(box("assets")).toHaveAttribute("aria-checked", "mixed");
  expect(item("assets")).toHaveTextContent("1 new, some left out");
  expect(item("src")).toHaveAttribute("aria-checked", "true");
  await userEvent.click(box("assets"));
  expect(api.setLeftOut).toHaveBeenLastCalledWith("assets", true, [""]);
  item("assets").focus();
  await press(" ");
  expect(api.setLeftOut).toHaveBeenLastCalledWith("assets", true, [""]);
  expect(api.setLeftOut).toHaveBeenCalledTimes(2);
});

test("a partly left out loose-files row unticks too", async () => {
  const api = makeFakeApi();
  const state = compared();
  state.rowsByParent = { "": [row("", { looseFiles: true, partlyLeftOut: true })] };
  await show(api, state);
  expect(box("Loose files")).toHaveAttribute("aria-checked", "mixed");
  await userEvent.click(box("Loose files"));
  expect(api.setLooseFiles).toHaveBeenCalledWith("", false, [""]);
});

test("a row that is out is never mixed", async () => {
  const state = compared();
  state.rowsByParent = {
    "": [row("deps", { leftOut: true, hasSubfolders: true })],
    deps: [row("deps\\a", { partlyLeftOut: true })],
  };
  state.expanded = ["", "deps"];
  await show(makeFakeApi(), state);
  expect(box("a")).toHaveAttribute("aria-checked", "false");
});

test("rows with folder changes or something left out are not hidden as unchanged", async () => {
  const state = compared();
  state.rowsByParent = {
    "": [
      row("mixed", { new: 0, partlyLeftOut: true }),
      row("added", { new: 0, newFolders: 1 }),
      row("emptied", { new: 0, removeFolders: 1 }),
      row("same", { new: 0 }),
    ],
  };
  await show(makeFakeApi(), state);
  expect(names()).toEqual(["mixed", "added", "emptied"]);
  expect(item("mixed")).toHaveTextContent("Some left out");
});

test("the reply sets the ticks and the totals", async () => {
  const totals = fixtureCompare.review.totals;
  const api = makeFakeApi({
    setLeftOut: vi.fn(async () =>
      reply(withRow("assets", { leftOut: true }), {
        totals: { ...totals, new: { files: 46, bytes: 1 } },
      }),
    ),
  });
  await show(api);
  await userEvent.click(box("assets"));
  expect(box("assets")).not.toBeChecked();
  expect(screen.getByText("46")).toBeInTheDocument();
});

test("expand loads child rows, and collapse drops them", async () => {
  const api = makeFakeApi({ folderRows: vi.fn(async () => kids) });
  await show(api);
  await userEvent.click(within(item("assets")).getByRole("button", { name: "Expand assets" }));
  expect(api.folderRows).toHaveBeenCalledWith("assets");
  expect(names().slice(0, 3)).toEqual(["assets", "Img", "Loose files"]);
  expect(item("assets")).toHaveAttribute("aria-expanded", "true");
  expect(item("Img")).toHaveAttribute("aria-level", "2");
  await userEvent.click(box("Img"));
  expect(api.setLeftOut).toHaveBeenCalledWith("assets/img", true, ["", "assets"]);
  await userEvent.click(within(item("assets")).getByRole("button", { name: "Collapse assets" }));
  expect(names()).not.toContain("Img");
  await userEvent.click(within(item("assets")).getByRole("button", { name: "Expand assets" }));
  expect(api.folderRows).toHaveBeenCalledTimes(2);
});

test("a folder without subfolders has no chevron", async () => {
  const state = compared();
  state.rowsByParent = { "": [row("flat")] };
  await show(makeFakeApi(), state);
  expect(item("flat")).not.toHaveAttribute("aria-expanded");
  expect(within(item("flat")).queryByRole("button", { name: /Expand/ })).not.toBeInTheDocument();
});

test("children of a left-out folder are disabled", async () => {
  const api = makeFakeApi({ folderRows: vi.fn(async () => [row("node_modules\\react")]) });
  await show(api);
  await userEvent.click(
    within(item("node_modules")).getByRole("button", { name: "Expand node_modules" }),
  );
  // Even a stale reply that says "not left out" shows it unticked.
  expect(box("react")).toBeDisabled();
  expect(box("react")).not.toBeChecked();
  expect(item("react")).toHaveAttribute("aria-disabled", "true");
  expect(within(item("react")).queryByText("Always leave out")).not.toBeInTheDocument();
  item("react").focus();
  await press(" ");
  await userEvent.click(box("react"));
  expect(api.setLeftOut).not.toHaveBeenCalled();
});

test("ticking a folder again keeps the subfolder the user left out", async () => {
  const under = (assets: boolean, img: boolean, raw: boolean): SelectionResult => ({
    review: fixtureCompare.review,
    recentProblem: null,
    rows: [
      { parent: "", rows: withRow("assets", { leftOut: assets }) },
      {
        parent: "assets",
        rows: [row("assets\\Img", { leftOut: img }), row("assets\\Raw", { leftOut: raw })],
      },
    ],
  });
  const setLeftOut = vi
    .fn<Api["setLeftOut"]>()
    .mockResolvedValueOnce(under(true, true, true))
    .mockResolvedValueOnce(under(false, true, false));
  const api = makeFakeApi({
    setLeftOut,
    folderRows: vi.fn(async () => [row("assets\\Img", { leftOut: true }), row("assets\\Raw")]),
  });
  await show(api);
  await userEvent.click(within(item("assets")).getByRole("button", { name: "Expand assets" }));
  await userEvent.click(box("assets"));
  expect(box("Img")).toBeDisabled();
  expect(box("Raw")).toBeDisabled();
  expect(box("Raw")).not.toBeChecked();
  await userEvent.click(box("assets"));
  expect(setLeftOut).toHaveBeenLastCalledWith("assets", false, ["", "assets"]);
  expect(box("Img")).toBeEnabled();
  expect(box("Img")).not.toBeChecked();
  expect(box("Raw")).toBeChecked();
});

test("always leave out adds the name and relabels", async () => {
  const api = makeFakeApi();
  await show(api);
  await userEvent.click(button("Always leave out"));
  expect(api.settingsAdd).toHaveBeenCalledWith("node_modules");
  expect(item("node_modules")).toHaveTextContent("Always left out");
  expect(item("node_modules")).toHaveTextContent("Compare again to leave it out everywhere.");
  expect(item("src")).not.toHaveTextContent("Compare again");
  expect(screen.queryByRole("button", { name: "Always leave out" })).not.toBeInTheDocument();
  expect(box("node_modules")).not.toBeChecked();
});

test("the row takes the focus when its Always leave out link goes away", async () => {
  await show(makeFakeApi());
  button("Always leave out").focus();
  await press("{Enter}");
  expect(screen.queryByRole("button", { name: "Always leave out" })).not.toBeInTheDocument();
  expect(item("node_modules")).toHaveFocus();
});

test("a late save doesn't take the focus from where the user went", async () => {
  const answer = deferred<SettingsResult>();
  await show(makeFakeApi({ settingsAdd: vi.fn(() => answer.promise) }));
  button("Always leave out").focus();
  await press("{Enter}");
  item("src").focus();
  await act(async () => answer.resolve({ type: "saved", settings: fixtureSettings }));
  expect(item("src")).toHaveFocus();
});

test("a new compare forgets what was always left out", async () => {
  await show(makeFakeApi());
  await userEvent.click(button("Always leave out"));
  await userEvent.click(button("Compare again"));
  expect(item("node_modules")).toHaveTextContent("Left out this time");
});

test("a rejected name is explained in the row", async () => {
  const api = makeFakeApi({
    settingsAdd: vi.fn(async () => ({
      type: "rejected" as const,
      error: { type: "duplicate" as const },
    })),
  });
  await show(api);
  await userEvent.click(button("Always leave out"));
  expect(item("node_modules")).toHaveTextContent("That name is already in the list.");
  expect(item("node_modules")).toHaveTextContent("Left out this time");
});

test("a setting that can't be sent shows the banner", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const api = makeFakeApi({ settingsAdd: vi.fn(() => Promise.reject(new Error("no"))) });
  await show(api);
  await userEvent.click(button("Always leave out"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't save the setting.");
});

test("unchanged rows hidden until toggled", async () => {
  const state = compared();
  state.rowsByParent = { "": [...fixtureRows, row("same", { new: 0 })] };
  await show(makeFakeApi(), state);
  expect(names()).not.toContain("same");
  await userEvent.click(button("Show unchanged"));
  expect(names()).toContain("same");
  expect(item("same")).toHaveTextContent("No changes");
  await userEvent.click(button("Show unchanged"));
  expect(names()).not.toContain("same");
});

test("Show all files opens the list", async () => {
  await show(makeFakeApi());
  await userEvent.click(button("Show all files"));
  expect(screen.getByRole("main")).toHaveAttribute("data-view", "files");
  expect(screen.getByRole("heading", { name: "All files" })).toBeInTheDocument();
});

test("space toggles and arrows expand", async () => {
  const api = makeFakeApi({ folderRows: vi.fn(async () => kids) });
  await show(api);
  item("assets").focus();
  await press(" ");
  expect(api.setLeftOut).toHaveBeenCalledWith("assets", true, [""]);
  await press("{ArrowRight}");
  expect(item("assets")).toHaveAttribute("aria-expanded", "true");
  await press("{ArrowRight}");
  expect(item("Img")).toHaveFocus();
  await press("{ArrowDown}");
  expect(document.activeElement).toHaveAttribute("aria-label", "Loose files");
  await press("{ArrowUp}{ArrowLeft}");
  expect(item("assets")).toHaveFocus();
  await press("{ArrowLeft}");
  expect(item("assets")).toHaveAttribute("aria-expanded", "false");
  await press("{ArrowDown}");
  expect(item("src")).toHaveFocus();
});

test("holding Space changes the folder once", async () => {
  const api = makeFakeApi();
  await show(api);
  const assets = item("assets");
  assets.focus();
  fireEvent.keyDown(assets, { key: " " });
  // False: still prevented, so the list doesn't scroll.
  expect(fireEvent.keyDown(assets, { key: " ", repeat: true })).toBe(false);
  fireEvent.keyDown(assets, { key: " ", repeat: true });
  await act(async () => {});
  expect(api.setLeftOut).toHaveBeenCalledTimes(1);
});

test("holding Space on the checkbox changes the folder once", async () => {
  const api = makeFakeApi();
  await show(api);
  box("assets").focus();
  await press("[Space>3/]");
  expect(api.setLeftOut).toHaveBeenCalledTimes(1);
});

test("holding Right or Left doesn't load a folder twice", async () => {
  const api = makeFakeApi({ folderRows: vi.fn(async () => kids) });
  await show(api);
  item("assets").focus();
  fireEvent.keyDown(item("assets"), { key: "ArrowRight" });
  fireEvent.keyDown(item("assets"), { key: "ArrowRight", repeat: true });
  await act(async () => {});
  expect(api.folderRows).toHaveBeenCalledTimes(1);
  item("assets").focus();
  fireEvent.keyDown(item("assets"), { key: "ArrowLeft" });
  fireEvent.keyDown(item("assets"), { key: "ArrowLeft", repeat: true });
  await act(async () => {});
  expect(item("assets")).toHaveAttribute("aria-expanded", "false");
  expect(api.folderRows).toHaveBeenCalledTimes(1);
});

test("only one row is in the tab order", async () => {
  await show(makeFakeApi());
  const tabbable = () => items().filter((i) => i.tabIndex === 0);
  expect(tabbable()).toEqual([item("assets")]);
  item("assets").focus();
  await press("{ArrowDown}");
  expect(tabbable()).toEqual([item("src")]);
  expect(box("src")).toHaveAttribute("tabindex", "-1");
});

test("when the focused row is hidden, focus moves to its neighbour", async () => {
  const same = row("same", { new: 0, leftOut: true });
  const state = compared();
  state.rowsByParent = { "": [row("a"), same, row("z")] };
  const api = makeFakeApi({
    setLeftOut: vi.fn(async () => reply([row("a"), { ...same, leftOut: false }, row("z")])),
  });
  await show(api, state);
  item("same").focus();
  await press(" ");
  expect(names()).toEqual(["a", "z"]);
  expect(item("z")).toHaveFocus();
  expect(item("z").tabIndex).toBe(0);
});

test("Sync waits for a change to the selection", async () => {
  const answer = deferred<SelectionResult>();
  const api = makeFakeApi({ setLeftOut: vi.fn(() => answer.promise) });
  await show(api);
  await userEvent.click(box("assets"));
  expect(syncButton()).toBeDisabled();
  await act(async () => answer.resolve(reply(withRow("assets", { leftOut: true }))));
  expect(syncButton()).toBeEnabled();
});

test("a pending change blocks the sync call itself, confirmed or not", async () => {
  const answer = deferred<SelectionResult>();
  const api = makeFakeApi();
  const dispatch = vi.fn();
  changeSelection(api, dispatch, 0, () => answer.promise);
  runSync(api, dispatch, false);
  runSync(api, dispatch, true);
  expect(api.startSync).not.toHaveBeenCalled();
  await act(async () => answer.resolve(reply(fixtureRows)));
  runSync(api, dispatch, true);
  expect(api.startSync).toHaveBeenCalledTimes(1);
});

test("the removal dialog can't confirm while a change is pending", async () => {
  const api = makeFakeApi();
  const state = compared({ guards: [{ type: "largeRemoval", side: "right", count: 30, of: 100 }] });
  await show(api, { ...state, confirming: true, changing: 1 });
  expect(button("Remove and sync")).toBeDisabled();
});

test("changes reach the backend in click order and the last reply wins", async () => {
  const first = deferred<SelectionResult>();
  const second = deferred<SelectionResult>();
  const setLeftOut = vi
    .fn<Api["setLeftOut"]>()
    .mockReturnValueOnce(first.promise)
    .mockReturnValueOnce(second.promise);
  await show(makeFakeApi({ setLeftOut }));
  await userEvent.click(box("assets"));
  await userEvent.click(box("src"));
  expect(setLeftOut.mock.calls.map((c) => c[0])).toEqual(["assets"]);
  await act(async () => first.resolve(reply(withRow("assets", { leftOut: true }))));
  expect(setLeftOut.mock.calls.map((c) => c[0])).toEqual(["assets", "src"]);
  expect(syncButton()).toBeDisabled();
  const last = fixtureRows.map((r) =>
    r.path === "assets" || r.path === "src" ? { ...r, leftOut: true } : r,
  );
  await act(async () => second.resolve(reply(last)));
  expect(box("assets")).not.toBeChecked();
  expect(box("src")).not.toBeChecked();
  expect(syncButton()).toBeEnabled();
});

test("a rejected change shows the banner, keeps the ticks and frees Sync", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const api = makeFakeApi({ setLeftOut: vi.fn(() => Promise.reject({ type: "busy" })) });
  await show(api);
  await userEvent.click(box("assets"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't change the selection.");
  expect(box("assets")).toBeChecked();
  expect(syncButton()).toBeEnabled();
});

test("a folder that can't be read is closed again, with a banner", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const api = makeFakeApi({ folderRows: vi.fn(() => Promise.reject({ type: "noSession" })) });
  await show(api);
  await userEvent.click(within(item("assets")).getByRole("button", { name: "Expand assets" }));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't open that folder.");
  expect(item("assets")).toHaveAttribute("aria-expanded", "false");
});

test("replies to an earlier compare are dropped, and its waiting changes never sent", async () => {
  const answer = deferred<SelectionResult>();
  const api = makeFakeApi({ setLeftOut: vi.fn(() => answer.promise) });
  await show(api);
  await userEvent.click(box("assets"));
  await userEvent.click(box("src"));
  await userEvent.click(button("Compare again"));
  await act(async () =>
    answer.resolve(reply([row("stale")], { deletedOnRight: 9 })),
  );
  expect(api.setLeftOut).toHaveBeenCalledTimes(1);
  expect(names()).toContain("assets");
  expect(names()).not.toContain("stale");
  expect(syncButton()).toBeEnabled();
});

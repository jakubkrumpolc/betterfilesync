import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import type { ActionView } from "../../bindings/ActionView";
import type { Category } from "../../bindings/Category";
import type { FolderPartView } from "../../bindings/FolderPartView";
import type { FolderRowView } from "../../bindings/FolderRowView";
import type { ItemPage } from "../../bindings/ItemPage";
import type { ItemQueryView } from "../../bindings/ItemQueryView";
import type { ItemRowView } from "../../bindings/ItemRowView";
import type { Mode } from "../../bindings/Mode";
import type { ReviewView } from "../../bindings/ReviewView";
import { fixtureCompare, fixtureRows } from "../../demo/fixtures";
import type { AppState } from "../../state";
import { makeFakeApi } from "../../test/fakeApi";
import { stubMatchMedia } from "../../test/stubs";
import { compared } from "../compare/states";

beforeEach(() => {
  stubMatchMedia();
  // jsdom has no layout: give the list a 600px window and working scrolling.
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1000);
  // The virtualizer won't scroll past what it thinks is the end.
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (this: Element) {
    return parseFloat((this.firstElementChild as HTMLElement | null)?.style.height ?? "") || 0;
  });
  const tops = new WeakMap<Element, number>();
  Object.defineProperty(HTMLElement.prototype, "scrollTop", {
    configurable: true,
    get(this: Element) {
      return tops.get(this) ?? 0;
    },
    set(this: Element, v: number) {
      tops.set(this, v);
    },
  });
  HTMLElement.prototype.scrollTo = function (this: HTMLElement, options?: unknown) {
    const top = (options as ScrollToOptions | undefined)?.top;
    // As in a browser: a scroll event only when the offset moves, and later.
    if (top === undefined || top === this.scrollTop) return;
    this.scrollTop = top;
    queueMicrotask(() => this.dispatchEvent(new Event("scroll")));
  } as HTMLElement["scrollTo"];
});
afterEach(() => {
  delete (HTMLElement.prototype as { scrollTop?: number }).scrollTop;
  delete (HTMLElement.prototype as { scrollTo?: unknown }).scrollTo;
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const toRight: ActionView = { type: "copy", to: "right" };

function item(path: string, more: Partial<ItemRowView> = {}): ItemRowView {
  return {
    path,
    key: path.replaceAll("\\", "/").toLowerCase(),
    kind: "file",
    movedFrom: null,
    category: "new",
    action: toRight,
    note: null,
    resolution: null,
    included: true,
    folderLeftOut: false,
    left: { size: 1000, modifiedMs: 0 },
    right: null,
    depth: 0,
    parent: null,
    folder: null,
    ...more,
  };
}

/** A backend list: `rows`, or `count` numbered files. */
function backend(rows: ItemRowView[] | number) {
  return vi.fn(async (q: ItemQueryView): Promise<ItemPage> => {
    if (typeof rows !== "number") {
      const page = rows.slice(q.offset, q.offset + q.limit);
      return { rows: page, total: rows.length, found: rows.length };
    }
    const n = Math.max(0, Math.min(q.limit, rows - q.offset));
    return {
      rows: Array.from({ length: n }, (_, i) => item(`f${q.offset + i}.txt`)),
      total: rows,
      found: rows,
    };
  });
}

function files(
  categories: Category[] = [],
  title = "All files",
  review: Partial<ReviewView> = {},
  mode: Mode = "mirror",
): AppState {
  return { ...compared(review, mode), view: { name: "files", categories, title } };
}

async function show(api: Api, initial: AppState = files()) {
  const view = render(
    <StrictMode>
      <App api={api} initial={initial} />
    </StrictMode>,
  );
  await act(async () => {});
  return view;
}

const grid = () => screen.getByRole("treegrid");
const scroller = () => grid().querySelector<HTMLElement>(".file-scroll")!;
/** The rows of the list, without the header. */
const rows = () => within(grid()).queryAllByRole("row").slice(1);
const rowOf = (name: string) => within(grid()).getByText(name).closest<HTMLElement>('[role="row"]')!;
const box = (name: string) => within(grid()).getByRole("checkbox", { name });
const chip = (name: string) =>
  within(screen.getByRole("group", { name: "Filter" })).getByRole("button", { name });
const chips = () =>
  within(screen.getByRole("group", { name: "Filter" }))
    .getAllByRole("button")
    .map((b) => b.textContent);
const asked = (api: Api) => vi.mocked(api.queryItems).mock.calls.map(([q]) => q);
const offsets = (api: Api) => [...new Set(asked(api).map((q) => q.offset))];

async function scrollToRow(i: number) {
  await act(async () => {
    scroller().scrollTop = i * 36;
    fireEvent.scroll(scroller());
  });
}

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
const page = (names: string[], total = names.length): ItemPage => ({
  rows: names.map((n) => item(n)),
  total,
  found: total,
});

test("only visible pages are fetched", async () => {
  const api = makeFakeApi({ queryItems: backend(100_000) });
  await show(api);

  expect(offsets(api)).toEqual([0]);
  expect(asked(api)[0]).toEqual({
    categories: [],
    search: "",
    open: true,
    toggled: [],
    offset: 0,
    limit: 200,
  });
  expect(screen.getByText("100,000 items")).toBeInTheDocument();
  expect(grid()).toHaveAttribute("aria-rowcount", "100001");
  expect(rows().length).toBeGreaterThan(10);
  expect(rows().length).toBeLessThan(60);

  await scrollToRow(50_000);

  expect(offsets(api)).toContain(50_000);
  expect(offsets(api).every((o) => o === 0 || o === 49_800 || o === 50_000)).toBe(true);
  expect(rows().length).toBeLessThan(60);
  expect(rowOf("f50000.txt")).toHaveAttribute("aria-rowindex", "50002");
});

test("shows the columns of a row", async () => {
  const api = makeFakeApi({
    queryItems: backend([
      item("assets\\img\\hero.png", {
        category: "changed",
        action: { type: "replace", on: "right" },
        left: { size: 2_500_000, modifiedMs: new Date(2026, 11, 14, 15, 45).getTime() },
        right: { size: 9, modifiedMs: new Date(2025, 0, 2, 8, 5).getTime() },
      }),
    ]),
  });
  await show(api);
  const headers = within(grid())
    .getAllByRole("columnheader")
    .map((h) => h.textContent);
  expect(headers).toEqual([
    "",
    "Name",
    "Action",
    "Size",
    "Modified on Samsung T7",
    "Modified on HOMENAS",
  ]);
  const row = rowOf("hero.png");
  expect(within(row).getByTitle("assets\\img\\hero.png")).toBeInTheDocument();
  expect(row).toHaveTextContent("Replace on HOMENAS");
  expect(row).toHaveTextContent("2.5 MB");
  expect(row).toHaveTextContent("2026");
  expect(row).toHaveTextContent("2025");
});

test("filter chip sets categories and refetches", async () => {
  const api = makeFakeApi({ queryItems: backend(1000) });
  await show(api);
  expect(chips()).toEqual(["Changes", "New", "Changed", "Remove", "Left alone", "Skipped", "Same"]);
  expect(chip("Changes")).toHaveAttribute("aria-pressed", "true");
  await scrollToRow(500);

  await userEvent.click(chip("Changed"));
  expect(asked(api).at(-1)).toEqual({
    categories: ["changed", "replacesNewer"],
    search: "",
    open: true,
    toggled: [],
    offset: 0,
    limit: 200,
  });
  expect(chip("Changed")).toHaveAttribute("aria-pressed", "true");
  expect(chip("Changes")).toHaveAttribute("aria-pressed", "false");
  expect(scroller().scrollTop).toBe(0);
});

test("conflict and deleted chips show only when they apply", async () => {
  const api = makeFakeApi();
  await show(api, files([], "All files", { deletedOnRight: 2 }, "twoWay"));
  expect(chips()).toContain("Conflicts");
  expect(chips()).toContain("Deleted on HOMENAS");
});

test.each([
  [["replacesNewer"], "Newer files to replace", "Changed"],
  [["remove"], "Files to remove", "Remove"],
  [["skipped"], "Skipped items", "Skipped"],
] as const)("preset categories %j select the chip", async (categories, title, name) => {
  const api = makeFakeApi();
  await show(api, files([...categories], title));
  expect(screen.getByRole("heading", { name: title })).toBeInTheDocument();
  expect(chip(name)).toHaveAttribute("aria-pressed", "true");
  expect(asked(api).every((q) => q.categories.join() === categories.join())).toBe(true);
});

test("Review carries the warning's categories and title here", async () => {
  const api = makeFakeApi();
  await show(api, compared());
  await userEvent.click(screen.getByRole("button", { name: "Review" }));
  expect(screen.getByRole("heading", { name: "Files to remove" })).toBeInTheDocument();
  expect(asked(api).at(-1)?.categories).toEqual(["remove"]);
  expect(chip("Remove")).toHaveAttribute("aria-pressed", "true");

  // Another filter is no longer the warning's list.
  await userEvent.click(chip("New"));
  expect(screen.getByRole("heading", { name: "All files" })).toBeInTheDocument();
});

test("No files match", async () => {
  const api = makeFakeApi();
  await show(api);
  expect(screen.getByText("No files match.")).toBeInTheDocument();
  expect(screen.getByText("0 items")).toBeInTheDocument();
});

test("search is debounced", async () => {
  vi.useFakeTimers();
  const api = makeFakeApi({ queryItems: backend(3) });
  await show(api);
  const before = asked(api).length;
  const search = screen.getByPlaceholderText("Search by name");

  fireEvent.change(search, { target: { value: "i" } });
  await act(() => vi.advanceTimersByTimeAsync(150));
  fireEvent.change(search, { target: { value: "img\\h" } });
  await act(() => vi.advanceTimersByTimeAsync(150));
  expect(asked(api)).toHaveLength(before);

  await act(() => vi.advanceTimersByTimeAsync(100));
  expect(asked(api)).toHaveLength(before + 1);
  // Keys are slash-separated, whatever the user types.
  expect(asked(api).at(-1)?.search).toBe("img/h");
});

test("untick calls setLeftOut and refetches", async () => {
  const list = [item("docs\\a.txt")];
  const api = makeFakeApi({ queryItems: backend(list) });
  await show(api);
  const before = asked(api).length;
  vi.mocked(api.setLeftOut).mockImplementation(async () => {
    list[0] = item("docs\\a.txt", { included: false, action: { type: "nothing" } });
    return { review: { ...fixtureCompare.review }, rows: [], recentProblem: null };
  });

  await userEvent.click(box("a.txt"));

  await waitFor(() => expect(box("a.txt")).not.toBeChecked());
  expect(api.setLeftOut).toHaveBeenCalledWith("docs/a.txt", true, [""]);
  expect(asked(api).length).toBeGreaterThan(before);
  expect(rowOf("a.txt")).toHaveTextContent("Left out");
});

test("deleted-on-right tick opts in", async () => {
  const api = makeFakeApi({
    queryItems: backend([
      item("a.txt", {
        category: "deletedOnRight",
        action: { type: "nothing" },
        note: { type: "deletedOnRight" },
        included: false,
      }),
    ]),
  });
  await show(api, files([], "All files", { deletedOnRight: 1 }, "update"));
  await userEvent.click(box("a.txt"));
  await waitFor(() => expect(api.setOptedIn).toHaveBeenCalledWith("a.txt", true, [""]));
  // It may have been left out on its own, which opting in does not undo.
  expect(api.setLeftOut).toHaveBeenCalledWith("a.txt", false, [""]);
});

test("unticking an opted-in file opts it out", async () => {
  const api = makeFakeApi({
    queryItems: backend([item("a.txt", { note: { type: "deletedOnRight" } })]),
  });
  await show(api, files([], "All files", {}, "update"));
  await userEvent.click(box("a.txt"));
  await waitFor(() => expect(api.setOptedIn).toHaveBeenCalledWith("a.txt", false, [""]));
  expect(api.setLeftOut).not.toHaveBeenCalled();
});

test("a file under an opted-in folder is unticked by leaving it out", async () => {
  const note = { type: "deletedOnRight" } as const;
  const list = [
    item("old", { kind: "dir", category: "deletedOnRight", note, included: false }),
    item("old\\a.txt", { category: "deletedOnRight", note, included: false }),
  ];
  const api = makeFakeApi({ queryItems: backend(list) });
  vi.mocked(api.setOptedIn).mockImplementation(async () => {
    list[0] = item("old", { kind: "dir", note });
    list[1] = item("old\\a.txt", { note });
    return { review: { ...fixtureCompare.review }, rows: [], recentProblem: null };
  });
  await show(api, files([], "All files", {}, "update"));

  await userEvent.click(box("old"));
  await waitFor(() => expect(box("a.txt")).toBeChecked());
  vi.mocked(api.setOptedIn).mockClear();
  vi.mocked(api.setLeftOut).mockClear();
  // Opting the file out would change nothing while its folder is opted in.
  await userEvent.click(box("a.txt"));
  await waitFor(() => expect(api.setLeftOut).toHaveBeenCalledWith("old/a.txt", true, [""]));
  expect(api.setOptedIn).not.toHaveBeenCalled();
});

test("skipped items have no checkbox", async () => {
  const api = makeFakeApi({
    queryItems: backend([
      item("link", {
        category: "skipped",
        action: { type: "nothing" },
        note: { type: "blocked", reason: { type: "link" } },
      }),
    ]),
  });
  await show(api);
  expect(rowOf("link")).toHaveTextContent("Skipped: link");
  expect(within(rowOf("link")).queryByRole("checkbox")).toBeNull();
});

const folder = (path: string, leftOut: boolean): FolderRowView => ({
  ...fixtureRows[0],
  path,
  key: path.replaceAll("\\", "/").toLowerCase(),
  leftOut,
});
const out = { included: false, action: { type: "nothing" } } as const;

test("a file under a left-out folder can't be ticked here", async () => {
  const api = makeFakeApi({
    queryItems: backend([
      item("Deps\\Lib\\x.js", { ...out, folderLeftOut: true }),
      item("docs\\a.txt", out),
    ]),
  });
  await show(api);

  const covered = box("x.js");
  expect(covered).toHaveAttribute("aria-disabled", "true");
  expect(covered).toHaveAccessibleDescription(
    "Its folder is left out. Tick the folder to include it.",
  );
  await userEvent.click(covered);
  rowOf("x.js").focus();
  await userEvent.keyboard(" ");
  expect(api.setLeftOut).not.toHaveBeenCalled();

  // Left out on its own: ticking it works.
  await userEvent.click(box("a.txt"));
  await waitFor(() => expect(api.setLeftOut).toHaveBeenCalledWith("docs/a.txt", false, [""]));
});

const part = (more: Partial<FolderPartView> = {}): FolderPartView => ({
  open: true,
  matches: false,
  files: 2,
  folders: 1,
  bytes: 3_000_000,
  partlyLeftOut: false,
  ...more,
});
const same = { category: "same", action: { type: "nothing" }, kind: "dir" } as const;

/** docs (in (a.txt), b.txt) and c.txt, which close as in the engine. */
function treeBackend() {
  return vi.fn(async (q: ItemQueryView): Promise<ItemPage> => {
    const isOpen = (key: string) => q.open !== q.toggled.includes(key);
    const [docs, inner] = [isOpen("docs"), isOpen("docs/in")];
    const rows = [
      item("docs", { ...same, folder: part({ open: docs }) }),
      ...(docs
        ? [
            item("docs\\in", {
              kind: "dir",
              depth: 1,
              parent: 0,
              folder: part({ open: inner, matches: true, files: 1, folders: 0, bytes: 1000 }),
            }),
            ...(inner ? [item("docs\\in\\a.txt", { depth: 2, parent: 1 })] : []),
            item("docs\\b.txt", { depth: 1, parent: 0 }),
          ]
        : []),
      item("c.txt"),
    ];
    return { rows, total: rows.length, found: 4 };
  });
}
const names = () =>
  rows().map((r) => r.querySelector(".file-name")!.textContent);

test("folders say what is in them", async () => {
  await show(makeFakeApi({ queryItems: treeBackend() }));
  expect(names()).toEqual(["docs", "in", "a.txt", "b.txt", "c.txt"]);
  expect(screen.getByText("4 items")).toBeInTheDocument();
  const docs = rowOf("docs");
  expect(docs).toHaveAttribute("aria-expanded", "true");
  expect(docs).toHaveAttribute("aria-level", "1");
  expect(docs).toHaveTextContent("2 files");
  expect(docs).toHaveTextContent("3 MB");
  // It is on both sides, so nothing happens to the folder itself.
  expect(docs).not.toHaveTextContent("Same");
  expect(rowOf("in")).toHaveTextContent("Copy to HOMENAS, 1 file");
  expect(rowOf("a.txt")).toHaveAttribute("aria-level", "3");
  expect(rowOf("a.txt")).not.toHaveAttribute("aria-expanded");
});

test("a folder closes and opens", async () => {
  const api = makeFakeApi({ queryItems: treeBackend() });
  await show(api);
  await userEvent.click(screen.getByRole("button", { name: "Collapse in" }));
  await waitFor(() => expect(names()).toEqual(["docs", "in", "b.txt", "c.txt"]));
  expect(rowOf("in")).toHaveAttribute("aria-expanded", "false");
  expect(asked(api).at(-1)).toMatchObject({ open: true, toggled: ["docs/in"] });
  await userEvent.click(screen.getByRole("button", { name: "Expand in" }));
  await waitFor(() => expect(names()).toContain("a.txt"));

  // Its name does the same.
  await userEvent.click(within(rowOf("docs")).getByText("docs"));
  await waitFor(() => expect(names()).toEqual(["docs", "c.txt"]));
});

test("collapse all and expand all", async () => {
  await show(makeFakeApi({ queryItems: treeBackend() }));
  await userEvent.click(screen.getByRole("button", { name: "Collapse all" }));
  await waitFor(() => expect(names()).toEqual(["docs", "c.txt"]));
  await userEvent.click(screen.getByRole("button", { name: "Expand docs" }));
  await waitFor(() => expect(names()).toEqual(["docs", "in", "b.txt", "c.txt"]));
  await userEvent.click(screen.getByRole("button", { name: "Expand all" }));
  await waitFor(() => expect(names()).toHaveLength(5));
});

test("a search opens the folders, and leaves them as they were", async () => {
  vi.useFakeTimers();
  const api = makeFakeApi({ queryItems: treeBackend() });
  await show(api);
  fireEvent.click(screen.getByRole("button", { name: "Collapse all" }));
  await act(async () => {});
  const search = screen.getByPlaceholderText("Search by name");
  fireEvent.change(search, { target: { value: "a" } });
  await act(() => vi.advanceTimersByTimeAsync(250));
  expect(asked(api).at(-1)).toMatchObject({ search: "a", open: true, toggled: [] });
  fireEvent.click(screen.getByRole("button", { name: "Collapse docs" }));
  await act(async () => {});
  expect(asked(api).at(-1)).toMatchObject({ search: "a", toggled: ["docs"] });
  fireEvent.change(search, { target: { value: "" } });
  await act(() => vi.advanceTimersByTimeAsync(250));
  expect(asked(api).at(-1)).toMatchObject({ search: "", open: false, toggled: [] });
});

test("folders are used from the keyboard", async () => {
  await show(makeFakeApi({ queryItems: treeBackend() }));
  const user = userEvent.setup();
  rowOf("a.txt").focus();
  // To its folder, close it, and on to the one around it.
  await user.keyboard("{ArrowLeft}");
  expect(rowOf("in")).toHaveFocus();
  await user.keyboard("{ArrowLeft}");
  await waitFor(() => expect(names()).not.toContain("a.txt"));
  expect(rowOf("in")).toHaveFocus();
  await user.keyboard("{ArrowRight}");
  await waitFor(() => expect(names()).toContain("a.txt"));
  await user.keyboard("{ArrowRight}");
  expect(rowOf("a.txt")).toHaveFocus();
  await user.keyboard("{ArrowLeft}{ArrowLeft}");
  await waitFor(() => expect(names()).not.toContain("a.txt"));
  await user.keyboard("{ArrowLeft}");
  expect(rowOf("docs")).toHaveFocus();
});

test("a folder is ticked as a whole", async () => {
  const list = [item("docs", { ...same, folder: part({ partlyLeftOut: true }) })];
  const api = makeFakeApi({ queryItems: backend(list) });
  await show(api);
  expect(box("docs")).toBePartiallyChecked();
  await userEvent.click(box("docs"));
  await waitFor(() => expect(api.setLeftOut).toHaveBeenCalledWith("docs", true, [""]));
});

test("a left-out folder says so", async () => {
  const list = [item("docs", { ...same, included: false, folder: part() })];
  await show(makeFakeApi({ queryItems: backend(list) }));
  expect(rowOf("docs")).toHaveTextContent("Left out, 2 files");
  expect(box("docs")).not.toBeChecked();
});

test("the header names the folder that was scrolled into", async () => {
  const api = makeFakeApi({
    queryItems: vi.fn(async (q: ItemQueryView) => ({
      rows: Array.from({ length: q.limit }, (_, i) =>
        item(`docs\\in\\f${q.offset + i}.txt`, { depth: 2, parent: 1 }),
      ),
      total: 1000,
      found: 1000,
    })),
  });
  await show(api);
  await scrollToRow(300);
  expect(screen.getByRole("columnheader", { name: /^Name/ })).toHaveTextContent("Name in docs\\in");
});

const conflict = (more: Partial<ItemRowView> = {}) =>
  item("plan.docx", {
    category: "conflict",
    action: { type: "nothing" },
    note: { type: "conflict", conflict: { type: "bothChanged" } },
    right: { size: 2000, modifiedMs: 0 },
    ...more,
  });
const twoWay = () => files(["conflict"], "Conflicts", {}, "twoWay");

test.each([
  ["Keep Samsung T7's", "keepLeft"],
  ["Keep HOMENAS's", "keepRight"],
  ["Keep both", "keepBoth"],
  ["Leave alone", null],
] as const)("conflict menu resolves: %s", async (name, resolution) => {
  const api = makeFakeApi({ queryItems: backend([conflict()]) });
  await show(api, twoWay());
  await userEvent.click(screen.getByRole("button", { name: "Choose" }));
  await userEvent.click(screen.getByRole("menuitem", { name }));
  await waitFor(() =>
    expect(api.setResolution).toHaveBeenCalledWith("plan.docx", resolution, [""]),
  );
});

test("kind mismatch has no menu", async () => {
  const api = makeFakeApi({
    queryItems: backend([
      conflict({ note: { type: "conflict", conflict: { type: "kindMismatch" } } }),
    ]),
  });
  await show(api, twoWay());
  expect(screen.queryByRole("button", { name: "Choose" })).toBeNull();
  expect(rowOf("plan.docx")).toHaveTextContent("File on one side, folder on the other");
});

test("a left-out conflict has no menu", async () => {
  const api = makeFakeApi({ queryItems: backend([conflict({ included: false })]) });
  await show(api, twoWay());
  expect(screen.queryByRole("button", { name: "Choose" })).toBeNull();
});

test("a reply for an earlier filter never lands", async () => {
  const slow = deferred<ItemPage>();
  const api = makeFakeApi({
    queryItems: vi.fn((q: ItemQueryView) =>
      q.categories.length === 0 ? slow.promise : Promise.resolve(page(["new.txt"])),
    ),
  });
  await show(api);
  await userEvent.click(chip("New"));
  await act(async () => slow.resolve(page(["stale.txt"], 9)));
  expect(screen.getByText("new.txt")).toBeInTheDocument();
  expect(screen.queryByText("stale.txt")).toBeNull();
  expect(screen.getByText("1 item")).toBeInTheDocument();
});

test("a reply for an earlier search never lands", async () => {
  vi.useFakeTimers();
  const slow = deferred<ItemPage>();
  const api = makeFakeApi({
    queryItems: vi.fn((q: ItemQueryView) =>
      q.search === "a" ? slow.promise : Promise.resolve(page([`${q.search || "all"}.txt`])),
    ),
  });
  await show(api);
  const search = screen.getByPlaceholderText("Search by name");
  for (const value of ["a", "ab"]) {
    fireEvent.change(search, { target: { value } });
    await act(() => vi.advanceTimersByTimeAsync(250));
  }
  await act(async () => slow.resolve(page(["stale.txt"], 9)));
  expect(screen.getByText("ab.txt")).toBeInTheDocument();
  expect(screen.queryByText("stale.txt")).toBeNull();
  expect(screen.getByText("1 item")).toBeInTheDocument();
});

test("a reply from before a selection change never lands", async () => {
  const slow = deferred<ItemPage>();
  let ticked = false;
  const api = makeFakeApi({
    queryItems: vi.fn((q: ItemQueryView) => {
      const name = ticked ? "after.txt" : "before.txt";
      if (q.offset === 200 && !ticked) return slow.promise;
      return Promise.resolve({
        rows: Array.from({ length: 200 }, (_, i) => item(`${q.offset + i}-${name}`)),
        total: 1000,
        found: 1000,
      });
    }),
  });
  await show(api);
  await scrollToRow(250);
  await scrollToRow(0);
  ticked = true;
  await userEvent.click(box("0-before.txt"));
  await screen.findByText("0-after.txt");
  await act(async () => slow.resolve(page(["stale.txt"], 9)));
  await scrollToRow(250);
  await screen.findByText("250-after.txt");
  expect(screen.queryByText("stale.txt")).toBeNull();
  expect(screen.getByText("1,000 items")).toBeInTheDocument();
});

test("a reply for an earlier compare never lands", async () => {
  const slow = deferred<ItemPage>();
  const api = makeFakeApi({
    queryItems: vi
      .fn()
      .mockReturnValueOnce(slow.promise)
      .mockImplementation(async () => page(["new.txt"])),
  });
  await show(api);
  const click = (name: string) => userEvent.click(screen.getByRole("button", { name }));
  await click("Back");
  await click("Compare again");
  await click("Show all files");
  await act(async () => slow.resolve(page(["stale.txt"], 9)));
  expect(screen.getByText("new.txt")).toBeInTheDocument();
  expect(screen.queryByText("stale.txt")).toBeNull();
});

test("old rows and focus stay while the new page is on its way", async () => {
  const next = deferred<ItemPage>();
  const api = makeFakeApi({
    queryItems: vi.fn(async () => page(Array.from({ length: 100 }, (_, i) => `${i}.txt`))),
  });
  await show(api);
  await scrollToRow(40);
  const first = asked(api).length;
  await userEvent.click(box("45.txt"));
  await waitFor(() => expect(asked(api).length).toBeGreaterThan(first));
  vi.mocked(api.queryItems).mockReturnValue(next.promise);
  const focused = box("45.txt");
  const before = asked(api).length;
  await userEvent.click(focused);
  await waitFor(() => expect(asked(api).length).toBeGreaterThan(before));

  expect(screen.getByText("45.txt")).toBeInTheDocument();
  expect(screen.getByText("100 items")).toBeInTheDocument();
  expect(focused).toHaveFocus();
  expect(scroller().scrollTop).toBe(40 * 36);
});

test("a rejected page says so, without retrying by itself", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const api = makeFakeApi({ queryItems: vi.fn().mockRejectedValue(new Error("boom")) });
  await show(api);
  await act(() => new Promise((r) => setTimeout(r, 50)));
  const calls = asked(api).length;
  expect(calls).toBe(1);
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't load the files.");
  expect(screen.queryByText("No files match.")).toBeNull();

  vi.mocked(api.queryItems).mockResolvedValue(page(["back.txt"]));
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByText("back.txt");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a rejected refetch drops the outdated rows", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const api = makeFakeApi({ queryItems: vi.fn(async () => page(["old.txt"])) });
  await show(api);
  vi.mocked(api.queryItems).mockRejectedValue(new Error("boom"));
  await userEvent.click(box("old.txt"));
  await waitFor(() => expect(screen.queryByText("old.txt")).toBeNull());
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't load the files.");
});

test("a row that leaves the list takes nothing with it", async () => {
  const note = { type: "deletedOnRight" } as const;
  const gone = { category: "deletedOnRight", note, included: false } as const;
  const list = [item("a.txt", gone), item("b.txt", gone)];
  const api = makeFakeApi({ queryItems: backend(list) });
  vi.mocked(api.setOptedIn).mockImplementation(async (key: string) => {
    list.splice(list.findIndex((r) => r.key === key), 1);
    return { review: { ...fixtureCompare.review }, rows: [], recentProblem: null };
  });
  await show(api, files(["deletedOnRight"], "Deleted on HOMENAS", { deletedOnRight: 2 }, "update"));

  // The last row goes: the focus moves to the one that is now last.
  rowOf("b.txt").focus();
  await userEvent.keyboard(" ");
  // Two changes and a new page: more than one turn when the machine is busy.
  await screen.findByText("1 item");
  await waitFor(() => expect(rowOf("a.txt")).toHaveFocus());

  // The only row goes: the focus moves to the selected chip.
  await userEvent.keyboard(" ");
  await screen.findByText("No files match.");
  await waitFor(() => expect(chip("Deleted on HOMENAS")).toHaveFocus());
});

test("rows are used from the keyboard", async () => {
  const api = makeFakeApi({ queryItems: backend(1000) });
  await show(api);
  const user = userEvent.setup();

  await user.click(screen.getByPlaceholderText("Search by name"));
  await user.tab();
  expect(rowOf("f0.txt")).toHaveFocus();
  await user.keyboard("{ArrowDown}{ArrowDown}{ArrowUp}");
  expect(rowOf("f1.txt")).toHaveFocus();
  await user.tab();
  expect(box("f1.txt")).toHaveFocus();
  await user.keyboard("{ArrowDown}");
  expect(rowOf("f2.txt")).toHaveFocus();

  await user.keyboard("[Space>3/]");
  await waitFor(() => expect(api.setLeftOut).toHaveBeenCalled());
  expect(api.setLeftOut).toHaveBeenCalledTimes(1);
  expect(api.setLeftOut).toHaveBeenCalledWith("f2.txt", true, [""]);

  await user.keyboard("{End}");
  await waitFor(() => expect(rowOf("f999.txt")).toHaveFocus());
  expect(offsets(api)).toContain(800);
  await user.keyboard("{Home}");
  await waitFor(() => expect(rowOf("f0.txt")).toHaveFocus());
});

test("a focused row that scrolls out of view keeps the focus", async () => {
  const api = makeFakeApi({ queryItems: backend(100_000) });
  await show(api);
  rowOf("f3.txt").focus();
  await scrollToRow(5000);
  expect(rowOf("f3.txt")).toHaveFocus();
  expect(rows().length).toBeLessThan(60);
  // Using it brings it back into view.
  await userEvent.keyboard("{ArrowDown}");
  expect(rowOf("f4.txt")).toHaveFocus();
  expect(scroller().scrollTop).toBeLessThanOrEqual(4 * 36);
});

test("Back returns to Compare with its folders as before", async () => {
  const api = makeFakeApi();
  const state: AppState = {
    ...files(),
    expanded: ["", "assets"],
    rowsByParent: { "": fixtureRows, assets: [folder("assets\\video", false)] },
  };
  await show(api, state);
  await userEvent.click(screen.getByRole("button", { name: "Back" }));
  expect(screen.getByRole("treeitem", { name: "assets" })).toHaveAttribute("aria-expanded", "true");
  expect(screen.getByRole("treeitem", { name: "video" })).toBeInTheDocument();
});

test("a refused change is shown here", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const api = makeFakeApi({
    queryItems: backend(1),
    setLeftOut: vi.fn().mockRejectedValue({ type: "notApplicable" }),
  });
  await show(api);
  await userEvent.click(box("f0.txt"));
  await screen.findByRole("alert");
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't change the selection.");
});

test("scrolling does not hold the search back", async () => {
  vi.useFakeTimers();
  const api = makeFakeApi({ queryItems: backend(1000) });
  await show(api);
  fireEvent.change(screen.getByPlaceholderText("Search by name"), { target: { value: "f1" } });
  await act(() => vi.advanceTimersByTimeAsync(150));
  await scrollToRow(100);
  await act(() => vi.advanceTimersByTimeAsync(60));
  expect(asked(api).at(-1)?.search).toBe("f1");
});

test("the focus is not taken back after the user let go of it", async () => {
  const api = makeFakeApi({ queryItems: backend(1000) });
  await show(api);
  rowOf("f3.txt").focus();
  act(() => rowOf("f3.txt").blur());
  await scrollToRow(1);
  expect(document.body).toHaveFocus();
});

test.each([
  ["first", "{ArrowUp}", 0],
  ["first", "{Home}", 0],
  ["last", "{ArrowDown}", 29],
  ["last", "{End}", 29],
])("a key at the %s row does not take the focus back later: %s", async (_, key, at) => {
  const api = makeFakeApi({ queryItems: backend(30) });
  await show(api);
  await scrollToRow(at);
  const user = userEvent.setup();
  rowOf(`f${at}.txt`).focus();
  await user.keyboard(key);
  expect(rowOf(`f${at}.txt`)).toHaveFocus();

  const search = screen.getByPlaceholderText("Search by name");
  await user.click(search);
  await user.keyboard("abc");
  expect(search).toHaveValue("abc");
  expect(search).toHaveFocus();
});

test("Space acts on the row on screen, not on one that has not been painted", async () => {
  const next = deferred<ItemPage>();
  const api = makeFakeApi({ queryItems: vi.fn(async () => page(["a.txt", "b.txt"])) });
  await show(api);
  vi.mocked(api.queryItems).mockReturnValue(next.promise);
  await userEvent.click(box("b.txt"));
  await waitFor(() => expect(asked(api).length).toBeGreaterThan(1));
  vi.mocked(api.setLeftOut).mockClear();
  const row = rowOf("a.txt");
  row.focus();
  await act(async () => {});

  // The new page arrives and the key is pressed before React repaints.
  const env = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
  const before = env.IS_REACT_ACT_ENVIRONMENT;
  env.IS_REACT_ACT_ENVIRONMENT = false;
  try {
    next.resolve(page(["c.txt", "a.txt"]));
    await next.promise;
    expect(row).toHaveTextContent("a.txt");
    row.dispatchEvent(new KeyboardEvent("keydown", { key: " ", bubbles: true }));
  } finally {
    env.IS_REACT_ACT_ENVIRONMENT = before;
  }

  await waitFor(() => expect(api.setLeftOut).toHaveBeenCalled());
  expect(api.setLeftOut).toHaveBeenCalledWith("a.txt", true, [""]);
});

test.each([
  ["deleted on the right", { right: null }],
  ["deleted on the left", { left: null }],
])("no Keep both for a file %s", async (_, sides) => {
  const note = {
    type: "conflict",
    conflict: { type: "changedAndDeleted", deletedOn: "right" },
  } as const;
  const api = makeFakeApi({ queryItems: backend([conflict({ note, ...sides })]) });
  await show(api, twoWay());
  await userEvent.click(screen.getByRole("button", { name: "Choose" }));
  expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual([
    "Keep Samsung T7's",
    "Keep HOMENAS's",
    "Leave alone",
  ]);
});

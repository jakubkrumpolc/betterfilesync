import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import { fixtureHistory } from "../../demo/fixtures";
import { initialState } from "../../state";
import { makeFakeApi } from "../../test/fakeApi";
import { stubMatchMedia } from "../../test/stubs";

beforeEach(() => {
  stubMatchMedia();
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(300);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function show(overrides: Partial<Api> = {}) {
  const api = makeFakeApi(overrides);
  render(
    <StrictMode>
      <App api={api} initial={initialState} />
    </StrictMode>,
  );
  await click("History");
  return api;
}
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const click = async (name: string | RegExp) => {
  await userEvent.click(button(name));
  await act(async () => {});
};
const rows = () => within(screen.getByRole("list", { name: "Past transfers" })).getAllByRole("listitem");
/** Opens the transfer at `i`. */
const open = async (i: number) => {
  await userEvent.click(within(rows()[i]).getByRole("button"));
  await act(async () => {});
};

test("lists past transfers with what they did", async () => {
  await show();
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("History");
  expect(rows()).toHaveLength(fixtureHistory.length);
  expect(rows()[0]).toHaveTextContent("Samsung T7 Projects\\Website");
  expect(rows()[0]).toHaveTextContent("18.3 GB, 1,185 files");
  expect(rows()[1]).toHaveTextContent("240 files moved");
  expect(rows()[1]).toHaveTextContent("Yesterday");
  expect(rows()[2]).toHaveTextContent("HOMENAS was full");
  await click("Back");
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("New transfer");
});

test("opens one with its files, and comes back to its row", async () => {
  const api = await show({
    historyLog: vi.fn(async () => ({
      offset: 0,
      rows: [
        {
          path: "New\\a.jpg",
          movedFrom: "Old\\a.jpg",
          action: "move" as const,
          to: "right" as const,
          size: 9,
          result: { type: "done" as const },
        },
      ],
      total: 1,
      problems: 0,
      notDone: 0,
    })),
  });
  await open(0);
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
    "Done. 1,185 files copied, 6 removed.",
  );
  expect(vi.mocked(api.historyLog).mock.calls[0][0]).toBe("h1");
  expect(screen.getByText("Moved on HOMENAS, from Old\\a.jpg")).toBeInTheDocument();
  await click("Open log");
  expect(api.openHistoryLog).toHaveBeenCalledExactlyOnceWith("h1");
  await click("Open restore folder");
  expect(api.openHistoryRestoreFolder).toHaveBeenCalledExactlyOnceWith("h1", "right");
  await click("Back to History");
  expect(within(rows()[0]).getByRole("button")).toHaveFocus();
});

test("one from before 0.3.0 shows only what is known", async () => {
  await show();
  await open(3);
  const labels = [...document.querySelectorAll(".stat dt")].map((el) => el.textContent);
  expect(labels).toEqual(["Files copied", "Problems"]);
  expect(screen.queryByRole("button", { name: "Open restore folder" })).toBeNull();
});

test("a restore folder that can't be opened says so", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  await show({ openHistoryRestoreFolder: vi.fn(async () => Promise.reject("gone")) });
  await open(0);
  await click("Open restore folder");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn't open the restore folder. It may be gone, or HOMENAS isn't connected.",
  );
});

test("puts its folders and mode on the start screen", async () => {
  const api = await show();
  await open(1);
  await click("Use these folders");
  expect(api.historyFolders).toHaveBeenCalledExactlyOnceWith("h2");
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("New transfer");
  expect(screen.getByRole("radio", { name: "Two-way" })).toBeChecked();
  expect(api.inspectFolder).toHaveBeenCalledWith("E:\\Left");
  expect(api.inspectFolder).toHaveBeenCalledWith("F:\\Right");
});

test("asks for a drive that isn't connected", async () => {
  await show({ historyFolders: vi.fn(async () => ({ left: null, right: "F:\\Right" })) });
  await open(0);
  await click("Use these folders");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Samsung T7 isn't connected. Connect it, then try again.",
  );
});

test("names a missing folder, not a missing PC", async () => {
  await show({ historyFolders: vi.fn(async () => ({ left: null, right: "F:\\Right" })) });
  await open(1);
  await click("Use these folders");
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't find the folder on This PC.");
});

test("an answer that comes after leaving changes nothing", async () => {
  let answer!: (f: { left: string; right: string }) => void;
  const historyFolders = vi.fn(() => new Promise<{ left: string; right: string }>((r) => (answer = r)));
  const api = await show({ historyFolders });
  await open(1);
  await click("Use these folders");
  expect(button("Use these folders")).toBeDisabled();
  await click("Back to History");
  await act(async () => answer({ left: "E:\\Left", right: "F:\\Right" }));
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("History");
  expect(api.inspectFolder).not.toHaveBeenCalled();
});

test("says how many problems there were, also without the log", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  await show({ historyLog: vi.fn(async () => Promise.reject("deleted")) });
  await open(3);
  const problems = [...document.querySelectorAll(".stat")].map((el) => el.textContent);
  expect(problems).toContain("Problems1");
  expect(screen.getByRole("button", { name: "Problems" })).toBeInTheDocument();
});

test("the focus starts at Back", async () => {
  await show();
  expect(button("Back")).toHaveFocus();
});

test("empty, and one that can't be read", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const historyList = vi.fn<Api["historyList"]>().mockRejectedValue("boom");
  await show({ historyList });
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't load the history.");
  historyList.mockResolvedValue([]);
  await click("Try again");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByText("Your transfers show up here.")).toBeInTheDocument();
});

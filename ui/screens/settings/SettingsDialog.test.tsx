import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { type Api, ApiContext } from "../../api";
import type { SettingsResult } from "../../bindings/SettingsResult";
import type { SettingsView } from "../../bindings/SettingsView";
import type { ThemeChoice } from "../../bindings/ThemeChoice";
import { fixtureSettings } from "../../demo/fixtures";
import { RELEASES } from "../../lib/releases";
import { makeFakeApi } from "../../test/fakeApi";
import SettingsDialog from "./SettingsDialog";

afterEach(() => vi.restoreAllMocks());

const view = (...alwaysLeaveOut: string[]): SettingsView => ({
  alwaysLeaveOut,
  builtIn: fixtureSettings.builtIn,
  problem: null,
  theme: "auto",
  checkCopies: false,
  checkUpdates: true,
  keepScreenOn: false,
  findMoves: true, measureSpeed: false,
});
const savedTheme = (theme: ThemeChoice) => ({
  type: "saved" as const,
  settings: { ...view(), theme },
});
const saved = (...names: string[]) => ({ type: "saved" as const, settings: view(...names) });

function show(overrides: Partial<Api> = {}) {
  const api = makeFakeApi(overrides);
  const onClose = vi.fn();
  render(
    <ApiContext.Provider value={api}>
      <SettingsDialog onClose={onClose} />
    </ApiContext.Provider>,
  );
  return { api, onClose, user: userEvent.setup() };
}

const input = () => screen.findByPlaceholderText("Name, such as node_modules");
const remove = (name: string) => screen.getByRole("button", { name: `Remove ${name}` });

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

test("says why the names are missing, until a name is saved", async () => {
  const { user } = show({
    settingsGet: vi.fn(async () => ({ ...view(), problem: "damaged" as const })),
    settingsAdd: vi.fn(async () => saved("cache")),
  });
  await user.type(await input(), "cache");
  expect(screen.getByRole("alert")).toHaveTextContent(
    'Your "Always leave out" list was damaged and is empty now, and the other settings are back to their defaults.',
  );
  await user.click(screen.getByRole("button", { name: "Add" }));
  expect(screen.queryByRole("alert")).toBeNull();
});

const theme = (name: string) => screen.getByRole("radio", { name });

test("shows the saved theme and changes it at once", async () => {
  const answer = deferred<SettingsResult>();
  const { api, user } = show({
    settingsGet: vi.fn(async () => ({ ...view("one"), theme: "light" as const })),
    settingsSetTheme: vi.fn(() => answer.promise),
  });
  await input();
  expect(screen.getByRole("radiogroup", { name: "Theme" })).toBeInTheDocument();
  expect(theme("Light")).toBeChecked();
  await user.click(theme("Dark"));
  expect(api.settingsSetTheme).toHaveBeenCalledExactlyOnceWith("dark");
  expect(theme("Dark")).toBeChecked();
  await act(async () => answer.resolve(savedTheme("dark")));
  expect(theme("Dark")).toBeChecked();
  // The answer is about the theme; the names on screen stay.
  expect(screen.getByText("one")).toBeInTheDocument();
  await user.click(theme("Dark"));
  expect(api.settingsSetTheme).toHaveBeenCalledTimes(1);
});

test("a theme that can't be saved goes back, and says so", async () => {
  const { user } = show({
    settingsSetTheme: vi.fn(async () => ({
      type: "rejected" as const,
      error: { type: "couldNotSave" as const, detail: "disk full" },
    })),
  });
  await input();
  await user.click(theme("Dark"));
  expect(screen.getByRole("alert")).toHaveTextContent("disk full");
  expect(theme("Auto")).toBeChecked();
  // It has nothing to do with the name field.
  expect(await input()).toBeValid();
});

test("themes picked quickly are saved in order, and the last one stays", async () => {
  const first = deferred<SettingsResult>();
  const setTheme = vi
    .fn<Api["settingsSetTheme"]>()
    .mockReturnValueOnce(first.promise)
    .mockResolvedValueOnce(savedTheme("dark"));
  const { user } = show({ settingsSetTheme: setTheme });
  await input();
  theme("Auto").focus();
  await user.keyboard("{ArrowRight}{ArrowRight}");
  expect(theme("Dark")).toBeChecked();
  expect(setTheme.mock.calls).toEqual([["light"]]);
  await act(async () => first.resolve(savedTheme("light")));
  expect(setTheme.mock.calls).toEqual([["light"], ["dark"]]);
  expect(theme("Dark")).toBeChecked();
});

test("lists names and removes one", async () => {
  const { api, user } = show({
    settingsGet: vi.fn(async () => view("node_modules", "*.tmp")),
    settingsRemove: vi.fn(async () => saved("*.tmp")),
  });
  await input();
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
  expect(
    screen.getByText(
      "Folders and files with these names are skipped in every transfer. Use * as a wildcard.",
    ),
  ).toBeInTheDocument();
  expect(screen.getByText("Changes apply the next time you compare.")).toBeInTheDocument();
  // A long name is cut off on screen; the title has all of it.
  expect(screen.getByTitle("node_modules")).toHaveTextContent("node_modules");

  await user.click(remove("node_modules"));
  expect(api.settingsRemove).toHaveBeenCalledExactlyOnceWith("node_modules");
  expect(screen.queryByText("node_modules")).toBeNull();
  expect(screen.getByText("*.tmp")).toBeInTheDocument();
});

test("adds with enter", async () => {
  const { api, user } = show({
    settingsAdd: vi.fn(async () => saved("node_modules", "target")),
  });
  await user.type(await input(), "  target {Enter}");
  expect(api.settingsAdd).toHaveBeenCalledExactlyOnceWith("target");
  expect(screen.getByText("target")).toBeInTheDocument();
  expect(await input()).toHaveValue("");
});

test("the Add button adds too", async () => {
  const { api, user } = show({ settingsAdd: vi.fn(async () => saved("node_modules", "dist")) });
  await user.type(await input(), "dist");
  await user.click(screen.getByRole("button", { name: "Add" }));
  expect(api.settingsAdd).toHaveBeenCalledExactlyOnceWith("dist");
  expect(screen.getByText("dist")).toBeInTheDocument();
});

test("rejected name shows message and keeps text", async () => {
  const message = "Use a name, not a path, such as node_modules.";
  const { user } = show({
    settingsAdd: vi.fn(async () => ({
      type: "rejected" as const,
      error: { type: "isPath" as const },
    })),
  });
  await user.type(await input(), "a/b{Enter}");
  expect(screen.getByRole("alert")).toHaveTextContent(message);
  expect(await input()).toHaveValue("a/b");
  expect(await input()).toHaveAccessibleDescription(message);
  // The message was about the text that was there.
  await user.type(await input(), "c");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a failed save call says so and keeps text", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const { user } = show({ settingsAdd: vi.fn(async () => Promise.reject("boom")) });
  await user.type(await input(), "target{Enter}");
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't save the setting: boom");
  expect(await input()).toHaveValue("target");
});

test("built-in names behind a disclosure", async () => {
  const { user } = show();
  await input();
  const toggle = screen.getByRole("button", { name: "Show built-in names" });
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  expect(screen.queryByText("Thumbs.db")).toBeNull();
  await user.click(toggle);
  expect(toggle).toHaveAttribute("aria-expanded", "true");
  const list = screen.getByRole("list", { name: "Built-in names" });
  expect(within(list).getAllByRole("listitem")).toHaveLength(fixtureSettings.builtIn.length);
  expect(within(list).getByText("Thumbs.db")).toBeInTheDocument();
  // Built-in names can't be removed.
  expect(within(list).queryByRole("button")).toBeNull();
  await user.click(toggle);
  expect(screen.queryByText("Thumbs.db")).toBeNull();
});

test("shows version", async () => {
  show({ appVersion: vi.fn(async () => "1.2.3") });
  expect(await screen.findByText("FastFileSync 1.2.3")).toBeInTheDocument();
});

test("What's new opens over the settings, newest version first", async () => {
  const { onClose, user } = show();
  const link = await screen.findByRole("button", { name: "What's new" });
  await user.click(link);
  const news = screen.getByRole("dialog", { name: "What's new in FastFileSync" });
  const versions = within(news).getAllByRole("heading", { level: 3 });
  expect(versions.map((h) => h.textContent)).toEqual(RELEASES.map((r) => `Version ${r.version}`));
  expect(within(news).getAllByRole("listitem").length).toBeGreaterThan(RELEASES.length);

  // Closing it goes back to the settings.
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog", { name: "What's new in FastFileSync" })).toBeNull();
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
  expect(link).toHaveFocus();
  expect(onClose).not.toHaveBeenCalled();
});

test("settings that can't be read show a message, not an empty list", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  show({ settingsGet: vi.fn(async () => Promise.reject("boom")) });
  expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't load your settings.");
  expect(screen.queryByRole("list")).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.getByText("FastFileSync 0.5.0")).toBeInTheDocument();
});

test("a double or held Enter adds once", async () => {
  const answer = deferred<SettingsResult>();
  const { api, user } = show({ settingsAdd: vi.fn(() => answer.promise) });
  await user.type(await input(), "target{Enter}{Enter}");
  expect(api.settingsAdd).toHaveBeenCalledTimes(1);
  await act(async () => answer.resolve(saved("node_modules", "target")));
  await user.type(await input(), "dist");
  await user.keyboard("[Enter>3/]");
  expect(api.settingsAdd).toHaveBeenCalledTimes(2);
});

test("text typed while a name is being added stays", async () => {
  const answer = deferred<SettingsResult>();
  const { user } = show({ settingsAdd: vi.fn(() => answer.promise) });
  await user.type(await input(), "target{Enter}");
  await user.type(await input(), "s");
  await act(async () => answer.resolve(saved("node_modules", "target")));
  expect(await input()).toHaveValue("targets");
});

test("one change at a time, so an older list never comes back", async () => {
  const answer = deferred<SettingsResult>();
  const { api, user } = show({
    settingsGet: vi.fn(async () => view("one", "two")),
    settingsRemove: vi.fn(() => answer.promise),
  });
  await input();
  await user.click(remove("one"));
  await user.click(remove("two"));
  await user.type(await input(), "three{Enter}");
  expect(api.settingsRemove).toHaveBeenCalledExactlyOnceWith("one");
  expect(api.settingsAdd).not.toHaveBeenCalled();
  await act(async () => answer.resolve(saved("two")));
  expect(await input()).toHaveValue("three");
});

test("focus moves to the next name after removing, then to the input", async () => {
  const { user } = show({
    settingsGet: vi.fn(async () => view("one", "two", "three")),
    settingsRemove: vi
      .fn<Api["settingsRemove"]>()
      .mockResolvedValueOnce(saved("one", "three"))
      .mockResolvedValueOnce(saved("one"))
      .mockResolvedValueOnce(saved()),
  });
  await input();
  await user.click(remove("two"));
  expect(remove("three")).toHaveFocus();
  // The last one: the one before it.
  await user.keyboard("{Enter}");
  expect(remove("one")).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(await input()).toHaveFocus();
});

test("a held Enter removes one name", async () => {
  const { api, user } = show({
    settingsGet: vi.fn(async () => view("one", "two")),
    settingsRemove: vi.fn(async () => saved("two")),
  });
  await input();
  remove("one").focus();
  await user.keyboard("[Enter>3/]");
  expect(api.settingsRemove).toHaveBeenCalledTimes(1);
});

test("Esc closes", async () => {
  const { onClose, user } = show();
  await input();
  await user.keyboard("{Escape}");
  expect(onClose).toHaveBeenCalled();
});

const switchOf = (name: string) => screen.getByRole("switch", { name });

test("moves are recognised and the screen may go dark, until switched", async () => {
  const { api, user } = show();
  await input();
  const moves = switchOf("Recognise moved and renamed files");
  const check = switchOf("Keep the screen on during a transfer");
  expect(moves).toBeChecked();
  expect(check).not.toBeChecked();
  await user.click(moves);
  await user.click(check);
  expect(api.settingsSetFindMoves).toHaveBeenCalledExactlyOnceWith(false);
  expect(api.settingsSetKeepScreenOn).toHaveBeenCalledExactlyOnceWith(true);
  expect(moves).not.toBeChecked();
  expect(check).toBeChecked();
});

test("a switch that can't be saved goes back, and says so", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const { user } = show({ settingsSetKeepScreenOn: vi.fn(async () => Promise.reject("boom")) });
  await input();
  await user.click(switchOf("Keep the screen on during a transfer"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't save the setting: boom");
  expect(switchOf("Keep the screen on during a transfer")).not.toBeChecked();
});

import { expect, test } from "vitest";
import { fixtureCompare } from "./demo/fixtures";
import { initialState, reducer, sideNames } from "./state";

test("goTo switches the view", () => {
  expect(initialState.view).toEqual({ name: "start" });
  const s = reducer(initialState, { type: "goTo", view: { name: "comparing" } });
  expect(s.view).toEqual({ name: "comparing" });
});

test("openChooser sets the chooser and closeChooser clears it", () => {
  const open = reducer(initialState, { type: "openChooser", side: "right" });
  expect(open.chooser).toBe("right");
  expect(reducer(open, { type: "closeChooser" }).chooser).toBeNull();
});

test("setBanner(null) clears the banner", () => {
  const s = reducer(initialState, { type: "setBanner", text: "Something happened." });
  expect(s.banner).toBe("Something happened.");
  expect(reducer(s, { type: "setBanner", text: null }).banner).toBeNull();
});

test("settings open and close", () => {
  const s = reducer(initialState, { type: "openSettings" });
  expect(s.settingsOpen).toBe(true);
  expect(reducer(s, { type: "closeSettings" }).settingsOpen).toBe(false);
});

test("sideNames are the device names", () => {
  expect(sideNames(fixtureCompare)).toEqual({ left: "Samsung T7", right: "HOMENAS" });
});

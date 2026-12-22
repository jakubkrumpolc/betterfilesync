import { afterEach, beforeEach, expect, test } from "vitest";
import { installNativeBehavior } from "./native";

let remove: () => void;
beforeEach(() => {
  remove = installNativeBehavior(window);
});
afterEach(() => remove());

function key(target: EventTarget, init: KeyboardEventInit) {
  const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(e);
  return e;
}

test("the browser context menu is blocked", () => {
  const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
  document.body.dispatchEvent(e);
  expect(e.defaultPrevented).toBe(true);
});

test.each([
  ["F5", { key: "F5" }],
  ["Ctrl+R", { key: "r", ctrlKey: true }],
  ["Ctrl+F", { key: "f", ctrlKey: true }],
  ["Ctrl+P", { key: "p", ctrlKey: true }],
  ["Ctrl+U", { key: "u", ctrlKey: true }],
  ["Ctrl+Plus", { key: "+", ctrlKey: true }],
  ["Ctrl+0", { key: "0", ctrlKey: true }],
])("%s is blocked", (_n, init) => {
  expect(key(document.body, init).defaultPrevented).toBe(true);
});

test("copy and paste still work in a text field", () => {
  const input = document.createElement("input");
  document.body.append(input);
  expect(key(input, { key: "c", ctrlKey: true }).defaultPrevented).toBe(false);
  expect(key(input, { key: "v", ctrlKey: true }).defaultPrevented).toBe(false);
  input.remove();
});

test("cleanup restores the browser behaviour", () => {
  remove();
  expect(key(document.body, { key: "F5" }).defaultPrevented).toBe(false);
  remove = installNativeBehavior(window);
});

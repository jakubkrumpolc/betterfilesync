import { expect, test } from "vitest";
import { modeLabel, modeSentence } from "./text";

test("mode sentences", () => {
  expect(modeSentence("mirror")).toBe("The right side becomes an exact copy of the left.");
  expect(modeSentence("update")).toBe(
    "New and newer files are copied to the right. Nothing is removed.",
  );
  expect(modeSentence("twoWay")).toBe("Changes on either side are copied to the other.");
});

test("mode labels", () => {
  expect(modeLabel("mirror")).toBe("Mirror");
  expect(modeLabel("twoWay")).toBe("Two-way");
  expect(modeLabel("update")).toBe("Update");
});

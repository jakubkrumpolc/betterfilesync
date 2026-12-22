import type { Mode } from "../bindings/Mode";

export function modeLabel(m: Mode): string {
  switch (m) {
    case "mirror":
      return "Mirror";
    case "twoWay":
      return "Two-way";
    case "update":
      return "Update";
  }
}

export function modeSentence(m: Mode): string {
  switch (m) {
    case "mirror":
      return "The right side becomes an exact copy of the left.";
    case "update":
      return "New and newer files are copied to the right. Nothing is removed.";
    case "twoWay":
      return "Changes on either side are copied to the other.";
  }
}

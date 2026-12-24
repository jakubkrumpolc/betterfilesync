/** One version of FileSync, in the words of someone who uses it. */
export type Release = {
  version: string;
  /** The day it was finished, as YYYY-MM-DD. */
  date: string;
  added: string[];
  fixed: string[];
};

/** Newest first. A test fails while the app's version has no entry here. */
export const RELEASES: Release[] = [
  {
    version: "0.2.0",
    date: "2026-12-24",
    added: [
      "See a transfer as it runs: time left, speed, size and files, with a graph of the speed.",
      "Follow each folder's progress, and the files being copied right now.",
      "The full log stays in the app after a transfer, with search and filters.",
      "The size to copy is shown in large text before you sync, with the space left on the other side.",
      "The list of all files is grouped into folders you can collapse, or leave out as a whole.",
      "Choose a light or dark theme in Settings, or let it follow Windows.",
      "The settings button is now a gear.",
      "This list of what's new.",
    ],
    fixed: [
      "Folders that can't be removed are no longer announced as removals.",
      "Files that are replaced by a folder are now counted.",
      "If your \"Always leave out\" names can't be read, FileSync now says so.",
    ],
  },
  {
    version: "0.1.0",
    date: "2026-12-24",
    added: [
      "The first version: compare two folders on your PC, external drives or a NAS, and sync them.",
      "Three ways to sync: Mirror, Two-way and Update.",
      "Leave folders out of one transfer, or always.",
      "Replaced and removed files are kept for 30 days, so you can get them back.",
      "Pause a transfer, or let it wait for a lost connection to return.",
    ],
    fixed: [],
  },
];

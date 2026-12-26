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
    version: "0.5.0",
    date: "2026-12-26",
    added: [
      "Choose what happens to old versions: keep them for 30 days as before, or overwrite, which needs less space and deletes replaced and removed files for good. A new pair of folders always starts with keeping them.",
      "Checking copies is now chosen for each transfer, on the start screen instead of in Settings.",
      "Compare again: each pair in Recent has a button that compares its folders at once, with the same choices as last time.",
      "Queue: add several transfers after comparing them, then run them one after another.",
      "Schedules: have two folders synced on chosen days at a set time. Old versions are always kept, and nothing runs if many files would be removed.",
      "Drives: see how full and how healthy each drive is, and test its speed.",
      "How long a transfer will take, before you start it, once you have used the same drives before. For new ones, switch on a speed test in Settings.",
      "Keep the screen on during a transfer. Switch it on in Settings.",
    ],
    fixed: [
      "A file that changed on the destination after you compared is left alone, and you are told. Before, it was replaced or removed.",
      "Old versions that are about to be deleted, because they are more than 30 days old, no longer count against the free space.",
      "What a transfer left behind when it broke off, such as in a power cut, no longer makes the next one say that there isn't enough space.",
    ],
  },
  {
    version: "0.4.0",
    date: "2026-12-25",
    added: [
      "FileSync is now called FastFileSync, and has a new icon. Your settings, Recent list and History come along by themselves. You can uninstall FileSync once this version has opened.",
      "Updates: FastFileSync tells you when there is a new version, and installs it when you say so. You can switch this off in Settings.",
    ],
    fixed: [],
  },
  {
    version: "0.3.0",
    date: "2026-12-25",
    added: [
      "History: look back at past transfers and their files, open the log or the old versions, or use the same folders again.",
      "Files moved or renamed on the left are moved on the right too, instead of being copied again. In Two-way this works in both directions. You can switch this off in Settings.",
      "Check copies after copying: reads each copy back and compares it with the original. Switch it on in Settings.",
      "Safely remove an external drive when the transfer is done.",
      "Faster: comparing large folders, and copying many small files.",
    ],
    fixed: [
      "A transfer that only made folders no longer says that nothing needed copying.",
      "If the Recent list can't be saved, FileSync now says so.",
    ],
  },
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

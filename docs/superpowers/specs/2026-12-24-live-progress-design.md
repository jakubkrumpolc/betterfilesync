# Live progress and the log in the app: design

Approved by the owner on 2026-12-24 ("History later, otherwise sounds good"). It extends sections 5.5 and 5.6 of `2026-12-15-filesync-design.md`.

## Why

The owner copies large sets between PCs, SSDs and a NAS, mostly glances at the app, and wants to see that a long transfer is moving, which folders are safely across and when it will finish. Afterwards the log should be readable in the app, not only as a text file.

## What it does

One view fills in live during the transfer and stays when it ends.

1. **Top, during the transfer:** heading with Pause and Cancel beside it, the overall bar with its percentage, then four numbers: size done of the total, files done of the total, speed with the average, time left with the time so far.
2. **Copying now:** up to four files (as many as are copied at once), each with its own bar and size.
3. **Speed:** a small graph of the whole transfer, with the speed at the pointer.
4. **Folders | Files** (Folders first):
   - *Folders:* each folder with something to do, in the compare screen's order, with a bar, size, file count and state (Waiting, count, Done, problems). Folders open to show subfolders; loose files get one row.
   - *Files:* the log. Files appear in the order they finish, with size and what happened: copied, replaced, removed, renamed, folder created, skipped and why, not copied. The list follows the newest entry while it is scrolled to the end. Search by name, and a "Problems" filter.
5. **When it ends:** the top becomes the summary: the existing one-line result, size copied, files, time taken, average speed. Problems come next, then Folders and Files, which now also lists what was never started after a cancel or a full disk ("Not done" filter). "Open log" still opens the text file.
6. **Time left** counts files as well as bytes.

## Rules

- Time so far, time taken and the average leave out pauses and lost connections.
- The lists stay smooth with hundreds of thousands of files. Watching must not slow the copying.
- Only the transfer just run. It is forgotten when a new compare finishes or the app closes.

## Not now

- History of earlier transfers (owner: later). The text logs are still saved.

## Approaches

- **Live state kept in the Rust side, the screen asks for the rows it shows (chosen).** The cost to the interface stays the same however many files there are.
- Send every finished file to the interface as an event: simple, but a million small files means a million messages and all of them held in the web view.
- Read the text log back after the run: gives the log but no live view, and ties the screen to the file's format.

## My calls

- One file counts as much work as 1 MB when working out time left. That is about what a small file costs on a NAS and on an SSD.
- A file that is skipped counts as handled, so the folder still finishes; its folder shows the problem.
- The log runs oldest to newest, so rows keep their place while one reads.

# FileSync: design

*Working name. FileSync is what the owner called it; the real name is still open.*

Date: 2026-12-15
Status: approved by the owner, 2026-12-15

Throughout this document, **(owner)** marks something the owner decided in conversation. **(my call)** marks a choice I made as the designer, which the owner can still change. Anything unmarked follows directly from one of those.

---

## 1. Intent and why

The owner uses **FreeFileSync** to move data between their **computers, external SSDs and a NAS** (owner). It does the job, but its interface is a dense, dated grid. They want an app that does the same job and looks and feels like a modern Windows 11 app (owner).

It is **Windows first, with a macOS version planned later** (owner). The Mac version is not part of this build, but nothing in v1 should make it hard to add.

How they use it, which shapes the whole design:

- They pick **different folders each time**, not the same routine jobs over and over (owner). The main screen is therefore "pick two folders and go", not a list of saved jobs.
- After comparing, they **mostly glance at the totals** and press Sync. **Sometimes they want to leave specific folders out** (owner).
- The devices come and go: SSDs get unplugged, the NAS sleeps, the other computer is off.

**Success:** the owner switches from FreeFileSync to this app for their real transfers. They find it nicer to use, and it never loses a file.

## 2. Goals, non-goals and anti-goals

### Goals (v1)

1. A main screen in the style of mockup **A, "Familiar"** (owner): From and To panels side by side, a Mirror / Two-way / Update switch, one Compare button, and a Recent list.
2. A compare screen that **leads with totals and anything risky**, with folders you can untick to leave out. The full file list is one click away (owner approved the mockup).
3. A simple progress screen and a summary when the sync finishes (owner approved the mockup).
4. Three sync modes: **Mirror, Two-way, Update**, with the same meanings the owner knows from FreeFileSync.
5. Works with **local drives, external USB drives and Windows network shares** (NAS, other PCs).
6. Strong safety rules (section 6). These are the most important part of the build.
7. Follows the Windows light/dark setting and accent color.
8. Built with **Tauri: a Rust engine and a web-technology interface** (owner, section 4).

### Non-goals (v1), each a candidate for later

- macOS build (planned later; the code must be ready for it, see 8.4)
- Saved jobs, scheduled syncs, real-time folder watching
- Cloud, FTP and SFTP destinations
- Several folder pairs in one run
- Comparing by file content (v1 compares by size and modification time)
- Detecting moved or renamed files (my call). In v1, a renamed folder is copied again under its new name, and the old copy goes to the restore folder. With "different folders each time" there is rarely stored state to detect moves from anyway.
- Waking a NAS that is fully powered off or asleep (Wake-on-LAN). A NAS whose disks are only spun down still works (5.1).
- Copying files that are locked by another program (shadow copies)
- Copying NTFS permissions
- Finding network devices automatically (the user types or browses to `\\NAS\share` once, and Recent remembers it)
- Changing the action for individual files, apart from leaving files out and resolving conflicts (6.6)
- Auto-update, code signing, store distribution
- Languages other than English

### Anti-goals: things that would make it a failure even if it works

- **Losing data.** Every file that exists before a sync must exist afterwards: either in place, or in the restore folder (6.2).
- **Deleting anything the user wasn't shown first.**
- **Looking like FreeFileSync:** dense twin grids, toolbars full of icons.
- **Feeling like a web page in a window:** browser context menus, selectable interface text, the wrong fonts, scroll bounce, a frozen interface during long scans.

## 3. Constraints

- **Windows 11** is the main target. Windows 10 (22H2) should work, with a plain background where Mica isn't available (my call).
- **Network shares** are reached through Windows' own connection. If Windows can't open a share (it needs a login, or the NAS is asleep), the app says so in plain words and suggests opening it in File Explorer once. v1 does not handle share passwords itself (my call).
- The **destination file systems** vary: NTFS, exFAT (common on external SSDs; it stores times only to 2 seconds) and SMB shares served by a NAS. Windows paths are case-insensitive. Paths can be longer than 260 characters.
- The app must **never block the interface**. Scanning and copying run in the background.

## 4. Approaches considered

| Approach | Trade-offs | Verdict |
|---|---|---|
| **WinUI 3 + C#** (native Windows) | The Windows 11 look comes built in, and C# has excellent access to Windows file features. But it's Windows-only: a Mac version would need a new interface. | First recommendation. Dropped when the owner said a Mac version is planned. |
| **Tauri: Rust engine + HTML/CSS/TypeScript interface** | One app for Windows and Mac. The interface can match the approved HTML mockups almost exactly, the installer is small, and Rust suits a file engine that must not lose data. Downsides: the native feel has to be recreated by hand, and the project uses two languages. | **Chosen (owner).** |
| **Avalonia + C#** | One language and one app for both platforms, with a Windows 11-like theme. Matching mockup A takes more styling work, and on the Mac it would look like a Windows app without a separate theme. | Not chosen. |
| **Shared engine + a separate native interface per platform** (WinUI 3 now, SwiftUI later) | The best look on both systems, but the Mac interface is built from scratch and the two drift apart over time. | Not chosen: twice the interface work. |
| Reworking FreeFileSync's own code | Its engine is proven. But it's a large C++ codebase tied to an interface toolkit that can't do the Windows 11 look, and its GPL license would make the app open source. | Ruled out. |
| Electron | A large download for a small utility. | Ruled out. |

## 5. What the user sees

Mockups (HTML and PNG) are in `docs/superpowers/specs/mockups/`:
- `main-screen-options.*`: option **A** is the one chosen. B and C are there for reference only.
- `compare-and-progress.*`: the compare screen and the progress screen, as approved.

The mockups set the look: type sizes, spacing, colors, corner radii and wording. The real app should match them closely in light mode. Dark mode uses the Windows 11 dark equivalents of the same colors (my call; no dark mockup was made).

Everything happens in **one window** that changes between views: Start → Compare → Syncing → Done (my call).

### 5.1 Start (main) screen

- **Title:** "New transfer".
- **From and To panels**, side by side. Each shows:
  - **Device icon.** Kinds: this PC's internal drive, external/USB drive, network location. One generic network icon covers every share, because a NAS can't be told apart from a PC's share reliably (my call).
  - **Device name.** The volume label for drives, such as "Samsung T7". The system drive is shown as "This PC". A network share shows its server name, such as "HOMENAS".
  - **Folder path,** with a thin bar showing **free space** ("412 GB free of 1 TB").
  - **Change folder** (5.2).
  - **Not reachable state:** if the drive is unplugged or the share can't be opened, the panel says so ("Samsung T7 isn't connected", "Can't reach HOMENAS"). Compare stays disabled until both sides are reachable. (My call.)
    - **Drives** are re-checked as soon as Windows reports a drive being plugged in or removed.
    - **Network shares** are checked only at these moments: when a folder is chosen or loaded from Recent, when the window comes back into focus, when the user clicks "Check again", and right before Compare. There is **no background polling**, because checking a share every few seconds would stop the NAS's disks from ever going to sleep.
    - **A NAS with sleeping disks** can take up to about a minute to answer. While waiting, the panel shows "Waking HOMENAS…" rather than failing quickly.
- **Swap button** between the panels.
- **Mode switch:** Mirror / Two-way / Update. Below it, one plain sentence that changes with the mode:
  - Mirror: "The right side becomes an exact copy of the left."
  - Update: "New and newer files are copied to the right. Nothing is removed."
  - Two-way: "Changes on either side are copied to the other."
- **Compare** is the only main button (owner). Nothing copies without going through the compare screen.
- **Recent:** the last 10 pairs (my call). Each entry stores both folders, the mode and that pair's left-out folders. Clicking one fills in the panels and **never starts a sync** (my call). Each entry has a remove control. Pairs are matched by device identity (6.8), so a Recent entry still works when the SSD has a different drive letter.
- **Drag and drop:** dropping a folder from File Explorer onto a panel sets that side (my call).
- **Settings,** a small gear: the "Always leave out" list, which you can view and edit. Nothing else in v1 (my call).

### 5.2 Choosing a folder (my call, offered to the owner without objection)

"Change folder" first shows the **available devices as tiles**, borrowing from mockup B. Each tile shows the icon, name, free space and status:
- internal drives
- external drives
- network locations: mapped network drives, plus shares used before

Two more tiles: **"Type a network path…"** for `\\server\share`, and **"Browse…"**.

Picking a device opens the **standard Windows folder picker** at that device's root. The device tiles are the only custom part; the folder browsing itself is Windows'.

### 5.3 Compare screen

Matches `compare-and-progress`. From top to bottom:

1. **Header:** back arrow, From device and path → To device and path, and a mode label.
2. **Totals,** four tiles: new files to copy, changed files to replace, files to remove, and files already the same. In Two-way mode a fifth tile counts conflicts. In Two-way mode the copy and change counts cover both directions, and the tile label says so ("to copy across").
3. **Warning box** (amber), shown only when something risky will happen. One sentence per kind of risk:
   - files that will be **removed** ("6 files will be removed from HOMENAS because they're no longer on Samsung T7. You can restore them for 30 days.")
   - files that will be **replaced even though the destination copy is newer** (Mirror only; my call, because this is a common way to lose work)
   - **conflicts** in Two-way (6.6)

   The box names the first few files and ends "and N more". Its **Review** button opens the full file list, filtered to those files.

   **Information line** (Update mode only, not amber): "8 files deleted on HOMENAS since last time won't be copied again." Its Review button opens the list of those files, unticked. Tick any to copy them after all (6.1).
4. **Folders:** the top-level folders of the pair, with a checkbox, a short description ("1,102 new, 12 changed, 2 to remove"), a size bar and the amount of data to transfer. Folders expand to show subfolders, which have checkboxes too. Loose files at the top level are grouped in one "Loose files" row.
   - **Unticking** leaves that folder out of this sync. The untick is remembered with this pair in Recent (my call).
   - **Always leave out** (shown on an unticked row) adds the folder *name* to a global list. That name is then skipped in every transfer, which suits names like `node_modules` (my call).
   - Folders with no changes are hidden by default. A "Show unchanged" toggle reveals them (my call).
5. **Show all files** opens the full file list (5.4).
6. **Bottom bar:** "Will copy 18.3 GB to HOMENAS, which has 2.1 TB free." If it won't fit, the bar says so and Sync is disabled. Buttons: **Compare again**, **Sync**.

### 5.4 Full file list

- **One row per file or folder:** checkbox, name, folder path, the action in words with an icon ("Copy to HOMENAS", "Replace on HOMENAS", "Remove from HOMENAS", "Conflict", "Left alone"), size, and the modified time on each side.
- **Filters** by action, plus a name search. Files already the same are hidden by default.
- **Checkboxes** work the same way as the folder rows (untick to leave out).
- **Conflicts** have a small menu for choosing the resolution (6.6).
- It must stay smooth with **100,000+ rows**, so a virtualized list is needed.

### 5.5 Syncing

Extended by `2026-12-24-live-progress-design.md`: numbers, folders, the log and the speed graph, during the sync and on Done.

- The heading names what's happening ("Copying to HOMENAS"; for Two-way, "Syncing Samsung T7 and HOMENAS").
- One progress bar, then:
  - amount done of the total
  - current speed
  - time left
  - the file being copied now
- **Pause** and **Cancel.** Cancel stops after the current file, removes any half-written temporary file and goes to the Done screen with what was completed.
- The **Windows taskbar button** shows progress (my call).
- **The PC is kept awake** while a sync runs (my call).
- **Lost connection:** if the destination or source disappears mid-sync (network drop, unplugged SSD), the sync **pauses itself**. It shows "Lost connection to HOMENAS. Waiting for it to come back…" and retries automatically, with Retry and Cancel buttons. When the device returns, it continues where it stopped (6.5).

### 5.6 Done

- A one-line result, such as "Done. 1,185 files copied, 6 removed (restorable for 30 days)."
- Problems in plain words ("3 files were skipped because another program is using them"), with the file names.
- **Buttons:** Open log, Open restore folder (when something was removed or replaced), and New transfer (back to Start, with the same pair still filled in).
- A Windows notification if the window isn't in focus when the sync ends (my call).

### 5.7 Look and feel

- **Type:** Segoe UI Variable (Text and Display), the Windows 11 system font. Icons come from Segoe Fluent Icons or matching line icons.
- **Window:** Windows 11 **Mica** background, rounded corners and the standard caption buttons. On Windows 10, a plain background (my call).
- **Colors:** the mockup palette, with the accent color taken from the user's Windows accent setting. Light/dark follows Windows.
- **Native behavior:**
  - no browser right-click menu (only the app's own menus, where useful)
  - interface text can't be selected; paths can be copied
  - no scroll bounce
  - visible keyboard focus and full keyboard use
  - respects "reduce animations"
- Motion stays minimal: view changes and the progress bar only.
- Wording follows the mockups: plain verbs, sentence case, and the same name for an action everywhere ("Sync" button → "Syncing" → "Done").

## 6. How syncing behaves (the engine)

### 6.1 Modes

"Left" is the From panel and "right" is the To panel. A file **differs** when the two copies' sizes differ or their modification times are more than 2 seconds apart (the 2 seconds covers exFAT; my call).

| | Only on left | Only on right | Differs, left newer | Differs, right newer |
|---|---|---|---|---|
| **Mirror** | copy → right | remove from right | replace on right | replace on right, **flagged in the warning box** |
| **Update** | copy → right, **unless it was deleted on the right since the last Update of this pair** | left alone | replace on right | left alone, shown as "Newer on HOMENAS" |
| **Two-way** | see 6.6 | see 6.6 | see 6.6 | see 6.6 |

- The **left side is never modified** in Mirror or Update.
- **Empty folders** are created and removed in the same way as files.
- **Update doesn't bring back files you deleted on the destination.** This matches what Update means in FreeFileSync today. Its manual says files deleted on the backup "will not be copied again", for example photos you removed because you didn't want them. To do this, Update stores the same per-pair state as Two-way (6.6). The first Update of a pair, or one whose stored state is lost, copies everything that's missing. Files skipped this way appear in the compare screen's information line, and can be ticked to copy anyway (5.3).
- **File names that differ only in Unicode form are the same file** (my call). For example, an accented name written by a Mac and the same name written by Windows.

### 6.2 Removed and replaced files are always recoverable

- Before a file on the destination is **removed or overwritten**, its old version is **moved into a restore folder**. It is never deleted outright (owner approved the "restore for 30 days" wording).
- **One rule everywhere (my call):** v1 uses its own restore folder on every kind of destination, local disk included, rather than the Recycle Bin. Network shares have no Recycle Bin, Windows may empty it at any time, and the Mac has a different system. One rule keeps the "restorable for 30 days" promise true everywhere.
  - Location: a hidden folder `.filesync-restore` inside the destination folder, with a subfolder per run, `<date-time>\<original relative path>`.
  - **Two-way:** each side gets its own restore folder.
  - **Retention:** run folders older than 30 days are deleted at the start of the next sync into that folder. Nothing runs in the background.
  - The restore folder is **always excluded** from comparisons.
- **Moving within the same volume is a rename.** It's instant and needs no extra space.

### 6.3 Guard rails before Sync

- **Mirror from an empty source is blocked**, if the source exists but contains nothing while the destination has files. The message explains why: it's the classic "pointed at the wrong folder" disaster.
- **Confirmation for large removals** (my call): if a sync would remove more than **1,000 files** or more than **25%** of the files in the destination, Sync asks for an explicit confirmation that names the count.
- **Not enough space:** Sync is disabled when the bytes to write exceed the destination's free space.
- **Source and destination overlap** (same folder, or one inside the other): blocked with an explanation.

### 6.4 Copying safely

- Each file is written to a **temporary name** next to its target first. Only once the copy is complete is the old version moved to the restore folder and the temporary file renamed into place. A crash or dropped connection therefore never leaves a half-written file under the real name.
- The **modification time is copied**, because comparisons depend on it, along with the read-only and hidden attributes.
- **After each copy**, the destination's size and time are checked against the source.
- **Before acting on each file,** the engine checks that the source still matches what the comparison saw. If it changed in the meantime, that file is skipped and reported, not copied blindly.
- **Locked or inaccessible files** are skipped and reported. One bad file never stops the whole sync.
- **Symlinks and junctions are not followed.** They're listed as skipped (my call).
- **Several at once:** up to 32 small files, and 4 of 1 MB or more. Folders are made before the files that go into them, and removed after them.
- **Long paths** (over 260 characters) and Unicode names work.
- **Case-only renames** (`Photo.JPG` → `photo.jpg`) are applied as renames, not as remove-and-copy.

### 6.5 Interruptions and resuming

- The engine runs a **plan**: the list of operations produced by the comparison.
- **If the connection drops:** the engine pauses, retries, and on resume continues from the first unfinished operation.
- **After a cancel or crash:** a new Compare simply sees the current state. Thanks to 6.4, files are either the old version or the complete new one, never half-written.
- **Leftover temporary files** from an interrupted run are cleaned up on the next sync into that folder.

### 6.6 Two-way sync

- **Remembering state:** after each successful Two-way or Update sync, the app stores what each file looked like on both sides (path, size, modification time). After a cancelled or failed run, it stores state only for the files that were actually completed. This lives in the app's own data folder, keyed by the identities of the two folders (my call: this keeps the synced folders clean). Comparing against it shows, for each side, whether a file is new, changed, removed or unchanged since last time.
- **Changed on one side only:** the change is copied to the other side. That includes removals: the removed file goes into the other side's restore folder.
- **Changed on both sides, ending up different:** a **conflict**.
  - Conflicts are **left alone by default** and listed in the warning box.
  - In Review, each conflict can be set to "Keep this side's", "Keep the other side's" or "Keep both". Keep both renames one copy to `name (from HOMENAS).ext`. (My call.)
  - Whichever version loses is overwritten, and goes to the restore folder first.
- **First Two-way sync of a pair** (no stored state): files on only one side are copied across, **nothing is removed**, and files on both sides that differ become conflicts (my call; this is the safe default).
- **If the stored state is lost** (reinstall, new computer): behave like a first sync.

### 6.7 Excluded by default

Always skipped, plus the user's "Always leave out" names (my call):
- **Windows:** `$RECYCLE.BIN`, `System Volume Information`, `Thumbs.db`
- **This app's own files:** `.filesync-restore` and its temporary files
- **Leftovers from FreeFileSync:** `*.ffs_db`, `*.ffs_tmp`, `*.ffs_lock`
- **NAS system folders:**
  - Synology: `@eaDir`, `#recycle`, `#snapshot`
  - QNAP: `@Recycle`, `.@__thumb`
- **Mac metadata:** `.DS_Store`, `._*`

These are on by default, so whichever NAS the owner has, its own folders don't show up as files to copy or remove.

### 6.8 Recognizing devices

- **Drives** are identified by their **volume identity** (volume serial/GUID), not their drive letter. A folder is stored as *volume identity + path within the volume* and turned back into the current drive letter when used.
- **Mapped network drives** (`Z:`) are turned into their `\\server\share` path.
- **Network folders** are identified by that UNC path.
- This drives three things: Recent, the "not connected" state and the stored per-pair state (Update and Two-way).

## 7. Performance

- **The interface never freezes.** Scanning, comparing and copying run off the UI thread. Progress updates reach the interface at a steady, throttled rate.
- **Scanning** about 100,000 files on a local SSD should take seconds, not minutes. Large network trees are slower but show live progress ("Scanning HOMENAS… 41,200 files").
- **Network copies run several files in parallel** to keep throughput near the link speed for small files. Large files should come close to the network's limit (about 110 MB/s on gigabit).
- **Memory** stays reasonable for trees of a million files.

## 8. How it's built

### 8.1 Structure

- **`engine`:** a Rust library with no Tauri or interface code. It covers scanning, comparing, planning, executing, the restore folder, per-pair state (Update and Two-way) and device identity.
  - Everything platform-specific sits behind a small platform layer: volume identity, free space, mapped-drive lookup, keep-awake, file attributes. A Mac implementation can be added later without touching the rest.
- **The Tauri app:** a thin layer that exposes engine operations as commands to the interface and streams progress events back.
- **The interface:** TypeScript with **React and Vite** (my call; any equivalent is fine). The styling is hand-written to match the mockups, with design tokens for color, type and spacing, so a Mac theme can be added later by swapping tokens.

### 8.2 Testing: the engine is where the risk is

- **Unit tests** for every row of the table in 6.1, for every Two-way case in 6.6, and for Update not bringing back deleted files (with and without stored state).
- **End-to-end tests against real temporary folders.** For every mode, check these invariants:
  - After Mirror, the right side equals the left side, minus anything left out.
  - The left side is never modified (Mirror/Update).
  - **No data is lost:** every file version that existed before the sync exists afterwards, in place or in a restore folder.
- **Fault injection:** fail the sync at every operation in turn, as a simulated network drop or disk full. Then check that no file is half-written under its real name, and that running Compare and Sync again ends in the correct state.
- **Edge cases:**
  - exFAT 2-second times
  - case-only renames
  - long paths and Unicode names
  - read-only, hidden and locked files
  - symlinks and junctions
  - an empty source
  - source and destination overlapping
  - not enough space
- Before it is used on the owner's real data, a manual pass on the owner's own USB SSD and NAS share. The build plan should say which one to use; the owner hasn't named the NAS model yet.

### 8.3 Packaging

A Windows installer (MSI or NSIS, from Tauri's bundler) for the owner to install. No signing or auto-update in v1.

### 8.4 Keeping the Mac version possible

- No Windows-only code outside the engine's platform layer and a small Windows-styling module in the interface.
- Windows-specific wording (such as "Recycle Bin") stays out of shared text.

## 9. Left to the builder

- Which Rust crates to use: directory walking, copying with progress, Windows API access, window effects.
- How many files to copy in parallel, and when.
- The storage format for Recent, settings and Two-way state (JSON or SQLite), and the log format.
- The exact dark-mode palette, derived from Windows 11's dark colors.
- How Mica and the title bar are done in Tauri, as long as the result matches mockup A.
- Error message wording, following the tone in 5.7.
- Project layout and build tooling.

## 10. Still open (not blocking v1)

- The app's real name and icon.
- When to start the Mac version.

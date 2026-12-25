// Makes the icon files in crates/app/icons from the three drawings there:
// source.svg, source-small.svg (wider gaps, for 32 px and below) and
// source-macos.svg (on the tile that Mac apps share).
//
// node scripts/icons.mjs
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const icons = fileURLToPath(new URL("../crates/app/icons/", import.meta.url));
const cli = fileURLToPath(new URL("../node_modules/@tauri-apps/cli/tauri.js", import.meta.url));
const work = mkdtempSync(join(tmpdir(), "fastfilesync-icons-"));

/** Every icon file `tauri icon` makes from one drawing. */
function draw(name) {
  const out = join(work, name);
  execFileSync(process.execPath, [cli, "icon", join(icons, `${name}.svg`), "-o", out]);
  return out;
}

/** The images in an .ico file; a width of 0 means 256. */
function images(file) {
  const ico = readFileSync(file);
  return Array.from({ length: ico.readUInt16LE(4) }, (_, i) => {
    const entry = Buffer.from(ico.subarray(6 + i * 16, 22 + i * 16));
    const at = entry.readUInt32LE(12);
    return { width: entry[0] || 256, entry, data: ico.subarray(at, at + entry.readUInt32LE(8)) };
  });
}

function writeIco(file, list) {
  const head = Buffer.alloc(6);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(list.length, 4);
  let at = 6 + 16 * list.length;
  for (const { entry, data } of list) {
    entry.writeUInt32LE(at, 12);
    at += data.length;
  }
  writeFileSync(file, Buffer.concat([head, ...list.map((i) => i.entry), ...list.map((i) => i.data)]));
}

try {
  const [large, small, mac] = ["source", "source-small", "source-macos"].map(draw);
  const list = [
    ...images(join(small, "icon.ico")).filter((i) => i.width <= 32),
    ...images(join(large, "icon.ico")).filter((i) => i.width > 32),
  ];
  writeIco(join(icons, "icon.ico"), list);
  copyFileSync(join(small, "32x32.png"), join(icons, "32x32.png"));
  for (const name of ["128x128.png", "128x128@2x.png", "icon.png"]) {
    copyFileSync(join(large, name), join(icons, name));
  }
  copyFileSync(join(mac, "icon.icns"), join(icons, "icon.icns"));
  console.log(`icon.ico: ${list.map((i) => i.width).join(", ")} px`);
} finally {
  rmSync(work, { recursive: true, force: true });
}

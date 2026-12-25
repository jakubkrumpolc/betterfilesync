// Builds a release that installed copies can update to.
//
// npm run release              builds and signs it
// npm run release -- --publish puts what was built on GitHub
//
// The signing key is %USERPROFILE%\.tauri\fastfilesync.key. It never goes into
// the repository. Without it, installed copies can't be updated any more.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { RELEASES } from "../ui/lib/releases.ts";

const root = fileURLToPath(new URL("..", import.meta.url));
const config = JSON.parse(readFileSync(join(root, "crates/app/tauri.conf.json"), "utf8"));
const { version, productName } = config;
const repo = new URL(config.plugins.updater.endpoints[0]).pathname.split("/").slice(1, 3).join("/");
const tag = `v${version}`;
const installer = `${productName}_${version}_x64-setup.exe`;
const out = join(root, "target/release/release", tag);
const manifest = join(out, "latest.json");

const run = (command, args, options = {}) =>
  execFileSync(command, args, { cwd: root, stdio: "inherit", ...options });
const read = (command, args) =>
  execFileSync(command, args, { cwd: root, encoding: "utf8" }).trim();
const commit = () => read("git", ["rev-parse", "HEAD"]);
const clean = () => read("git", ["status", "--porcelain"]) === "";

function stop(why) {
  console.error(why);
  process.exit(1);
}

const release = RELEASES[0];
if (release.version !== version) stop(`ui/lib/releases.ts has no entry for ${version}.`);
if (!clean()) stop("There are changes that aren't committed.");

function build() {
  const key = join(homedir(), ".tauri", "fastfilesync.key");
  if (!existsSync(key)) stop(`The signing key is missing: ${key}`);
  const from = commit();
  const cli = join(root, "node_modules/@tauri-apps/cli/tauri.js");
  run(process.execPath, [cli, "build"], {
    env: {
      ...process.env,
      TAURI_SIGNING_PRIVATE_KEY: readFileSync(key, "utf8"),
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "",
    },
  });
  if (commit() !== from || !clean()) stop("The code changed during the build. Build it again.");
  const built = join(root, "target/release/bundle/nsis", installer);
  const signature = readFileSync(`${built}.sig`, "utf8").trim();
  const signed = Buffer.from(signature, "base64").toString().split(/\s+/);
  if (!signed.includes(`version:${version}`)) stop(`The signature isn't for ${version}.`);
  mkdirSync(out, { recursive: true });
  copyFileSync(built, join(out, installer));
  const latest = {
    version,
    notes: [...release.added, ...release.fixed].join("\n"),
    pub_date: new Date().toISOString(),
    platforms: {
      "windows-x86_64": {
        url: `https://github.com/${repo}/releases/download/${tag}/${installer}`,
        signature,
      },
    },
  };
  writeFileSync(manifest, `${JSON.stringify(latest, null, 2)}\n`);
  writeFileSync(join(out, "commit"), from);
  const sha = createHash("sha256").update(readFileSync(built)).digest("hex");
  console.log(`\n${join(out, installer)}\nSHA-256 ${sha}\nNothing is published yet.`);
}

function publish() {
  if (!existsSync(manifest)) stop(`Build ${version} first: npm run release`);
  if (readFileSync(join(out, "commit"), "utf8") !== commit()) {
    stop("The code changed since this was built. Build it again: npm run release");
  }
  run("git", ["fetch", "origin", "main"]);
  if (read("git", ["rev-parse", "origin/main"]) !== commit()) {
    stop("Only what is on main, and pushed, can be published.");
  }
  const list = (items) => items.map((text) => `- ${text}`).join("\n");
  const fixed = release.fixed.length > 0 ? `\n\n**Fixed**\n\n${list(release.fixed)}` : "";
  const files = [join(out, installer), manifest];
  const notes = `${list(release.added)}${fixed}`;
  // gh uploads to a draft first, and refuses a version that is already out.
  run("gh", ["release", "create", tag, ...files, "--repo", repo, "--target", commit(),
    "--title", `${productName} ${version}`, "--notes", notes, "--latest"]);
}

if (process.argv.includes("--publish")) publish();
else build();

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const pkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8")) as {
  scripts: Record<string, string>;
  version: string;
};
const readerConf = JSON.parse(
  readFileSync(join(root, "src-tauri", "tauri.reader.conf.json"), "utf8"),
) as {
  productName: string;
  identifier: string;
  version: string;
  bundle?: { macOS?: { infoPlist?: string } };
};
const defaultConf = JSON.parse(
  readFileSync(join(root, "src-tauri", "tauri.conf.json"), "utf8"),
) as { productName: string; identifier: string; version: string };

const readerBuild = pkg.scripts["tauri:reader"];
const buildReader = pkg.scripts["build:reader"];
const defaultTauri = pkg.scripts.tauri;

assert.equal(typeof readerBuild, "string");
assert.equal(typeof buildReader, "string");
assert.match(readerBuild, /\btauri build\b/);
assert.match(
  readerBuild,
  /--config src-tauri\/tauri\.reader\.conf\.json -- --features reader$/,
);
assert.equal(buildReader, "bun run tauri:reader");
assert.equal(defaultTauri, "tauri");
assert.doesNotMatch(defaultTauri, /reader/);
assert.doesNotMatch(pkg.scripts.build, /reader/);

assert.equal(readerConf.productName, "Handy Reader");
assert.equal(readerConf.bundle?.macOS?.infoPlist, "Info.reader.plist");
assert.equal(readerConf.identifier, "com.handy.reader");
assert.equal(readerConf.version, "0.10.3-reader.0.2");
assert.equal(defaultConf.productName, "Handy");
assert.equal(defaultConf.identifier, "com.pais.handy");
assert.equal(defaultConf.version, "0.10.3");
assert.equal(pkg.version, "0.10.3");

console.log("readerBuild: all assertions passed");

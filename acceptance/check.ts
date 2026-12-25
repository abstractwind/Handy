// Static checks for the offline acceptance page. Run with:
//   bun acceptance/check.ts
import { $ } from "bun";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dir, "..");
const pagePath = join(import.meta.dir, "offline.html");
const readmePath = join(import.meta.dir, "README.md");
const baseline = "cbde284ecdd9c157a9fea81ee7459b4967f9d840";

const page = readFileSync(pagePath, "utf8");
const readme = readFileSync(readmePath, "utf8");

let passed = 0;

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
  passed += 1;
}

const sampleLines = [
  "【合成前缀】Handy验收甲",
  "中间段：SELECT-ME Bravo 🎯",
  "【合成后缀】Hello offline",
  "English line: paste-target",
];

assert(page.includes("<!doctype html>"), "page is missing doctype");
assert(page.includes('lang="zh-CN"'), "page is missing zh-CN lang");
assert(!/<script[\s>]/i.test(page), "page must not include script");
assert(!/\son[a-z]+\s*=/i.test(page), "page must not include inline handlers");
assert(
  !/navigator\.clipboard|clipboardData|execCommand\s*\(\s*['"]copy/i.test(page),
  "page must not touch the clipboard",
);
assert(
  !/fetch\s*\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon/i.test(page),
  "page must not make network requests",
);
assert(
  !/https?:\/\//i.test(page),
  "page must not reference remote http(s) URLs",
);
assert(
  !/localStorage|sessionStorage|indexedDB|document\.cookie/i.test(page),
  "page must not persist or collect stored input",
);
assert(
  !/\.value\b|textContent|innerText|addEventListener/i.test(page),
  "page must not read or collect field contents",
);
assert(
  page.includes('http-equiv="Content-Security-Policy"'),
  "page is missing CSP",
);
assert(page.includes("script-src 'none'"), "CSP must disable script");
assert(page.includes("connect-src 'none'"), "CSP must disable connections");
assert(page.includes('id="synthetic-sample"'), "page is missing sample block");
assert(page.includes('id="edit-target"'), "page is missing editable field");
assert(page.includes("<textarea"), "page is missing textarea");

for (const line of sampleLines) {
  assert(page.includes(line), `page is missing sample line: ${line}`);
}

assert(page.includes("🎯"), "page is missing emoji");
assert(page.includes("Hello offline"), "page is missing English");
assert(page.includes("Handy验收甲"), "page is missing Chinese");
assert(
  /【合成前缀】Handy验收甲\n中间段：SELECT-ME Bravo 🎯\n【合成后缀】Hello offline\nEnglish line: paste-target/.test(
    page,
  ),
  "page sample must keep the required newlines",
);

assert(readme.includes(baseline), "README must record the baseline SHA");
assert(
  readme.includes("artifacts/handy-1.png"),
  "README must name screenshot 1",
);
assert(
  readme.includes("artifacts/handy-2.png"),
  "README must name screenshot 2",
);
assert(
  readme.includes("artifacts/handy-3.png"),
  "README must name screenshot 3",
);
assert(readme.includes("macOS 辅助功能"), "README must separate AX evidence");
assert(
  readme.includes("Handy 产品端到端"),
  "README must separate product E2E as untested",
);
assert(readme.includes("不申请权限"), "README must forbid permission requests");
assert(
  !readme.includes("--offline"),
  "README must not use the nonexistent --offline switch",
);
assert(
  readme.includes("--host-resolver-rules"),
  "README must use a real host-resolver offline switch",
);
assert(
  readme.includes("--disable-background-networking"),
  "README must disable background networking",
);
assert(
  readme.includes("复制来源：页面上方只读样本块"),
  "README must name the copy source",
);
assert(
  readme.includes("不要另编替换文本"),
  "README must forbid a second unspecified paste payload",
);
assert(
  readme.includes("预期为 1"),
  "README must state the expected paste count",
);
assert(
  /【合成前缀】Handy验收甲\n【合成前缀】Handy验收甲\n中间段：SELECT-ME Bravo 🎯\n【合成后缀】Hello offline\nEnglish line: paste-target\n【合成后缀】Hello offline\nEnglish line: paste-target/.test(
    readme,
  ),
  "README must show the expected text after one paste",
);

const acceptanceFiles = readdirSync(import.meta.dir);
for (const name of acceptanceFiles) {
  const full = join(import.meta.dir, name);
  assert(
    statSync(full).isFile(),
    `unexpected directory in acceptance/: ${name}`,
  );
}

const changed = (
  await $`git diff --name-only ${baseline} -- src src-tauri index.html src/overlay`
    .cwd(root)
    .text()
)
  .split("\n")
  .map((line) => line.trim())
  .filter(Boolean);

assert(
  changed.length === 0,
  `product paths changed relative to baseline: ${changed.join(", ")}`,
);

const untrackedProduct = (
  await $`git ls-files --others --exclude-standard -- src src-tauri`
    .cwd(root)
    .text()
)
  .split("\n")
  .map((line) => line.trim())
  .filter(Boolean);

assert(
  untrackedProduct.length === 0,
  `untracked product files: ${untrackedProduct.join(", ")}`,
);

console.log(`acceptance: ${passed} assertions passed`);

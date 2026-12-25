// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/utils/dateFormat.test.ts
import assert from "node:assert/strict";
import { formatDateTime } from "./dateFormat";

const unixSeconds = (date: Date): string =>
  String(Math.floor(date.getTime() / 1000));

const sameMinuteA = new Date(2026, 11, 25, 11, 16, 5);
const sameMinuteB = new Date(2026, 11, 25, 11, 16, 47);
const beforeMidnight = new Date(2026, 11, 25, 23, 59, 58);
const afterMidnight = new Date(2026, 11, 26, 0, 0, 3);

const locales = ["zh", "zh-TW", "en"] as const;

for (const locale of locales) {
  const formattedA = formatDateTime(unixSeconds(sameMinuteA), locale);
  const formattedB = formatDateTime(unixSeconds(sameMinuteB), locale);
  assert.notEqual(
    formattedA,
    formattedB,
    `${locale}: same-minute records must differ by seconds`,
  );
  assert.match(
    formattedA,
    /16[:.]05|16:05/,
    `${locale}: expected seconds in ${formattedA}`,
  );
  assert.match(
    formattedB,
    /16[:.]47|16:47/,
    `${locale}: expected seconds in ${formattedB}`,
  );

  const expectedA = new Intl.DateTimeFormat(locale, {
    year: "numeric",
    month: "long",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).format(sameMinuteA);
  assert.equal(formattedA, expectedA);

  const late = formatDateTime(unixSeconds(beforeMidnight), locale);
  const early = formatDateTime(unixSeconds(afterMidnight), locale);
  const lateDate = new Intl.DateTimeFormat(locale, {
    year: "numeric",
    month: "long",
    day: "numeric",
  }).format(beforeMidnight);
  const earlyDate = new Intl.DateTimeFormat(locale, {
    year: "numeric",
    month: "long",
    day: "numeric",
  }).format(afterMidnight);
  assert.ok(
    late.startsWith(lateDate) || late.includes(lateDate),
    `${locale}: ${late} should keep local date ${lateDate}`,
  );
  assert.ok(
    early.startsWith(earlyDate) || early.includes(earlyDate),
    `${locale}: ${early} should keep local date ${earlyDate}`,
  );
  assert.notEqual(lateDate, earlyDate);
}

assert.equal(formatDateTime("not-a-timestamp", "en"), "not-a-timestamp");

console.log("dateFormat: all assertions passed");

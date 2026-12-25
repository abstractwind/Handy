import assert from "node:assert/strict";
import {
  nextLanguageTypeaheadIndex,
  nextTypeaheadQuery,
} from "./appLanguageTypeahead";

const names = [
  "English",
  "简体中文",
  "繁體中文",
  "Español",
  "Français",
  "Deutsch",
  "Svenska",
];

// Single letter from English still lands on the first matching native name.
assert.equal(nextLanguageTypeaheadIndex(names, 0, "e"), 3);
assert.equal(nextLanguageTypeaheadIndex(names, 0, "s"), 6);

// Rapid "es" must keep Español, not jump to Svenska.
const afterE = nextLanguageTypeaheadIndex(
  names,
  0,
  nextTypeaheadQuery("", "e", 0),
);
assert.equal(afterE, 3);
const queryEs = nextTypeaheadQuery("e", "s", 40);
assert.equal(queryEs, "es");
assert.equal(nextLanguageTypeaheadIndex(names, afterE, queryEs), 3);

// Repeating the same letter still cycles.
assert.equal(nextTypeaheadQuery("e", "e", 40), "e");
assert.equal(nextLanguageTypeaheadIndex(names, 3, "e"), 0);

// After the pause, "s" is a new single-letter query.
assert.equal(nextTypeaheadQuery("e", "s", 801), "s");
assert.equal(nextLanguageTypeaheadIndex(names, 3, "s"), 6);

console.log("appLanguageTypeahead: all assertions passed");

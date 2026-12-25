import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { KeyboardEvent } from "react";
import { languageSearchKeys } from "./LanguagePicker";
import {
  clampLanguageHighlight,
  moveLanguageHighlight,
} from "./languagePickerNav";

const keyEvent = (
  key: string,
  extras: { isComposing?: boolean; keyCode?: number } = {},
): KeyboardEvent<HTMLInputElement> => {
  let prevented = false;
  return {
    key,
    nativeEvent: {
      isComposing: extras.isComposing ?? false,
      keyCode: extras.keyCode ?? 0,
    },
    preventDefault() {
      prevented = true;
    },
    get defaultPrevented() {
      return prevented;
    },
  } as KeyboardEvent<HTMLInputElement> & { defaultPrevented: boolean };
};

assert.equal(moveLanguageHighlight(0, 1, 4), 1);
assert.equal(moveLanguageHighlight(1, 1, 4), 2);
assert.equal(moveLanguageHighlight(2, -1, 4), 1);
assert.equal(moveLanguageHighlight(0, -1, 4), 0);
assert.equal(moveLanguageHighlight(3, 1, 4), 3);
assert.equal(moveLanguageHighlight(0, 1, 0), 0);
assert.equal(moveLanguageHighlight(5, -1, 3), 1);

assert.equal(clampLanguageHighlight(2, 4), 2);
assert.equal(clampLanguageHighlight(5, 3), 2);
assert.equal(clampLanguageHighlight(-1, 3), 0);
assert.equal(clampLanguageHighlight(0, 0), 0);

{
  const added: string[] = [];
  const moves: Array<1 | -1> = [];
  const opts = {
    query: "an",
    first: "en",
    last: "en",
    toggle: (code: string) => added.push(code),
    clear: () => {},
  };

  assert.equal(languageSearchKeys(keyEvent("ArrowDown"), opts), false);
  assert.equal(languageSearchKeys(keyEvent("Enter"), opts), true);
  assert.deepEqual(added, ["en"]);

  added.length = 0;
  const nav = {
    ...opts,
    first: "de",
    moveHighlight: (delta: 1 | -1) => moves.push(delta),
  };
  assert.equal(languageSearchKeys(keyEvent("ArrowDown"), nav), true);
  assert.equal(languageSearchKeys(keyEvent("ArrowUp"), nav), true);
  assert.deepEqual(moves, [1, -1]);
  assert.equal(languageSearchKeys(keyEvent("Enter"), nav), true);
  assert.deepEqual(added, ["de"]);

  added.length = 0;
  assert.equal(
    languageSearchKeys(keyEvent("Enter"), {
      ...opts,
      query: "zz",
      first: undefined,
    }),
    true,
  );
  assert.deepEqual(added, []);

  added.length = 0;
  assert.equal(
    languageSearchKeys(keyEvent("Enter"), { ...opts, query: "" }),
    false,
  );
  assert.deepEqual(added, []);

  const composing = keyEvent("ArrowDown", { isComposing: true });
  assert.equal(languageSearchKeys(composing, nav), false);
  assert.deepEqual(moves, [1, -1]);
}

{
  const welcome = readFileSync(
    new URL("../onboarding/screens/Welcome.tsx", import.meta.url),
    "utf8",
  );
  const picker = readFileSync(
    new URL("./LanguagePicker.tsx", import.meta.url),
    "utf8",
  );
  assert.match(welcome, /scroll-pb-\[40px\]/);
  assert.match(welcome, /pb-\[40px\]/);
  assert.match(picker, /scroll-mb-\[40px\]/);
}

console.log("languagePickerNav: all assertions passed");

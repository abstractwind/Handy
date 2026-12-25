import assert from "node:assert/strict";
import {
  CUSTOM_WORD_MAX_LENGTH,
  customWordInputState,
  normalizeCustomWord,
} from "./customWordInput";

const chars = (count: number, fill = "a") => fill.repeat(count);

assert.equal(CUSTOM_WORD_MAX_LENGTH, 50);

const atLimit = customWordInputState(chars(50), false);
assert.equal(atLimit.normalizedWord.length, 50);
assert.equal(atLimit.canAdd, true);
assert.equal(atLimit.showTooLongHint, false);

const overLimit = customWordInputState(chars(51), false);
assert.equal(overLimit.normalizedWord.length, 51);
assert.equal(overLimit.canAdd, false);
assert.equal(overLimit.showTooLongHint, true);

const shortened = customWordInputState(chars(50), false);
assert.equal(shortened.canAdd, true);
assert.equal(shortened.showTooLongHint, false);

const empty = customWordInputState("", false);
assert.equal(empty.normalizedWord, "");
assert.equal(empty.canAdd, false);
assert.equal(empty.showTooLongHint, false);

const whitespace = customWordInputState("   \t  ", false);
assert.equal(whitespace.normalizedWord, "");
assert.equal(whitespace.canAdd, false);
assert.equal(whitespace.showTooLongHint, false);

const paddedToLimit = customWordInputState(`  ${chars(50)}  `, false);
assert.equal(paddedToLimit.normalizedWord.length, 50);
assert.equal(paddedToLimit.canAdd, true);
assert.equal(paddedToLimit.showTooLongHint, false);

const strippedQuotes = `"${chars(50)}"`;
assert.equal(normalizeCustomWord(strippedQuotes).length, 50);
assert.equal(customWordInputState(strippedQuotes, false).canAdd, true);
assert.equal(
  customWordInputState(strippedQuotes, false).showTooLongHint,
  false,
);

const composingOverLimit = customWordInputState(chars(51), true);
assert.equal(composingOverLimit.tooLong, true);
assert.equal(composingOverLimit.canAdd, false);
assert.equal(composingOverLimit.showTooLongHint, false);

const afterComposition = customWordInputState(chars(51), false);
assert.equal(afterComposition.showTooLongHint, true);

const afterCompositionLegal = customWordInputState(`  ${chars(12)}  `, false);
assert.equal(afterCompositionLegal.normalizedWord.length, 12);
assert.equal(afterCompositionLegal.showTooLongHint, false);
assert.equal(afterCompositionLegal.canAdd, true);

console.log("customWordInput: all assertions passed");

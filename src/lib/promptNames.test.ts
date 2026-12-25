import assert from "node:assert/strict";
import {
  findNameConflict,
  findReusablePrompt,
  isPromptDraftDirty,
  normalizePromptName,
  promptBodiesMatch,
  promptNamesMatch,
} from "./promptNames";

const prompts = [
  { id: "a", name: "Alpha Prompt", prompt: "Body A" },
  { id: "b", name: "Beta Prompt", prompt: "Body B" },
];

assert.equal(normalizePromptName("  Foo   Bar  "), "Foo Bar");
assert.equal(promptNamesMatch("Alpha Prompt", "  alpha   prompt "), true);
assert.equal(promptBodiesMatch("  Body A  ", "Body A"), true);
assert.equal(promptBodiesMatch("Body A", "body A"), false);

assert.equal(findNameConflict(prompts, "  ALPHA   PROMPT ")?.id, "a");
assert.equal(findNameConflict(prompts, "Beta Prompt", "b"), undefined);
assert.equal(
  findReusablePrompt(prompts, "alpha prompt", "  Body A  ")?.id,
  "a",
);
assert.equal(findReusablePrompt(prompts, "alpha prompt", "Other"), undefined);

assert.equal(isPromptDraftDirty("ALPHA Prompt", "Body A", prompts[0]), true);
assert.equal(
  isPromptDraftDirty("Alpha Prompt", "Body A changed", prompts[0]),
  true,
);
assert.equal(
  isPromptDraftDirty("  Alpha   Prompt  ", "Body A", prompts[0]),
  true,
);
assert.equal(isPromptDraftDirty("Alpha Prompt", "Body A", prompts[0]), false);

console.log("promptNames: all assertions passed");

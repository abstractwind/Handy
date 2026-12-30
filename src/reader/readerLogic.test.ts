import assert from "node:assert/strict";
import {
  adoptClickAllowed,
  isStaleCardEvent,
  shouldShowAdopt,
  shouldShowCandidateActions,
  shouldShowCopy,
} from "./readerLogic";

assert.equal(
  shouldShowCandidateActions({ candidate: null, phase: "reply" }),
  false,
);
assert.equal(
  shouldShowCandidateActions({
    candidate: "Replacement draft",
    phase: "reply",
  }),
  true,
);
assert.equal(
  shouldShowCandidateActions({
    candidate: "Replacement draft",
    phase: "reading",
  }),
  false,
);

assert.equal(
  shouldShowAdopt({
    candidate: "Replacement draft",
    phase: "reply",
    writable: true,
  }),
  true,
);
assert.equal(
  shouldShowAdopt({
    candidate: "Replacement draft",
    phase: "reply",
    writable: false,
  }),
  false,
);
assert.equal(
  shouldShowCopy({
    candidate: "Replacement draft",
    phase: "reply",
  }),
  true,
);
assert.equal(adoptClickAllowed(true), false);
assert.equal(adoptClickAllowed(false), true);

assert.equal(
  isStaleCardEvent({ round: 2, request: 3 }, { round: 1, request: 9 }),
  true,
);
assert.equal(
  isStaleCardEvent({ round: 2, request: 3 }, { round: 2, request: 2 }),
  true,
);
assert.equal(
  isStaleCardEvent({ round: 2, request: 3 }, { round: 2, request: 4 }),
  false,
);

console.log("readerLogic: all assertions passed");

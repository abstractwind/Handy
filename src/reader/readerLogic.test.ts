import assert from "node:assert/strict";
import {
  adoptClickAllowed,
  firstSentence,
  formatElapsed,
  isCapturePhase,
  isStaleCardEvent,
  retryAllowed,
  shouldShowAdopt,
  shouldShowCandidateActions,
  shouldShowCopy,
  supplementIsLong,
  visibleSupplement,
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

assert.equal(formatElapsed(252_000), "04:12");
assert.equal(formatElapsed(120_000), "02:00");
assert.equal(isCapturePhase("opening"), true);
assert.equal(isCapturePhase("recording"), true);
assert.equal(isCapturePhase("transcribing"), true);
assert.equal(isCapturePhase("reply"), false);

const longSupplement =
  "第一句已经说完。第二句还在后面，需要展开才能看全，并且可以完整复制。";
assert.equal(firstSentence(longSupplement), "第一句已经说完。");
assert.equal(supplementIsLong(longSupplement), true);
assert.equal(visibleSupplement(longSupplement, false), "第一句已经说完。");
assert.equal(visibleSupplement(longSupplement, true), longSupplement);
assert.equal(retryAllowed(true), false);
assert.equal(retryAllowed(false), true);

console.log("readerLogic: all assertions passed");

import assert from "node:assert/strict";
import {
  AUDIO_SEEK_STEP_SECONDS,
  arrowKeyToSeekDirection,
  seekByArrowKey,
} from "./audioSeek";

const DURATION = 240; // ~4 minutes of synthetic audio

assert.equal(AUDIO_SEEK_STEP_SECONDS, 5);
assert.equal(arrowKeyToSeekDirection("ArrowLeft"), "backward");
assert.equal(arrowKeyToSeekDirection("ArrowRight"), "forward");
assert.equal(arrowKeyToSeekDirection("ArrowUp"), null);
assert.equal(arrowKeyToSeekDirection("a"), null);

// Each Left press goes back 5 seconds; each Right press goes forward 5 seconds.
assert.equal(seekByArrowKey(30, DURATION, "backward"), 25);
assert.equal(seekByArrowKey(30, DURATION, "forward"), 35);

// Near the start, Left stops at 0.
assert.equal(seekByArrowKey(3, DURATION, "backward"), 0);
assert.equal(seekByArrowKey(0, DURATION, "backward"), 0);

// Near the end, Right stops at the duration.
assert.equal(seekByArrowKey(237, DURATION, "forward"), DURATION);
assert.equal(seekByArrowKey(DURATION, DURATION, "forward"), DURATION);

// Both orderings return to the same middle position when nothing clamps.
const afterLeftThenRight = seekByArrowKey(
  seekByArrowKey(40, DURATION, "backward"),
  DURATION,
  "forward",
);
const afterRightThenLeft = seekByArrowKey(
  seekByArrowKey(40, DURATION, "forward"),
  DURATION,
  "backward",
);
assert.equal(afterLeftThenRight, 40);
assert.equal(afterRightThenLeft, 40);

// Seeking one record's time does not use another record's clock.
assert.equal(seekByArrowKey(12, DURATION, "forward"), 17);
assert.equal(seekByArrowKey(80, DURATION, "forward"), 85);

console.log("audioSeek: all assertions passed");

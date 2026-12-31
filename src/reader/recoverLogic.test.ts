import assert from "node:assert/strict";
import {
  collapsedRecoverLimit,
  recoverStatusKey,
  historyEntryAfterDelete,
  restoreAdoptAllowed,
  restoreMustStayCopyOnly,
  shouldShowRecoverEntry,
  visibleRecoverItems,
  type RecoverSummary,
} from "./recoverLogic";

const item = (
  id: string,
  updated: number,
  status: RecoverSummary["status"] = "has-supplement",
): RecoverSummary => ({
  id,
  selection_excerpt: `合成选文 ${id}`,
  updated_at_ms: updated,
  status,
});

assert.equal(shouldShowRecoverEntry([]), false);
assert.equal(shouldShowRecoverEntry(null), false);
assert.equal(shouldShowRecoverEntry([item("a", 1)]), true);

const many = [item("old", 10), item("new", 30), item("mid", 20)];
assert.equal(collapsedRecoverLimit, 1);
assert.deepEqual(
  visibleRecoverItems(many, false).map((entry) => entry.id),
  ["new"],
);
assert.deepEqual(
  visibleRecoverItems(many, true).map((entry) => entry.id),
  ["new", "mid", "old"],
);
assert.equal(visibleRecoverItems([], true).length, 0);

assert.equal(recoverStatusKey("pending-adopt"), "reader.recoverPendingAdopt");
assert.equal(
  recoverStatusKey("retry-transcribe"),
  "reader.recoverRetryTranscribe",
);
assert.equal(recoverStatusKey("retry-request"), "reader.recoverRetryRequest");
assert.equal(recoverStatusKey("has-supplement"), "reader.recoverHasSupplement");

assert.equal(restoreMustStayCopyOnly(true), true);
assert.equal(restoreAdoptAllowed(true, true), false);
assert.equal(restoreAdoptAllowed(false, true), true);

const history = [item("old", 10), item("new", 30), item("mid", 20)];
assert.equal(shouldShowRecoverEntry(history), true);
assert.deepEqual(
  visibleRecoverItems(history, false).map((entry) => entry.id),
  ["new"],
);
assert.deepEqual(
  visibleRecoverItems(history, true).map((entry) => entry.id),
  ["new", "mid", "old"],
);
const afterFirstDelete = historyEntryAfterDelete(history, "new", true);
assert.equal(afterFirstDelete.visible, true);
const afterSecondDelete = historyEntryAfterDelete(
  afterFirstDelete.items,
  "mid",
  true,
);
assert.equal(afterSecondDelete.visible, true);
const afterLastDelete = historyEntryAfterDelete(
  afterSecondDelete.items,
  "old",
  true,
);
assert.equal(afterLastDelete.visible, false);
assert.equal(afterLastDelete.shown.length, 0);
assert.equal(afterLastDelete.items.length, 0);

console.log("recoverLogic: all assertions passed");

import assert from "node:assert/strict";
import { submitCreatePrompt, submitUpdatePrompt } from "./promptSubmit";

const prompts = [
  { id: "a", name: "Alpha Prompt", prompt: "Body A" },
  { id: "b", name: "Beta Prompt", prompt: "Body B" },
];

async function run() {
  let refreshed = 0;
  const createConflict = await submitCreatePrompt({
    prompts,
    draftName: "  alpha   prompt ",
    draftText: "Different body",
    addPrompt: async () => {
      throw new Error("should not create");
    },
    refreshSettings: async () => {
      refreshed += 1;
    },
    selectPrompt: async () => {},
    notifyReuse: () => {},
  });
  assert.equal(createConflict.kind, "blocked");
  assert.equal(refreshed, 0);

  let reusedId = "";
  let reusedNotice = 0;
  const reuse = await submitCreatePrompt({
    prompts,
    draftName: "ALPHA Prompt",
    draftText: " Body A ",
    addPrompt: async () => {
      throw new Error("reuse must not add");
    },
    refreshSettings: async () => {
      refreshed += 1;
    },
    selectPrompt: async (id) => {
      reusedId = id;
    },
    notifyReuse: () => {
      reusedNotice += 1;
    },
  });
  assert.equal(reuse.kind, "reused");
  assert.equal(reusedId, "a");
  assert.equal(reusedNotice, 1);
  if (reuse.kind === "reused") {
    assert.equal(reuse.state.isCreating, false);
    assert.equal(reuse.state.draftName, "Alpha Prompt");
  }

  const createError = await submitCreatePrompt({
    prompts,
    draftName: "Gamma",
    draftText: "Body G",
    addPrompt: async () => ({ status: "error", error: "nope" }),
    refreshSettings: async () => {
      refreshed += 1;
    },
    selectPrompt: async () => {},
    notifyReuse: () => {},
  });
  assert.equal(createError.kind, "failed");
  if (createError.kind === "failed") {
    assert.equal(createError.state.draftName, "Gamma");
    assert.equal(createError.state.draftText, "Body G");
    assert.equal(createError.state.isCreating, true);
  }

  const createThrow = await submitCreatePrompt({
    prompts,
    draftName: "Gamma",
    draftText: "Body G",
    addPrompt: async () => {
      throw new Error("boom");
    },
    refreshSettings: async () => {
      refreshed += 1;
    },
    selectPrompt: async () => {},
    notifyReuse: () => {},
  });
  assert.equal(createThrow.kind, "failed");
  if (createThrow.kind === "failed") {
    assert.equal(createThrow.state.draftName, "Gamma");
    assert.equal(createThrow.state.isCreating, true);
  }

  const updateError = await submitUpdatePrompt({
    prompts,
    selectedPromptId: "b",
    draftName: "Beta Prompt",
    draftText: "Changed",
    updatePrompt: async () => ({ status: "error", error: "nope" }),
    refreshSettings: async () => {
      refreshed += 1;
    },
  });
  assert.equal(updateError.kind, "failed");
  if (updateError.kind === "failed") {
    assert.equal(updateError.state.draftName, "Beta Prompt");
    assert.equal(updateError.state.draftText, "Changed");
  }

  const updateThrow = await submitUpdatePrompt({
    prompts,
    selectedPromptId: "b",
    draftName: "Beta Prompt",
    draftText: "Changed",
    updatePrompt: async () => {
      throw new Error("boom");
    },
    refreshSettings: async () => {
      refreshed += 1;
    },
  });
  assert.equal(updateThrow.kind, "failed");

  const updateConflict = await submitUpdatePrompt({
    prompts,
    selectedPromptId: "b",
    draftName: "alpha prompt",
    draftText: "Body B",
    updatePrompt: async () => {
      throw new Error("should not update");
    },
    refreshSettings: async () => {
      refreshed += 1;
    },
  });
  assert.equal(updateConflict.kind, "blocked");
  assert.equal(refreshed, 1);

  console.log("promptSubmit: all assertions passed");
}

await run();

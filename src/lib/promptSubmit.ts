import {
  findNameConflict,
  findReusablePrompt,
  normalizePromptName,
  type NamedPrompt,
} from "./promptNames";

export type CommandResult<T> =
  | { status: "ok"; data: T }
  | { status: "error"; error: string };

export interface PromptDraftState {
  draftName: string;
  draftText: string;
  isCreating: boolean;
}

export interface CreatePromptDeps {
  prompts: NamedPrompt[];
  draftName: string;
  draftText: string;
  addPrompt: (
    name: string,
    prompt: string,
  ) => Promise<CommandResult<NamedPrompt>>;
  refreshSettings: () => Promise<void>;
  selectPrompt: (id: string) => Promise<void>;
  notifyReuse: () => void;
}

export interface UpdatePromptDeps {
  prompts: NamedPrompt[];
  selectedPromptId: string;
  draftName: string;
  draftText: string;
  updatePrompt: (
    id: string,
    name: string,
    prompt: string,
  ) => Promise<CommandResult<null>>;
  refreshSettings: () => Promise<void>;
}

export type CreatePromptOutcome =
  | { kind: "blocked"; reason: "blank" | "conflict" }
  | { kind: "reused"; id: string; state: PromptDraftState }
  | { kind: "created"; id: string; state: PromptDraftState }
  | { kind: "failed"; state: PromptDraftState };

export type UpdatePromptOutcome =
  | { kind: "blocked"; reason: "blank" | "conflict" | "missing" }
  | { kind: "updated"; state: PromptDraftState }
  | { kind: "failed"; state: PromptDraftState };

const keepDrafts = (
  draftName: string,
  draftText: string,
  isCreating: boolean,
): PromptDraftState => ({
  draftName,
  draftText,
  isCreating,
});

export async function submitCreatePrompt(
  deps: CreatePromptDeps,
): Promise<CreatePromptOutcome> {
  const name = normalizePromptName(deps.draftName);
  const body = deps.draftText.trim();
  const failed = keepDrafts(deps.draftName, deps.draftText, true);

  if (!name || !body) {
    return { kind: "blocked", reason: "blank" };
  }

  const reusable = findReusablePrompt(deps.prompts, name, body);
  if (reusable) {
    await deps.refreshSettings();
    await deps.selectPrompt(reusable.id);
    deps.notifyReuse();
    return {
      kind: "reused",
      id: reusable.id,
      state: {
        draftName: reusable.name,
        draftText: reusable.prompt,
        isCreating: false,
      },
    };
  }

  if (findNameConflict(deps.prompts, name)) {
    return { kind: "blocked", reason: "conflict" };
  }

  try {
    const result = await deps.addPrompt(name, body);
    if (result.status !== "ok") {
      return { kind: "failed", state: failed };
    }
    await deps.refreshSettings();
    await deps.selectPrompt(result.data.id);
    return {
      kind: "created",
      id: result.data.id,
      state: {
        draftName: result.data.name,
        draftText: result.data.prompt,
        isCreating: false,
      },
    };
  } catch {
    return { kind: "failed", state: failed };
  }
}

export async function submitUpdatePrompt(
  deps: UpdatePromptDeps,
): Promise<UpdatePromptOutcome> {
  const name = normalizePromptName(deps.draftName);
  const body = deps.draftText.trim();
  const failed = keepDrafts(deps.draftName, deps.draftText, false);

  if (!deps.selectedPromptId) {
    return { kind: "blocked", reason: "missing" };
  }
  if (!name || !body) {
    return { kind: "blocked", reason: "blank" };
  }
  if (findNameConflict(deps.prompts, name, deps.selectedPromptId)) {
    return { kind: "blocked", reason: "conflict" };
  }

  try {
    const result = await deps.updatePrompt(deps.selectedPromptId, name, body);
    if (result.status !== "ok") {
      return { kind: "failed", state: failed };
    }
    await deps.refreshSettings();
    return {
      kind: "updated",
      state: {
        draftName: name,
        draftText: body,
        isCreating: false,
      },
    };
  } catch {
    return { kind: "failed", state: failed };
  }
}

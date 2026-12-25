export interface NamedPrompt {
  id: string;
  name: string;
  prompt: string;
}

/** Trim ends and collapse every whitespace run to a single ASCII space. */
export function normalizePromptName(name: string): string {
  return name.trim().split(/\s+/).filter(Boolean).join(" ");
}

/** Comparison key: normalized name with English letters lowercased. */
export function promptNameKey(name: string): string {
  return normalizePromptName(name).replace(/[A-Za-z]/g, (ch) =>
    ch.toLowerCase(),
  );
}

export function promptNamesMatch(a: string, b: string): boolean {
  return promptNameKey(a) === promptNameKey(b);
}

export function promptBodiesMatch(a: string, b: string): boolean {
  return a.trim() === b.trim();
}

export function findNameConflict(
  prompts: NamedPrompt[],
  name: string,
  excludeId?: string | null,
): NamedPrompt | undefined {
  const key = promptNameKey(name);
  if (!key) return undefined;
  return prompts.find(
    (prompt) => prompt.id !== excludeId && promptNameKey(prompt.name) === key,
  );
}

export function findReusablePrompt(
  prompts: NamedPrompt[],
  name: string,
  body: string,
): NamedPrompt | undefined {
  const key = promptNameKey(name);
  if (!key) return undefined;
  return prompts.find(
    (prompt) =>
      promptNameKey(prompt.name) === key && promptBodiesMatch(prompt.prompt, body),
  );
}

export function isPromptDraftDirty(
  draftName: string,
  draftText: string,
  selected: NamedPrompt | null,
): boolean {
  if (!selected) return false;
  return (
    normalizePromptName(draftName) !== selected.name ||
    draftText.trim() !== selected.prompt.trim()
  );
}

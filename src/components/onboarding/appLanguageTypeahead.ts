/** Pause after which the next letter starts a new typeahead query. */
export const TYPEAHEAD_RESET_MS = 800;

/**
 * Next highlighted index for successive keystrokes in the app language list.
 * A single letter still cycles from the item after `active`. Extra letters
 * match the accumulated prefix, including the current item.
 */
export const nextLanguageTypeaheadIndex = (
  names: readonly string[],
  active: number,
  query: string,
): number => {
  if (!names.length || !query) return active;
  const q = query.toLocaleLowerCase();
  const n = names.length;
  const start = q.length === 1 ? 1 : 0;
  for (let step = start; step < start + n; step++) {
    const i = (active + step) % n;
    if (names[i].toLocaleLowerCase().startsWith(q)) return i;
  }
  return active;
};

/** Repeated same letter keeps cycling; otherwise letters accumulate. */
export const nextTypeaheadQuery = (
  previous: string,
  key: string,
  elapsedMs: number,
): string => {
  const ch = key.toLocaleLowerCase();
  let query = elapsedMs > TYPEAHEAD_RESET_MS ? ch : previous + ch;
  if (query.length > 1 && [...query].every((c) => c === query[0])) {
    query = query[0];
  }
  return query;
};

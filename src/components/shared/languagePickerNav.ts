/** Next highlight in a search list: ArrowDown/ArrowUp, clamped at the ends. */
export const moveLanguageHighlight = (
  index: number,
  delta: 1 | -1,
  count: number,
): number => {
  if (count <= 0) return 0;
  const current = Math.max(0, Math.min(count - 1, index));
  return Math.max(0, Math.min(count - 1, current + delta));
};

/** Keep a highlight on a still-present result after the list changes. */
export const clampLanguageHighlight = (
  index: number,
  count: number,
): number => {
  if (count <= 0) return 0;
  return Math.max(0, Math.min(count - 1, index));
};

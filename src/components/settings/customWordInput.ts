/** Existing custom-word length limit, counted after normalization. */
export const CUSTOM_WORD_MAX_LENGTH = 50;

/** Strip unsupported characters, collapse whitespace, and trim. */
export const normalizeCustomWord = (word: string) =>
  word
    .replace(/[<>"']/g, "")
    .replace(/\s+/g, " ")
    .trim();

export const isCustomWordTooLong = (normalizedWord: string) =>
  normalizedWord.length > CUSTOM_WORD_MAX_LENGTH;

export const customWordInputState = (raw: string, composing: boolean) => {
  const normalizedWord = normalizeCustomWord(raw);
  const tooLong = isCustomWordTooLong(normalizedWord);
  return {
    normalizedWord,
    tooLong,
    canAdd: Boolean(normalizedWord) && !tooLong,
    showTooLongHint: tooLong && !composing,
  };
};

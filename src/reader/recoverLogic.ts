export type RecoverStatus =
  | "pending-adopt"
  | "has-supplement"
  | "retry-transcribe"
  | "retry-request";

export interface RecoverSummary {
  id: string;
  selection_excerpt: string;
  updated_at_ms: number;
  status: RecoverStatus | string;
}

export const shouldShowRecoverEntry = (
  items: readonly RecoverSummary[] | null | undefined,
): boolean => Array.isArray(items) && items.length > 0;

export const collapsedRecoverLimit = 1;

export const visibleRecoverItems = (
  items: readonly RecoverSummary[],
  expanded: boolean,
): RecoverSummary[] => {
  const sorted = [...items].sort((a, b) => {
    if (b.updated_at_ms !== a.updated_at_ms) {
      return b.updated_at_ms - a.updated_at_ms;
    }
    return b.id.localeCompare(a.id);
  });
  return expanded ? sorted : sorted.slice(0, collapsedRecoverLimit);
};

export const recoverStatusKey = (status: string): string => {
  switch (status) {
    case "pending-adopt":
      return "reader.recoverPendingAdopt";
    case "retry-transcribe":
      return "reader.recoverRetryTranscribe";
    case "retry-request":
      return "reader.recoverRetryRequest";
    default:
      return "reader.recoverHasSupplement";
  }
};

export const restoreMustStayCopyOnly = (copyOnlyRestore: boolean): boolean =>
  copyOnlyRestore;

export const restoreAdoptAllowed = (
  copyOnlyRestore: boolean,
  writable: boolean,
): boolean => !copyOnlyRestore && writable;

export const historyEntryAfterDelete = (
  items: readonly RecoverSummary[],
  deletedId: string,
  expanded: boolean,
): {
  items: RecoverSummary[];
  visible: boolean;
  shown: RecoverSummary[];
} => {
  const next = items.filter((item) => item.id !== deletedId);
  return {
    items: next,
    visible: shouldShowRecoverEntry(next),
    shown: visibleRecoverItems(next, expanded),
  };
};

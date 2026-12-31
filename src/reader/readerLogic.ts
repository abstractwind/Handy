export type ReaderPhase =
  | "hidden"
  | "reading"
  | "waiting"
  | "reply"
  | "opening"
  | "recording"
  | "transcribing"
  | "retry"
  | "occupied"
  | "unconfirmed"
  | "written"
  | "privacy";

export interface ReaderCardState {
  phase: ReaderPhase | string;
  selection: string | null;
  reply: string | null;
  candidate: string | null;
  status: string | null;
  writable?: boolean;
  round: number;
  request: number;
  pinned_question?: string | null;
  question_is_excerpt?: boolean;
  supplement?: string | null;
  elapsed_ms?: number;
  elapsed_label?: string | null;
  level?: number;
  check_microphone?: boolean;
  copy_only_restore?: boolean;
  pending_transcribe?: boolean;
  isolated?: { id: string; text: string }[];
  privacy_notice?: boolean;
  can_stop_send?: boolean;
}

export const shouldShowCandidateActions = (
  state: Pick<ReaderCardState, "candidate" | "phase">,
): boolean =>
  Boolean(state.candidate) &&
  (state.phase === "reply" || state.phase === "unconfirmed");

export const shouldShowAdopt = (
  state: Pick<
    ReaderCardState,
    "candidate" | "phase" | "writable" | "copy_only_restore"
  >,
): boolean =>
  shouldShowCandidateActions(state) &&
  state.writable === true &&
  state.copy_only_restore !== true;

export const shouldShowCopy = (
  state: Pick<ReaderCardState, "candidate" | "phase">,
): boolean => shouldShowCandidateActions(state);

export const isStaleCardEvent = (
  current: Pick<ReaderCardState, "round" | "request"> | null,
  incoming: Pick<ReaderCardState, "round" | "request">,
): boolean => {
  if (!current) return false;
  if (incoming.round < current.round) return true;
  return incoming.round === current.round && incoming.request < current.request;
};

export const adoptClickAllowed = (adopting: boolean): boolean => !adopting;

export const isCapturePhase = (phase: string): boolean =>
  phase === "opening" || phase === "recording" || phase === "transcribing";

export const firstSentence = (text: string): string => {
  const trimmed = text.trim();
  if (!trimmed) return "";
  const match = trimmed.match(/^.*?[.。!！?？\n]/);
  return match ? match[0].trim() : trimmed;
};

export const supplementIsLong = (text: string | null | undefined): boolean => {
  if (!text) return false;
  const trimmed = text.trim();
  return firstSentence(trimmed) !== trimmed;
};

export const visibleSupplement = (
  text: string | null | undefined,
  expanded: boolean,
): string => {
  if (!text) return "";
  if (expanded || !supplementIsLong(text)) return text;
  return firstSentence(text);
};

export const formatElapsed = (elapsedMs: number): string => {
  const totalSecs = Math.floor(Math.max(0, elapsedMs) / 1000);
  const minutes = Math.floor(totalSecs / 60);
  const seconds = totalSecs % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
};

export const retryAllowed = (retrying: boolean): boolean => !retrying;

export const retryHint = (kind: "offline" | "timeout" | "model"): string => {
  void kind;
  return "这段话还在 · 重试";
};

export const copySupplementPayload = (
  fullTranscript: string | null | undefined,
): string => fullTranscript ?? "";

export const shouldShowPrivacyActions = (
  state: Pick<ReaderCardState, "phase" | "privacy_notice">,
): boolean => state.phase === "privacy" || state.privacy_notice === true;

export const shouldShowStopSend = (
  state: Pick<ReaderCardState, "phase" | "can_stop_send">,
): boolean =>
  state.can_stop_send === true ||
  state.phase === "transcribing" ||
  state.phase === "waiting" ||
  state.phase === "reading";

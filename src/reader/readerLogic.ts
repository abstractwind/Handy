export type ReaderPhase =
  | "hidden"
  | "reading"
  | "waiting"
  | "reply"
  | "recording"
  | "occupied"
  | "unconfirmed"
  | "written";

export interface ReaderCardState {
  phase: ReaderPhase | string;
  selection: string | null;
  reply: string | null;
  candidate: string | null;
  status: string | null;
  writable?: boolean;
  round: number;
  request: number;
}

export const shouldShowCandidateActions = (
  state: Pick<ReaderCardState, "candidate" | "phase">,
): boolean =>
  Boolean(state.candidate) &&
  (state.phase === "reply" || state.phase === "unconfirmed");

export const shouldShowAdopt = (
  state: Pick<ReaderCardState, "candidate" | "phase" | "writable">,
): boolean => shouldShowCandidateActions(state) && state.writable === true;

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

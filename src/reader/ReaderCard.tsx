import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  adoptClickAllowed,
  copySupplementPayload,
  isCapturePhase,
  isStaleCardEvent,
  retryAllowed,
  shouldShowAdopt,
  shouldShowCandidateActions,
  shouldShowCopy,
  shouldShowPrivacyActions,
  shouldShowStopSend,
  supplementIsLong,
  visibleSupplement,
  type ReaderCardState,
} from "./readerLogic";
import "./ReaderCard.css";

const emptyState: ReaderCardState = {
  phase: "hidden",
  selection: null,
  reply: null,
  candidate: null,
  status: null,
  writable: false,
  round: 0,
  request: 0,
  pinned_question: null,
  question_is_excerpt: false,
  supplement: null,
  elapsed_ms: 0,
  elapsed_label: null,
  level: 0,
  check_microphone: false,
  copy_only_restore: false,
  pending_transcribe: false,
  isolated: [],
  privacy_notice: false,
  can_stop_send: false,
};

const ReaderCard: React.FC = () => {
  const { t } = useTranslation();
  const [state, setState] = useState<ReaderCardState>(emptyState);
  const [expanded, setExpanded] = useState(false);
  const adopting = useRef(false);
  const retrying = useRef(false);

  useEffect(() => {
    const unlisten = listen<ReaderCardState>("reader-card-state", (event) => {
      setState((current) =>
        isStaleCardEvent(current, event.payload) ? current : event.payload,
      );
    });
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      void unlisten.then((fn) => fn());
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const capturing = isCapturePhase(state.phase);
  const question =
    state.pinned_question ||
    state.reply ||
    (state.selection ? state.selection : null);

  const statusText = (() => {
    if (state.phase === "opening" || state.status === "opening-mic") {
      return t("reader.openingMic");
    }
    if (state.phase === "recording" || state.status === "listening") {
      return t("reader.listening");
    }
    if (state.phase === "transcribing" || state.status === "transcribing") {
      return t("reader.transcribing");
    }
    if (state.phase === "reading") return t("reader.reading");
    if (state.phase === "waiting") return t("reader.waiting");
    if (state.phase === "occupied" || state.status === "microphone-busy") {
      return t("reader.occupied");
    }
    if (state.status === "maybe-written") return t("reader.maybeWritten");
    if (state.phase === "unconfirmed" || state.status === "unconfirmed") {
      return t("reader.unconfirmed");
    }
    if (state.status === "written") return t("reader.written");
    if (state.status === "no-model") return t("reader.noModel");
    if (state.phase === "retry" || state.status === "retry") {
      return t("reader.retryKeep");
    }
    if (state.status === "model-failed") return t("reader.modelFailed");
    if (state.status === "empty-speech") return t("reader.emptySpeech");
    if (state.status === "record-failed") return t("reader.recordFailed");
    if (state.status === "save-failed") return t("reader.saveFailed");
    if (state.status === "interrupted-saved" || state.status === "stopped-send")
      return t("reader.stoppedSendKeep");
    if (state.status === "isolated") return t("reader.isolatedHint");
    if (state.status === "privacy" || shouldShowPrivacyActions(state))
      return t("reader.privacyNotice");
    if (state.status === "retry-transcribe" || state.pending_transcribe) {
      return t("reader.retryTranscribeHint");
    }
    if (
      state.copy_only_restore ||
      state.status === "copy-only" ||
      state.writable === false
    ) {
      if (state.copy_only_restore) {
        return t("reader.restoreCopyOnly");
      }
      if (shouldShowCandidateActions(state) && !shouldShowAdopt(state)) {
        return t("reader.copyOnly");
      }
    }
    if (state.status === "clipboard-busy") return t("reader.clipboardBusy");
    if (state.status === "clipboard-unsafe") return t("reader.clipboardUnsafe");
    if (state.check_microphone) return t("reader.checkMic");
    return null;
  })();

  const onAdopt = () => {
    if (!adoptClickAllowed(adopting.current) || !shouldShowAdopt(state)) {
      return;
    }
    adopting.current = true;
    void invoke("reader_adopt_candidate").finally(() => {
      adopting.current = false;
    });
  };

  const onRetry = () => {
    if (!retryAllowed(retrying.current)) return;
    retrying.current = true;
    void invoke("reader_retry_follow_up").finally(() => {
      retrying.current = false;
    });
  };

  const level = Math.max(0, Math.min(1, state.level ?? 0));
  const bars = [0.35, 0.55, 0.8, 1, 0.8, 0.55, 0.35].map((weight, index) =>
    Math.max(0.08, level * weight + (index % 2) * 0.02),
  );

  return (
    <div className="reader-card">
      <h1>{t("reader.title")}</h1>
      {shouldShowPrivacyActions(state) ? (
        <section className="reader-privacy">
          <p>{t("reader.privacyNotice")}</p>
          <div className="reader-actions">
            <button
              type="button"
              onClick={() => void invoke("reader_privacy_confirm")}
            >
              {t("reader.privacyConfirm")}
            </button>
            <button
              type="button"
              onClick={() => void invoke("reader_privacy_cancel")}
            >
              {t("reader.privacyCancel")}
            </button>
          </div>
        </section>
      ) : null}
      <section className="reader-upper">
        {question ? <p className="reader-question">{question}</p> : null}
        {state.question_is_excerpt ? (
          <p className="reader-hint">{t("reader.speakDirectly")}</p>
        ) : null}
        {!capturing && state.reply && state.reply !== question ? (
          <p>{state.reply}</p>
        ) : null}
        {!capturing && state.phase !== "waiting" && state.reply && !question ? (
          <p>{state.reply}</p>
        ) : null}
      </section>
      <section className="reader-lower">
        {statusText && !shouldShowPrivacyActions(state) ? (
          <p className="reader-status">{statusText}</p>
        ) : null}
        {shouldShowStopSend(state) ? (
          <div className="reader-actions">
            <button
              type="button"
              onClick={() => void invoke("reader_stop_send")}
            >
              {t("reader.stopSend")}
            </button>
          </div>
        ) : null}
        {(state.isolated ?? []).length > 0 ? (
          <div className="reader-isolated">
            <p className="reader-status">{t("reader.isolatedHint")}</p>
            {(state.isolated ?? []).map((fragment) => (
              <div key={fragment.id} className="reader-supplement">
                <p>{fragment.text}</p>
                <div className="reader-actions">
                  <button
                    type="button"
                    onClick={() =>
                      void invoke("reader_copy_isolated", { id: fragment.id })
                    }
                  >
                    {t("reader.copySupplement")}
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void invoke("reader_retry_isolated", { id: fragment.id })
                    }
                  >
                    {t("reader.retryIsolated")}
                  </button>
                </div>
              </div>
            ))}
          </div>
        ) : null}
        {capturing && state.phase !== "transcribing" ? (
          <div className="reader-meter" aria-hidden="true">
            {bars.map((height, index) => (
              <span
                key={index}
                className="reader-meter-bar"
                style={{ height: `${Math.round(height * 28)}px` }}
              />
            ))}
            <span className="reader-timer">
              {state.elapsed_label ?? "00:00"}
            </span>
          </div>
        ) : null}
        {state.phase === "recording" ? (
          <p className="reader-hint">{t("reader.tapToStop")}</p>
        ) : null}
        {state.supplement ? (
          <div className="reader-supplement">
            <p className="reader-supplement-label">
              {t("reader.mySupplement")}
            </p>
            <p>{visibleSupplement(state.supplement, expanded)}</p>
            <div className="reader-actions">
              {supplementIsLong(state.supplement) ? (
                <button
                  type="button"
                  onClick={() => setExpanded((value) => !value)}
                >
                  {expanded ? t("reader.collapse") : t("reader.expand")}
                </button>
              ) : null}
              <button
                type="button"
                onClick={() => {
                  const payload = copySupplementPayload(state.supplement);
                  if (payload === state.supplement) {
                    void invoke("reader_copy_supplement");
                  }
                }}
              >
                {t("reader.copySupplement")}
              </button>
            </div>
          </div>
        ) : null}
        {state.pending_transcribe || state.status === "retry-transcribe" ? (
          <div className="reader-actions">
            <button
              type="button"
              onClick={() => {
                if (!retryAllowed(retrying.current)) return;
                retrying.current = true;
                void invoke("reader_retry_transcribe").finally(() => {
                  retrying.current = false;
                });
              }}
            >
              {t("reader.retryTranscribe")}
            </button>
          </div>
        ) : null}
        {state.phase === "retry" ||
        state.status === "retry" ||
        state.status === "save-failed" ? (
          <div className="reader-actions">
            <button type="button" onClick={onRetry}>
              {t("reader.retry")}
            </button>
          </div>
        ) : null}
        {shouldShowCandidateActions(state) ? (
          <>
            <p>{state.candidate}</p>
            <div className="reader-actions">
              {shouldShowAdopt(state) ? (
                <button type="button" onClick={onAdopt}>
                  {t("reader.adopt")}
                </button>
              ) : null}
              {shouldShowCopy(state) ? (
                <button
                  type="button"
                  onClick={() => void invoke("reader_copy_candidate")}
                >
                  {t("reader.copy")}
                </button>
              ) : null}
            </div>
          </>
        ) : null}
      </section>
    </div>
  );
};

export default ReaderCard;

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  adoptClickAllowed,
  isStaleCardEvent,
  shouldShowAdopt,
  shouldShowCandidateActions,
  shouldShowCopy,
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
};

const ReaderCard: React.FC = () => {
  const { t } = useTranslation();
  const [state, setState] = useState<ReaderCardState>(emptyState);
  const adopting = useRef(false);

  useEffect(() => {
    const unlisten = listen<ReaderCardState>("reader-card-state", (event) => {
      setState((current) =>
        isStaleCardEvent(current, event.payload) ? current : event.payload,
      );
    });
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        void invoke("reader_dismiss");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      void unlisten.then((fn) => fn());
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const statusText = (() => {
    if (state.phase === "reading") return t("reader.reading");
    if (state.phase === "waiting") return t("reader.waiting");
    if (state.phase === "recording") return t("reader.recording");
    if (state.phase === "occupied" || state.status === "microphone-busy") {
      return t("reader.occupied");
    }
    if (state.status === "maybe-written") return t("reader.maybeWritten");
    if (state.phase === "unconfirmed" || state.status === "unconfirmed") {
      return t("reader.unconfirmed");
    }
    if (state.status === "written") return t("reader.written");
    if (state.status === "no-model") return t("reader.noModel");
    if (state.status === "model-failed") return t("reader.modelFailed");
    if (state.status === "empty-speech") return t("reader.emptySpeech");
    if (state.status === "copy-only" || state.writable === false) {
      if (shouldShowCandidateActions(state) && !shouldShowAdopt(state)) {
        return t("reader.copyOnly");
      }
    }
    if (state.status === "clipboard-busy") return t("reader.clipboardBusy");
    if (state.status === "clipboard-unsafe") return t("reader.clipboardUnsafe");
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

  return (
    <div className="reader-card">
      <h1>{t("reader.title")}</h1>
      {statusText ? <p className="reader-status">{statusText}</p> : null}
      {state.reply ? <p>{state.reply}</p> : null}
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
    </div>
  );
};

export default ReaderCard;

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  isStaleCardEvent,
  shouldShowCandidateActions,
  type ReaderCardState,
} from "./readerLogic";
import "./ReaderCard.css";

const emptyState: ReaderCardState = {
  phase: "hidden",
  selection: null,
  reply: null,
  candidate: null,
  status: null,
  round: 0,
  request: 0,
};

const ReaderCard: React.FC = () => {
  const { t } = useTranslation();
  const [state, setState] = useState<ReaderCardState>(emptyState);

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
    if (state.phase === "unconfirmed" || state.status === "unconfirmed") {
      return t("reader.unconfirmed");
    }
    if (state.status === "written") return t("reader.written");
    if (state.status === "no-model") return t("reader.noModel");
    if (state.status === "model-failed") return t("reader.modelFailed");
    if (state.status === "empty-speech") return t("reader.emptySpeech");
    return null;
  })();

  return (
    <div className="reader-card">
      <h1>{t("reader.title")}</h1>
      {statusText ? <p className="reader-status">{statusText}</p> : null}
      {state.reply ? <p>{state.reply}</p> : null}
      {shouldShowCandidateActions(state) ? (
        <>
          <p>{state.candidate}</p>
          <div className="reader-actions">
            <button
              type="button"
              onClick={() => void invoke("reader_adopt_candidate")}
            >
              {t("reader.adopt")}
            </button>
            <button
              type="button"
              onClick={() => void invoke("reader_copy_candidate")}
            >
              {t("reader.copy")}
            </button>
          </div>
        </>
      ) : null}
    </div>
  );
};

export default ReaderCard;

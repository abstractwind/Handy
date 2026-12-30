//! Follow-up speech gate.
//!
//! Empty, blank, silent, or no-speech turns stay on the card. Hallucinated
//! text from silence must not reach the post-process model.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowUpAudio {
    pub transcript: String,
    pub digital_silence: bool,
    pub no_speech: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechDecision {
    Valid,
    EmptyOrSilent,
}

const NO_SPEECH_MARKERS: &[&str] = &[
    "[blank_audio]",
    "[silence]",
    "(silence)",
    "[no speech]",
    "no speech",
    "[inaudible]",
];

pub fn looks_like_no_speech(transcript: &str) -> bool {
    let trimmed = transcript.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lowered = trimmed.to_ascii_lowercase();
    NO_SPEECH_MARKERS
        .iter()
        .any(|marker| lowered == *marker || lowered.contains(marker))
}

pub fn classify_follow_up_speech(audio: &FollowUpAudio) -> SpeechDecision {
    if audio.digital_silence || audio.no_speech || looks_like_no_speech(&audio.transcript) {
        SpeechDecision::EmptyOrSilent
    } else {
        SpeechDecision::Valid
    }
}

pub fn should_call_follow_up_model(audio: &FollowUpAudio) -> bool {
    classify_follow_up_speech(audio) == SpeechDecision::Valid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_silence_and_nospeech_never_call_the_model() {
        for audio in [
            FollowUpAudio {
                transcript: String::new(),
                digital_silence: false,
                no_speech: false,
            },
            FollowUpAudio {
                transcript: "   \n\t".into(),
                digital_silence: false,
                no_speech: false,
            },
            FollowUpAudio {
                transcript: "hallucinated words".into(),
                digital_silence: true,
                no_speech: false,
            },
            FollowUpAudio {
                transcript: "[BLANK_AUDIO]".into(),
                digital_silence: false,
                no_speech: false,
            },
            FollowUpAudio {
                transcript: "please rewrite".into(),
                digital_silence: false,
                no_speech: true,
            },
        ] {
            assert_eq!(
                classify_follow_up_speech(&audio),
                SpeechDecision::EmptyOrSilent
            );
            assert!(!should_call_follow_up_model(&audio));
        }
    }

    #[test]
    fn valid_speech_still_reaches_the_follow_up_model() {
        let audio = FollowUpAudio {
            transcript: "请整理成替换文本".into(),
            digital_silence: false,
            no_speech: false,
        };
        assert_eq!(classify_follow_up_speech(&audio), SpeechDecision::Valid);
        assert!(should_call_follow_up_model(&audio));
    }
}

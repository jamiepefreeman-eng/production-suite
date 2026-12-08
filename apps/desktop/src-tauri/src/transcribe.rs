//! Speech-to-text for Lyric Follow, on this computer (no internet needed).
//!
//! Uses whisper.cpp through the `whisper-rs` crate, with Metal on macOS.
//! Model files (ggml-*.bin) are downloaded from inside the app.
//! If whisper-rs changes its API, this is the only file to fix.

/// What was heard in one chunk of audio.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    pub text: String,
    /// Each word (as written, punctuation and all) and when it ended, in ms from the chunk's start.
    /// Words inside [brackets] / (parentheses) — "[Music]", "(singing)" — are left out.
    pub words: Vec<(String, u32)>,
}

/// Created and used on the follow thread only, so it needn't be Send.
pub trait Transcriber {
    /// 16 kHz mono f32 samples -> words with timings. `prompt` biases toward expected lyrics.
    fn transcribe(&mut self, samples: &[f32], prompt: Option<&str>) -> Result<Transcript, String>;
}

#[cfg_attr(not(feature = "lyric-follow"), allow(dead_code))]
/// Join sub-word tokens (a leading space starts a new word) into words, each ending when its last token
/// ends, and drop bracketed annotations. `tokens` = (text, end ms).
pub fn words_from_tokens(tokens: &[(String, u32)]) -> Vec<(String, u32)> {
    let mut words: Vec<(String, u32)> = vec![];
    for (text, end) in tokens {
        if text.is_empty() {
            continue;
        }
        match words.last_mut() {
            Some(last) if !text.starts_with(char::is_whitespace) => {
                last.0.push_str(text);
                last.1 = (*end).max(last.1);
            }
            _ => words.push((text.trim().to_string(), *end)),
        }
    }
    let mut depth = 0i32;
    let mut out = vec![];
    for (w, end) in words {
        let opens = w.matches(['[', '(']).count() as i32;
        let closes = w.matches([']', ')']).count() as i32;
        let inside = depth > 0 || opens > 0;
        depth = (depth + opens - closes).max(0);
        if !inside && !w.is_empty() {
            out.push((w, end));
        }
    }
    out
}

#[cfg(feature = "lyric-follow")]
mod imp {
    use super::{words_from_tokens, Transcriber, Transcript};
    use std::path::Path;
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

    pub struct Whisper {
        // Keep the context alive alongside its state.
        _ctx: WhisperContext,
        state: WhisperState,
        threads: i32,
        /// Token ids from here up are special (end of text, timestamps…), not words.
        eot: i32,
    }

    pub fn load(path: &Path) -> Result<Box<dyn Transcriber>, String> {
        let p = path.to_str().ok_or("model path isn't valid text")?;
        let ctx = WhisperContext::new_with_params(p, WhisperContextParameters::default())
            .map_err(|e| format!("Couldn't load speech model {p}: {e}"))?;
        let state = ctx.create_state().map_err(|e| e.to_string())?;
        let threads = std::thread::available_parallelism().map(|n| n.get().min(8) as i32).unwrap_or(4);
        let eot = ctx.token_eot();
        Ok(Box::new(Whisper { _ctx: ctx, state, threads, eot }))
    }

    impl Transcriber for Whisper {
        fn transcribe(&mut self, samples: &[f32], prompt: Option<&str>) -> Result<Transcript, String> {
            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_n_threads(self.threads);
            params.set_language(Some("en"));
            params.set_translate(false);
            params.set_no_context(true);
            params.set_single_segment(true);
            params.set_suppress_blank(true);
            params.set_print_special(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);
            // When each word ended, so Lyric Follow can track the singer word by word.
            params.set_token_timestamps(true);
            if let Some(p) = prompt.filter(|p| !p.is_empty()) {
                params.set_initial_prompt(p);
            }
            self.state.full(params, samples).map_err(|e| e.to_string())?;
            let n = self.state.full_n_segments().map_err(|e| e.to_string())?;
            let mut text = String::new();
            let mut tokens: Vec<(String, u32)> = vec![];
            for i in 0..n {
                text.push_str(&self.state.full_get_segment_text_lossy(i).map_err(|e| e.to_string())?);
                text.push(' ');
                let nt = self.state.full_n_tokens(i).map_err(|e| e.to_string())?;
                for t in 0..nt {
                    let id = self.state.full_get_token_id(i, t).map_err(|e| e.to_string())?;
                    if id >= self.eot {
                        continue;
                    }
                    let data = self.state.full_get_token_data(i, t).map_err(|e| e.to_string())?;
                    let tt = self.state.full_get_token_text_lossy(i, t).map_err(|e| e.to_string())?;
                    // t1 is in 10 ms steps.
                    tokens.push((tt, (data.t1.max(0) as u32).saturating_mul(10)));
                }
            }
            Ok(Transcript { text, words: words_from_tokens(&tokens) })
        }
    }
}

#[cfg(feature = "lyric-follow")]
pub use imp::load;

#[cfg(not(feature = "lyric-follow"))]
pub fn load(_: &std::path::Path) -> Result<Box<dyn Transcriber>, String> {
    Err("This build doesn't include Lyric Follow (the lyric-follow feature is off)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_become_timed_words() {
        let t = |s: &str, e: u32| (s.to_string(), e);
        let w = words_from_tokens(&[t(" Amaz", 400), t("ing", 620), t(" grace", 900), t(" [", 950), t("Music", 1000), t("]", 1100), t(" how", 1400), t(",", 1420)]);
        assert_eq!(w, vec![t("Amazing", 620), t("grace", 900), t("how,", 1420)]);
        let w = words_from_tokens(&[t(" (singing", 300), t(" softly)", 600), t(" sweet", 800)]);
        assert_eq!(w, vec![t("sweet", 800)]);
    }
}

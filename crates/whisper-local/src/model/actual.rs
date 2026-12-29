// https://github.com/tazz4843/whisper-rs/blob/master/examples/audio_transcription.rs

use lazy_static::lazy_static;
use regex::Regex;

use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperSegment,
    WhisperState, WhisperTokenId,
};

use anlg_whisper::Language;

use crate::{Segment, WordTiming};

const SAMPLE_RATE: usize = 16_000;
/// Target sub-window size (6.5s) when multiple languages (e.g. EN + FR) are active,
/// allowing rapid intra-call language switches to be detected per utterance at natural pauses.
const BILINGUAL_TARGET_WINDOW_SAMPLES: usize = SAMPLE_RATE * 13 / 2;
const BILINGUAL_MAX_WINDOW_SAMPLES: usize = SAMPLE_RATE * 9;
const BILINGUAL_MIN_TAIL_SAMPLES: usize = SAMPLE_RATE * 3 / 2;

lazy_static! {
    static ref TRAILING_DOTS: Regex = Regex::new(r"\.{2,}$").unwrap();
}

#[derive(Default)]
pub struct LoadedWhisperBuilder {
    model_path: Option<String>,
}

impl LoadedWhisperBuilder {
    pub fn model_path(mut self, model_path: impl Into<String>) -> Self {
        self.model_path = Some(model_path.into());
        self
    }

    pub fn build(self) -> Result<LoadedWhisper, crate::Error> {
        unsafe { Self::suppress_log() };

        let context_param = {
            let mut p = WhisperContextParameters {
                gpu_device: 0,
                use_gpu: true,
                flash_attn: false,
                ..Default::default()
            };
            p.dtw_parameters.mode = whisper_rs::DtwMode::None;
            p
        };

        let model_path = self.model_path.unwrap();
        if !std::path::Path::new(&model_path).exists() {
            return Err(crate::Error::ModelNotFound);
        }

        let ctx = WhisperContext::new_with_params(&model_path, context_param)?;
        let token_beg = ctx.token_beg();

        Ok(LoadedWhisper { ctx, token_beg })
    }

    unsafe fn suppress_log() {
        unsafe extern "C" fn noop_callback(
            _level: whisper_rs::whisper_rs_sys::ggml_log_level,
            _text: *const ::std::os::raw::c_char,
            _user_data: *mut ::std::os::raw::c_void,
        ) {
        }
        unsafe { whisper_rs::set_log_callback(Some(noop_callback), std::ptr::null_mut()) };
    }
}

#[derive(Default)]
pub struct WhisperBuilder {
    model_path: Option<String>,
    languages: Option<Vec<Language>>,
}

impl WhisperBuilder {
    pub fn model_path(mut self, model_path: impl Into<String>) -> Self {
        self.model_path = Some(model_path.into());
        self
    }

    pub fn languages(mut self, languages: Vec<Language>) -> Self {
        self.languages = Some(languages);
        self
    }

    pub fn build(self) -> Result<Whisper, crate::Error> {
        LoadedWhisper::builder()
            .model_path(self.model_path.unwrap())
            .build()?
            .session(self.languages.unwrap_or_default())
    }
}

pub struct LoadedWhisper {
    ctx: WhisperContext,
    token_beg: WhisperTokenId,
}

impl LoadedWhisper {
    pub fn builder() -> LoadedWhisperBuilder {
        LoadedWhisperBuilder::default()
    }

    pub fn session(&self, languages: Vec<Language>) -> Result<Whisper, crate::Error> {
        Ok(Whisper {
            id: uuid::Uuid::new_v4().to_string(),
            index: 0,
            languages,
            dynamic_prompt: String::new(),
            state: self.ctx.create_state()?,
            token_beg: self.token_beg,
        })
    }
}

pub struct Whisper {
    #[allow(dead_code)]
    id: String,
    #[allow(dead_code)]
    index: usize,
    languages: Vec<Language>,
    dynamic_prompt: String,
    state: WhisperState,
    token_beg: WhisperTokenId,
}

impl Whisper {
    pub fn builder() -> WhisperBuilder {
        WhisperBuilder::default()
    }

    pub fn transcribe(&mut self, audio: &[f32]) -> Result<Vec<Segment>, crate::Error> {
        #[cfg(debug_assertions)]
        self.debug(audio);

        let input_audio_length_sec = audio.len() as f32 / SAMPLE_RATE as f32;
        if input_audio_length_sec < 0.1 {
            tracing::warn!(input_audio_length_sec = ?input_audio_length_sec, "transcribe_skipped");
            return Ok(vec![]);
        }

        // When multiple spoken languages are configured (e.g. bilingual EN + FR), split
        // longer speech windows at natural low-energy pause valleys (~6.5s) so language
        // detection can switch fluidly mid-chunk without forcing one language over 25s.
        if self.languages.len() > 1 && audio.len() > BILINGUAL_MAX_WINDOW_SAMPLES {
            let ranges = split_at_energy_valleys(audio);
            if ranges.len() > 1 {
                let mut combined = Vec::new();
                for (sample_start, sample_end) in ranges {
                    let offset_sec = sample_start as f64 / SAMPLE_RATE as f64;
                    let mut sub_segments =
                        self.transcribe_single_window(&audio[sample_start..sample_end])?;
                    for seg in &mut sub_segments {
                        seg.start += offset_sec;
                        seg.end += offset_sec;
                        for w in &mut seg.words {
                            w.start += offset_sec;
                            w.end += offset_sec;
                        }
                    }
                    combined.extend(sub_segments);
                }
                return Ok(combined);
            }
        }

        self.transcribe_single_window(audio)
    }

    fn transcribe_single_window(&mut self, audio: &[f32]) -> Result<Vec<Segment>, crate::Error> {
        let input_audio_length_sec = audio.len() as f64 / SAMPLE_RATE as f64;
        if input_audio_length_sec < 0.1 {
            return Ok(vec![]);
        }

        let token_beg = self.token_beg;
        let language = self.get_language(audio)?;
        let bilingual_en_fr = self.is_bilingual_en_fr();

        let prompt_buf = {
            let mut parts: Vec<String> = Vec::new();
            if bilingual_en_fr && self.dynamic_prompt.trim().is_empty() {
                parts.push("Bilingual meeting / Réunion bilingue English & Français.".to_string());
            }
            let dyn_trimmed = self.dynamic_prompt.trim();
            if !dyn_trimmed.is_empty() {
                // Keep only the tail of dynamic_prompt (~240 chars) so prior language
                // context helps proper nouns without locking out a language switch.
                let tail: String = dyn_trimmed
                    .chars()
                    .rev()
                    .take(240)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                parts.push(tail);
            }
            parts
        };
        let joined_prompt = prompt_buf.join(" ");

        let params = {
            let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });

            tracing::info!(
                input_audio_length_sec = ?input_audio_length_sec,
                language = ?language,
                "transcribe_started"
            );

            p.set_translate(false);
            p.set_detect_language(false);
            p.set_language(language.as_deref());

            let initial_prompt = joined_prompt.trim();
            if !initial_prompt.is_empty() {
                p.set_initial_prompt(initial_prompt);
            }

            unsafe {
                Self::suppress_beg(&mut p, &token_beg);
            }

            // Enable real segment & token-level timestamps for accurate multi-speaker
            // word alignment in pyannote-local.
            p.set_no_timestamps(false);
            p.set_token_timestamps(true);
            p.set_split_on_word(true);

            p.set_temperature(0.0);
            p.set_temperature_inc(0.2);

            p.set_single_segment(false);
            p.set_suppress_blank(true);
            p.set_suppress_nst(true);

            p.set_print_special(false);
            p.set_print_progress(false);
            p.set_print_realtime(false);
            p.set_print_timestamps(false);
            p
        };

        self.state.full(params, audio)?;
        let num_segments = self.state.full_n_segments();

        let mut segments = Vec::new();
        for i in 0..num_segments {
            let segment = match self.state.get_segment(i) {
                Some(seg) => seg,
                None => continue,
            };

            let raw_start = ((segment.start_timestamp() as f64) / 100.0).max(0.0);
            let mut raw_end = ((segment.end_timestamp() as f64) / 100.0).max(raw_start);
            if raw_end <= raw_start {
                raw_end = input_audio_length_sec.max(raw_start + 0.05);
            }

            let text = {
                let segment_text = segment.to_str_lossy()?;
                TRAILING_DOTS.replace(&segment_text, "").trim().to_string()
            };
            if text.is_empty() {
                continue;
            }

            let no_speech = segment.no_speech_probability();
            let confidence = (1.0 - no_speech).clamp(0.0, 1.0);
            let words = extract_segment_words(&segment, token_beg, raw_start, raw_end, confidence);

            segments.push(Segment {
                text,
                language: language.clone(),
                start: raw_start,
                end: raw_end.min(input_audio_length_sec.max(raw_end)),
                confidence,
                words,
                ..Default::default()
            });
        }

        let segments = Self::filter_segments(segments);

        let full_text = segments
            .iter()
            .map(|s| s.text())
            .collect::<Vec<&str>>()
            .join(" ");

        if !full_text.is_empty() {
            tracing::info!(text_length = full_text.len(), "transcribe_completed");
            self.dynamic_prompt = full_text;
        }

        Ok(segments)
    }

    fn is_bilingual_en_fr(&self) -> bool {
        let has_en = self.languages.iter().any(|l| matches!(l, Language::En));
        let has_fr = self.languages.iter().any(|l| matches!(l, Language::Fr));
        has_en && has_fr
    }

    fn get_language(&mut self, audio: &[f32]) -> Result<Option<String>, crate::Error> {
        if self.languages.is_empty() {
            tracing::info!("no_language_specified");
            return Ok(None);
        }

        if self.languages.len() == 1 {
            let lang = &self.languages[0];
            tracing::info!("single_language_specified: {}", lang);
            return Ok(Some(lang.to_string()));
        }

        let lang_str = {
            self.state.pcm_to_mel(audio, 1)?;
            let (_lang_id, lang_probs) = self.state.lang_detect(0, 1)?;

            let mut best_lang = None;
            let mut best_prob = f32::NEG_INFINITY;

            for lang in &self.languages {
                let lang_id = lang.whisper_index();
                if lang_id < lang_probs.len() {
                    let prob = lang_probs[lang_id];
                    if prob > best_prob {
                        best_prob = prob;
                        best_lang = Some(lang.as_ref().to_string());
                    }
                }
            }

            tracing::info!("predicted: {:#?}, from: {:#?}", best_lang, self.languages);
            best_lang
        };

        Ok(lang_str)
    }

    fn filter_segments(segments: Vec<Segment>) -> Vec<Segment> {
        segments
            .into_iter()
            .filter(|s| {
                let t = s.text.trim().to_lowercase();

                !(s.confidence < 0.05
                    || t.is_empty()
                    || t == "you"
                    || t == "thank you"
                    || t == "you."
                    || t == "thank you."
                    || t == "merci."
                    || t == "sous-titres réalisés para la communauté d'amara.org"
                    || t.contains("amara.org")
                    || t.contains("sous-titrage")
                    || t == "♪")
            })
            .collect()
    }

    unsafe fn suppress_beg(params: &mut FullParams, token_beg: &WhisperTokenId) {
        unsafe extern "C" fn logits_filter_callback(
            _ctx: *mut whisper_rs::whisper_rs_sys::whisper_context,
            _state: *mut whisper_rs::whisper_rs_sys::whisper_state,
            _tokens: *const whisper_rs::whisper_rs_sys::whisper_token_data,
            _n_tokens: std::os::raw::c_int,
            logits: *mut f32,
            user_data: *mut std::os::raw::c_void,
        ) {
            if logits.is_null() || user_data.is_null() {
                return;
            }

            unsafe {
                let token_beg_id = *(user_data as *const WhisperTokenId);
                *logits.offset(token_beg_id as isize) = f32::NEG_INFINITY;
            }
        }

        unsafe {
            params.set_filter_logits_callback(Some(logits_filter_callback));
            params.set_filter_logits_callback_user_data(
                token_beg as *const WhisperTokenId as *mut std::ffi::c_void,
            );
        }
    }

    fn debug(&mut self, audio: &[f32]) {
        if let Ok(v) = std::env::var("ANLG_WHISPER_DEBUG")
            && v == "1"
        {
            let mut writer = hound::WavWriter::create(
                format!("./whisper_{}_{}.wav", self.id, self.index),
                hound::WavSpec {
                    channels: 1,
                    sample_rate: 16000,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                },
            )
            .unwrap();
            self.index += 1;

            for sample in audio {
                writer.write_sample(*sample).unwrap();
            }
            writer.finalize().unwrap();
        }
    }
}

/// Splits multi-language audio at low-energy pause valleys (~6.5s intervals)
/// so Whisper can switch between English and French per phrase without cutting words.
pub fn split_at_energy_valleys(audio: &[f32]) -> Vec<(usize, usize)> {
    let total = audio.len();
    if total <= BILINGUAL_MAX_WINDOW_SAMPLES {
        return vec![(0, total)];
    }

    let frame = SAMPLE_RATE / 20; // 50 ms RMS window (800 samples)
    let search_radius = SAMPLE_RATE * 2; // +/- 2.0s around target boundary
    let mut ranges = Vec::new();
    let mut start = 0usize;

    while total.saturating_sub(start) > BILINGUAL_MAX_WINDOW_SAMPLES {
        let ideal = start + BILINGUAL_TARGET_WINDOW_SAMPLES;
        let low = ideal.saturating_sub(search_radius).max(start + SAMPLE_RATE * 3);
        let high = (ideal + search_radius).min(total.saturating_sub(BILINGUAL_MIN_TAIL_SAMPLES));

        let cut = if low + frame < high {
            let mut best_pos = ideal.min(high);
            let mut best_energy = f32::INFINITY;
            let mut pos = low;
            while pos + frame <= high {
                let energy: f32 = audio[pos..pos + frame].iter().map(|s| s * s).sum();
                if energy < best_energy {
                    best_energy = energy;
                    best_pos = pos + frame / 2;
                }
                pos += frame / 2;
            }
            best_pos
        } else {
            ideal.min(total)
        };

        if cut <= start {
            break;
        }
        ranges.push((start, cut));
        start = cut;
    }

    if start < total {
        ranges.push((start, total));
    }
    ranges
}

/// Reassembles BPE subword byte tokens into full UTF-8 words (preserving multi-byte
/// French accents like é/è/à/ç that Whisper splits across token boundaries) with
/// accurate word-level `(start, end)` timestamps for speaker diarization.
fn extract_segment_words(
    segment: &WhisperSegment<'_>,
    token_beg: WhisperTokenId,
    seg_start: f64,
    seg_end: f64,
    fallback_confidence: f32,
) -> Vec<WordTiming> {
    let n_tokens = segment.n_tokens();
    let mut words = Vec::new();
    let mut cur_bytes: Vec<u8> = Vec::new();
    let mut cur_start: Option<f64> = None;
    let mut cur_end: f64 = seg_start;
    let mut prob_sum: f32 = 0.0;
    let mut prob_count: usize = 0;

    let flush = |words: &mut Vec<WordTiming>,
                 bytes: &mut Vec<u8>,
                 start: &mut Option<f64>,
                 end: f64,
                 p_sum: &mut f32,
                 p_cnt: &mut usize| {
        if bytes.is_empty() {
            return;
        }
        let word = String::from_utf8_lossy(bytes).trim().to_string();
        bytes.clear();
        let w_start = start.take().unwrap_or(seg_start).max(seg_start);
        let w_end = end.max(w_start + 0.04).min(seg_end.max(w_start + 0.04));
        let conf = if *p_cnt > 0 {
            (*p_sum / *p_cnt as f32).clamp(0.0, 1.0)
        } else {
            fallback_confidence
        };
        *p_sum = 0.0;
        *p_cnt = 0;
        if !word.is_empty() {
            words.push(WordTiming {
                word,
                start: w_start,
                end: w_end,
                confidence: conf,
            });
        }
    };

    for idx in 0..n_tokens {
        let Some(token) = segment.get_token(idx) else {
            continue;
        };
        if token.token_id() >= token_beg {
            continue;
        }
        let Ok(raw_bytes) = token.to_bytes() else {
            continue;
        };
        if raw_bytes.is_empty() {
            continue;
        }
        // Skip Whisper special markers such as "[_BEG_]" or "<|...|>"
        if (raw_bytes.starts_with(b"[_") && raw_bytes.ends_with(b"_]"))
            || (raw_bytes.starts_with(b"<|") && raw_bytes.ends_with(b"|>"))
        {
            continue;
        }

        let data = token.token_data();
        let t0 = if data.t0 >= 0 {
            (data.t0 as f64) / 100.0
        } else {
            cur_end
        };
        let t1 = if data.t1 > data.t0 && data.t1 >= 0 {
            (data.t1 as f64) / 100.0
        } else {
            t0 + 0.04
        };

        let starts_new_word = raw_bytes[0].is_ascii_whitespace() && !cur_bytes.is_empty();
        if starts_new_word {
            flush(
                &mut words,
                &mut cur_bytes,
                &mut cur_start,
                cur_end,
                &mut prob_sum,
                &mut prob_count,
            );
        }

        if cur_start.is_none() {
            cur_start = Some(t0);
        }
        cur_end = t1.max(t0);
        cur_bytes.extend_from_slice(raw_bytes);
        prob_sum += token.token_probability();
        prob_count += 1;
    }

    flush(
        &mut words,
        &mut cur_bytes,
        &mut cur_start,
        cur_end,
        &mut prob_sum,
        &mut prob_count,
    );

    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn energy_valley_splitter_cuts_at_silence_gaps_for_bilingual_switching() {
        // 16 seconds of synthetic speech with a clear silence gap around 6.5s
        let mut audio = vec![0.25_f32; SAMPLE_RATE * 16];
        let silence_start = SAMPLE_RATE * 6;
        let silence_end = silence_start + SAMPLE_RATE / 2;
        for s in &mut audio[silence_start..silence_end] {
            *s = 0.0;
        }

        let ranges = split_at_energy_valleys(&audio);
        assert!(ranges.len() >= 2, "expected multiple bilingual sub-windows");
        assert_eq!(ranges.first().unwrap().0, 0);
        assert_eq!(ranges.last().unwrap().1, audio.len());
        let first_cut = ranges[0].1;
        assert!(
            (silence_start..=silence_end).contains(&first_cut),
            "expected cut inside silence valley ({silence_start}..={silence_end}), got {first_cut}"
        );
    }

    #[test]
    #[ignore = "requires local model.bin fixture"]
    fn test_whisper() {
        let mut whisper = Whisper::builder()
            .model_path(concat!(env!("CARGO_MANIFEST_DIR"), "/model.bin"))
            .build()
            .unwrap();

        let audio: Vec<f32> = anlg_data::english_1::AUDIO
            .chunks_exact(2)
            .map(|chunk| i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0)
            .collect();

        let start = std::time::Instant::now();
        let segments = whisper.transcribe(&audio).unwrap();
        let duration = start.elapsed();
        println!("segments: {:#?}", segments);
        println!("time: {:?}", duration);
        assert!(!segments.is_empty());
    }
}

use std::f64::consts::TAU;
use std::sync::OnceLock;

const SAMPLE_RATE: u32 = 44_100;
const WAV_HEADER_LEN: usize = 44;

const TICK_FREQ_HZ: f64 = 800.0;
const TICK_DURATION_SECS: f64 = 0.10;
const TICK_INITIAL_GAIN: f64 = 0.15;

const FINAL_TICK_BODY_FREQ_HZ: f64 = 523.25; // C5
const FINAL_TICK_FUNDAMENTAL_FREQ_HZ: f64 = 1046.50; // C6
const FINAL_TICK_SPARKLE_FREQ_HZ: f64 = 1567.98; // G6
const FINAL_TICK_BODY_WEIGHT: f64 = 0.25;
const FINAL_TICK_FUNDAMENTAL_WEIGHT: f64 = 0.65;
const FINAL_TICK_SPARKLE_WEIGHT: f64 = 0.10;
const FINAL_TICK_ATTACK_SECS: f64 = 0.002;
const FINAL_TICK_DURATION_SECS: f64 = 0.28;
const FINAL_TICK_INITIAL_GAIN: f64 = 0.28;
const FINAL_TICK_END_GAIN: f64 = 0.0001;

const ALERT_START_FREQ_HZ: f64 = 523.25; // C5
const ALERT_END_FREQ_HZ: f64 = 1046.5; // C6
const ALERT_GLIDE_SECS: f64 = 0.10;
const ALERT_DURATION_SECS: f64 = 0.80;
const ALERT_INITIAL_GAIN: f64 = 0.30;

// Matches Web Audio `exponentialRampToValueAtTime(0.00001, t0 + duration)` in RefFlow v1.2.0.
const ENVELOPE_END_GAIN: f64 = 0.00001;

static TICK_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static FINAL_TICK_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static STAGE_ALERT_WAV: OnceLock<Vec<u8>> = OnceLock::new();

/// Plays the short 800 Hz countdown tick (~0.10 s) asynchronously without blocking the UI thread.
pub fn play_countdown_tick() {
    let wav = TICK_WAV.get_or_init(generate_tick_wav);
    play_wav_async(wav);
}

/// Plays the richer accented final countdown bell chime (~0.28 s) asynchronously without blocking the UI thread.
pub fn play_countdown_final() {
    let wav = FINAL_TICK_WAV.get_or_init(generate_final_tick_wav);
    play_wav_async(wav);
}

/// Plays the C5 -> C6 stage break glide alert (~0.80 s) asynchronously without blocking the UI thread.
pub fn play_stage_alert() {
    let wav = STAGE_ALERT_WAV.get_or_init(generate_stage_alert_wav);
    play_wav_async(wav);
}

/// Encodes mono 16-bit signed linear PCM samples into a complete RIFF/WAVE byte buffer.
pub fn synthesize_wav_pcm16(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let max_samples = ((u32::MAX - 36) as usize) / 2;
    let clamped_len = samples.len().min(max_samples);
    let pcm_samples = &samples[..clamped_len];

    let data_size = (clamped_len * 2) as u32;
    let riff_chunk_size = 36 + data_size;
    let num_channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let block_align: u16 = num_channels * (bits_per_sample / 8);
    let byte_rate = sample_rate.saturating_mul(u32::from(block_align));

    let mut wav = Vec::with_capacity(WAV_HEADER_LEN + clamped_len * 2);

    // RIFF header
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_chunk_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");

    // `fmt ` subchunk (16-byte PCM descriptor)
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&num_channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&bits_per_sample.to_le_bytes());

    // `data` subchunk
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_size.to_le_bytes());
    for &sample in pcm_samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }

    wav
}

/// Generates the in-memory WAV buffer for the 800 Hz countdown tick (~0.10 s decay).
///
/// Mirrors `playTickSound` in legacy `index.html`:
/// constant 800 Hz sine wave, exponential gain ramp from `0.15` to `0.00001` over `0.10 s`.
pub fn generate_tick_wav() -> Vec<u8> {
    let sample_rate_f64 = f64::from(SAMPLE_RATE);
    let sample_count = (sample_rate_f64 * TICK_DURATION_SECS).round() as usize;
    let mut samples = Vec::with_capacity(sample_count);
    let mut phase = 0.0_f64;

    for i in 0..sample_count {
        let t = i as f64 / sample_rate_f64;
        let progress = (t / TICK_DURATION_SECS).clamp(0.0, 1.0);
        let gain = exponential_ramp(TICK_INITIAL_GAIN, ENVELOPE_END_GAIN, progress);
        let sample = (phase.sin() * gain * f64::from(i16::MAX))
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        samples.push(sample);
        phase += TAU * TICK_FREQ_HZ / sample_rate_f64;
    }

    synthesize_wav_pcm16(SAMPLE_RATE, &samples)
}

/// Generates the in-memory WAV buffer for the accented final countdown bell chime (~0.28 s decay).
///
/// Combines fundamental C6 (1046.50 Hz, 0.65), warm lower body C5 (523.25 Hz, 0.25),
/// and bright sparkle G6 (1567.98 Hz, 0.10) with a 2 ms soft attack ramp and exponential
/// gain decay from `0.28` to `0.0001` over `0.28 s`.
pub fn generate_final_tick_wav() -> Vec<u8> {
    let sample_rate_f64 = f64::from(SAMPLE_RATE);
    let sample_count = (sample_rate_f64 * FINAL_TICK_DURATION_SECS).round() as usize;
    let mut samples = Vec::with_capacity(sample_count);
    let mut phase_body = 0.0_f64;
    let mut phase_fundamental = 0.0_f64;
    let mut phase_sparkle = 0.0_f64;

    for i in 0..sample_count {
        let t = i as f64 / sample_rate_f64;
        let attack = if t < FINAL_TICK_ATTACK_SECS {
            (t / FINAL_TICK_ATTACK_SECS).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let progress = (t / FINAL_TICK_DURATION_SECS).clamp(0.0, 1.0);
        let gain =
            attack * exponential_ramp(FINAL_TICK_INITIAL_GAIN, FINAL_TICK_END_GAIN, progress);
        let waveform = FINAL_TICK_FUNDAMENTAL_WEIGHT * phase_fundamental.sin()
            + FINAL_TICK_BODY_WEIGHT * phase_body.sin()
            + FINAL_TICK_SPARKLE_WEIGHT * phase_sparkle.sin();
        let sample = (waveform * gain * f64::from(i16::MAX))
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        samples.push(sample);
        phase_body += TAU * FINAL_TICK_BODY_FREQ_HZ / sample_rate_f64;
        phase_fundamental += TAU * FINAL_TICK_FUNDAMENTAL_FREQ_HZ / sample_rate_f64;
        phase_sparkle += TAU * FINAL_TICK_SPARKLE_FREQ_HZ / sample_rate_f64;
    }

    synthesize_wav_pcm16(SAMPLE_RATE, &samples)
}

/// Generates the in-memory WAV buffer for the C5 -> C6 stage break alert (~0.80 s decay).
///
/// Mirrors `playAlertSound` in legacy `index.html`:
/// sine wave gliding exponentially from 523.25 Hz (C5) to 1046.5 Hz (C6) over the first `0.10 s`,
/// holding at 1046.5 Hz thereafter, with exponential gain decay from `0.30` to `0.00001` over `0.80 s`.
pub fn generate_stage_alert_wav() -> Vec<u8> {
    let sample_rate_f64 = f64::from(SAMPLE_RATE);
    let sample_count = (sample_rate_f64 * ALERT_DURATION_SECS).round() as usize;
    let mut samples = Vec::with_capacity(sample_count);
    let mut phase = 0.0_f64;

    for i in 0..sample_count {
        let t = i as f64 / sample_rate_f64;
        let freq = if t < ALERT_GLIDE_SECS {
            let glide_progress = (t / ALERT_GLIDE_SECS).clamp(0.0, 1.0);
            exponential_ramp(ALERT_START_FREQ_HZ, ALERT_END_FREQ_HZ, glide_progress)
        } else {
            ALERT_END_FREQ_HZ
        };
        let gain_progress = (t / ALERT_DURATION_SECS).clamp(0.0, 1.0);
        let gain = exponential_ramp(ALERT_INITIAL_GAIN, ENVELOPE_END_GAIN, gain_progress);
        let sample = (phase.sin() * gain * f64::from(i16::MAX))
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        samples.push(sample);
        phase += TAU * freq / sample_rate_f64;
    }

    synthesize_wav_pcm16(SAMPLE_RATE, &samples)
}

#[inline]
fn exponential_ramp(start: f64, end: f64, progress: f64) -> f64 {
    start * (end / start).powf(progress)
}

#[cfg(target_os = "windows")]
fn play_wav_async(wav: &'static [u8]) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    use windows::core::PCWSTR;

    if wav.len() < WAV_HEADER_LEN {
        return;
    }

    // SAFETY:
    // - `wav` has `'static` lifetime (stored in a process-lifetime `OnceLock<Vec<u8>>`),
    //   so WinMM's background audio thread can safely read it after `PlaySoundW` returns.
    // - With `SND_MEMORY`, `PlaySoundW` interprets `pszsound` as a pointer to an in-memory
    //   RIFF/WAVE byte buffer rather than a UTF-16 path string.
    // - `hmod` is `None` because `SND_RESOURCE` is not specified.
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(wav.as_ptr().cast::<u16>()),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

#[cfg(not(target_os = "windows"))]
fn play_wav_async(_wav: &'static [u8]) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    fn decode_pcm_samples(wav: &[u8]) -> Vec<i16> {
        wav[WAV_HEADER_LEN..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| i16::from_le_bytes(pair))
            .collect()
    }

    fn peak_abs(samples: &[i16]) -> i32 {
        samples
            .iter()
            .map(|&s| i32::from(s).abs())
            .max()
            .unwrap_or(0)
    }

    fn count_zero_crossings(samples: &[i16]) -> usize {
        samples
            .windows(2)
            .filter(|pair| (pair[0] < 0 && pair[1] >= 0) || (pair[0] >= 0 && pair[1] < 0))
            .count()
    }

    fn assert_valid_pcm16_mono_wav_header(wav: &[u8], expected_sample_rate: u32) {
        assert!(wav.len() >= WAV_HEADER_LEN);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(read_u32_le(wav, 4) as usize, wav.len() - 8);
        assert_eq!(&wav[8..12], b"WAVE");

        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(read_u32_le(wav, 16), 16);
        assert_eq!(read_u16_le(wav, 20), 1); // PCM
        assert_eq!(read_u16_le(wav, 22), 1); // Mono
        assert_eq!(read_u32_le(wav, 24), expected_sample_rate);
        assert_eq!(read_u32_le(wav, 28), expected_sample_rate * 2);
        assert_eq!(read_u16_le(wav, 32), 2);
        assert_eq!(read_u16_le(wav, 34), 16);

        assert_eq!(&wav[36..40], b"data");
        assert_eq!(read_u32_le(wav, 40) as usize, wav.len() - WAV_HEADER_LEN);
        assert_eq!((wav.len() - WAV_HEADER_LEN) % 2, 0);
    }

    #[test]
    fn synthesize_wav_handles_empty_samples() {
        let wav = synthesize_wav_pcm16(SAMPLE_RATE, &[]);
        assert_eq!(wav.len(), WAV_HEADER_LEN);
        assert_valid_pcm16_mono_wav_header(&wav, SAMPLE_RATE);
    }

    #[test]
    fn tick_wav_has_expected_header_duration_and_decay() {
        let wav = generate_tick_wav();
        assert_valid_pcm16_mono_wav_header(&wav, SAMPLE_RATE);

        let samples = decode_pcm_samples(&wav);
        assert_eq!(samples.len(), 4_410);

        let start_peak = peak_abs(&samples[..samples.len() / 5]);
        let end_peak = peak_abs(&samples[samples.len() - samples.len() / 10..]);
        assert!(
            start_peak > 1_000,
            "tick should be audible, got {start_peak}"
        );
        assert!(
            end_peak < start_peak / 20,
            "tick should decay toward zero (start={start_peak}, end={end_peak})"
        );
        assert!(
            end_peak <= 5,
            "tick tail should approach zero, got {end_peak}"
        );
    }

    #[test]
    fn stage_alert_wav_has_expected_header_duration_decay_and_rising_pitch() {
        let wav = generate_stage_alert_wav();
        assert_valid_pcm16_mono_wav_header(&wav, SAMPLE_RATE);

        let samples = decode_pcm_samples(&wav);
        assert_eq!(samples.len(), 35_280);

        let start_peak = peak_abs(&samples[..4_410]);
        let end_peak = peak_abs(&samples[samples.len() - 4_410..]);
        assert!(
            start_peak > 5_000,
            "stage alert should be audible, got {start_peak}"
        );
        assert!(
            end_peak < start_peak / 20,
            "stage alert should decay toward zero (start={start_peak}, end={end_peak})"
        );
        assert!(
            end_peak <= 5,
            "stage alert tail should approach zero, got {end_peak}"
        );

        // Compare the initial glide window (0.00..0.10 s, 523.25 -> 1046.5 Hz)
        // against a steady post-glide window (0.10..0.20 s, 1046.5 Hz).
        let glide_crossings = count_zero_crossings(&samples[..4_410]);
        let steady_crossings = count_zero_crossings(&samples[4_410..8_820]);
        assert!(
            steady_crossings > glide_crossings,
            "expected frequency to increase after glide (glide={glide_crossings}, steady={steady_crossings})"
        );
    }

    #[test]
    fn final_tick_wav_is_distinct_heavier_and_decays_cleanly() {
        let tick_wav = generate_tick_wav();
        let final_wav = generate_final_tick_wav();
        let alert_wav = generate_stage_alert_wav();

        assert_valid_pcm16_mono_wav_header(&final_wav, SAMPLE_RATE);
        assert_ne!(
            final_wav, tick_wav,
            "final tick must be distinct from regular tick"
        );
        assert_ne!(
            final_wav, alert_wav,
            "final tick must be distinct from stage alert"
        );

        let tick_samples = decode_pcm_samples(&tick_wav);
        let final_samples = decode_pcm_samples(&final_wav);
        assert_eq!(final_samples.len(), 12_348);
        assert_eq!(
            final_samples[0], 0,
            "soft attack should start at zero to avoid click"
        );

        let tick_peak = peak_abs(&tick_samples);
        let final_peak = peak_abs(&final_samples);
        assert!(
            final_peak > tick_peak,
            "final tick should be louder/heavier than regular tick (final={final_peak}, tick={tick_peak})"
        );

        let start_peak = peak_abs(&final_samples[..final_samples.len() / 5]);
        let end_window_peak =
            peak_abs(&final_samples[final_samples.len() - final_samples.len() / 10..]);
        let tail_peak = peak_abs(&final_samples[final_samples.len() - 64..]);
        assert!(
            end_window_peak < start_peak / 20,
            "final tick should decay toward zero (start={start_peak}, end={end_window_peak})"
        );
        assert!(
            tail_peak <= 5,
            "final tick tail should approach zero, got {tail_peak}"
        );
    }

    #[test]
    fn total_cached_wav_size_stays_under_120kb() {
        let total = generate_tick_wav().len()
            + generate_final_tick_wav().len()
            + generate_stage_alert_wav().len();
        assert!(
            total < 120 * 1024,
            "expected pre-synthesized WAV buffers < 120 KiB, got {total} bytes"
        );
    }
}

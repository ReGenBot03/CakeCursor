use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::character::CharacterId;
use crate::controller::ActionSide;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundId {
    Meow1 = 0,
    Meow2 = 1,
    Meow3 = 2,
    Meow4 = 3,
    Yawn = 4,
    Pat = 5,
    Pats = 6,
    Rub = 7,
    Drop = 8,
    Fall = 9,
    Purr = 10,
    Scratch = 11,
}

const SOUND_COUNT: usize = 12;

static RAW_WAVS: [&[u8]; SOUND_COUNT] = [
    include_bytes!("../assets/sounds/meow1.wav"),
    include_bytes!("../assets/sounds/meow2.wav"),
    include_bytes!("../assets/sounds/meow3.wav"),
    include_bytes!("../assets/sounds/meow4.wav"),
    include_bytes!("../assets/sounds/yawn.wav"),
    include_bytes!("../assets/sounds/pat.wav"),
    include_bytes!("../assets/sounds/pats.wav"),
    include_bytes!("../assets/sounds/rub.wav"),
    include_bytes!("../assets/sounds/drop.wav"),
    include_bytes!("../assets/sounds/fall.wav"),
    include_bytes!("../assets/sounds/purr.wav"),
    include_bytes!("../assets/sounds/scratch.wav"),
];

impl SoundId {
    fn loop_window(self) -> Option<(f64, f64)> {
        match self {
            SoundId::Purr => Some((0.10, 3.00)),
            _ => None,
        }
    }
}

struct DecodedClip {
    samples: Vec<f32>,
    sample_rate: u32,
}

fn decode_wav_mono(bytes: &'static [u8]) -> Option<DecodedClip> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut sample_rate = 0u32;
    let mut channels = 0usize;
    let mut bits_per_sample = 0u16;
    let mut audio_format = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let sz = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        let end = pos.saturating_add(sz).min(bytes.len());
        let chunk = &bytes[pos..end];
        if id == b"fmt " && chunk.len() >= 16 {
            audio_format = u16::from_le_bytes([chunk[0], chunk[1]]);
            channels = u16::from_le_bytes([chunk[2], chunk[3]]) as usize;
            sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            bits_per_sample = u16::from_le_bytes([chunk[14], chunk[15]]);
        } else if id == b"data" {
            data_slice = Some(chunk);
        }
        // RIFF chunks are word-aligned (padded to even byte boundary)
        pos = end + (sz & 1);
    }

    if audio_format != 1 || bits_per_sample != 16 || channels == 0 || sample_rate == 0 {
        return None;
    }
    let data = data_slice?;
    let frame_bytes = channels * 2;
    let frame_count = data.len() / frame_bytes;
    if frame_count == 0 {
        return None;
    }
    let mut mono = Vec::with_capacity(frame_count);
    let inv_norm = 1.0_f32 / (32768.0_f32 * channels as f32);
    for frame in data.chunks_exact(frame_bytes) {
        let mut sum = 0.0_f32;
        for ch in frame.chunks_exact(2) {
            sum += i16::from_le_bytes([ch[0], ch[1]]) as f32;
        }
        mono.push(sum * inv_norm);
    }
    Some(DecodedClip {
        samples: mono,
        sample_rate,
    })
}

const OUT_RATE: u32 = 48_000;
const BLOCK_FRAMES: usize = 480;
const NUM_BUFFERS: usize = 5;

struct Voice {
    sound: SoundId,
    pos: f64,
    step: f64,
    gain: f32,
    target_gain: f32,
    fade_rate_per_sample: f32,
    exp_decay_mul: Option<f32>,
    stop_after_samples: Option<usize>,
    loop_range: Option<(f64, f64)>,
    is_fall_voice: bool,
    is_yawn_voice: bool,
    is_scratch_voice: bool,
}

#[derive(Default)]
struct MixerState {
    voices: Vec<Voice>,
    loops_active: [bool; 1],
}

fn loop_slot(id: SoundId) -> Option<usize> {
    match id {
        SoundId::Purr => Some(0),
        _ => None,
    }
}

#[repr(C, packed(2))]
struct WaveFormatEx {
    w_format_tag: u16,
    n_channels: u16,
    n_samples_per_sec: u32,
    n_avg_bytes_per_sec: u32,
    n_block_align: u16,
    w_bits_per_sample: u16,
    cb_size: u16,
}

#[repr(C)]
struct WaveHdr {
    lp_data: *mut u8,
    dw_buffer_length: u32,
    dw_bytes_recorded: u32,
    dw_user: usize,
    dw_flags: u32,
    dw_loops: u32,
    lp_next: *mut WaveHdr,
    reserved: usize,
}

const WAVE_FORMAT_PCM_TAG: u16 = 1;
const WAVE_MAPPER_ID: u32 = u32::MAX;
const WHDR_DONE: u32 = 0x0000_0001;
const WHDR_PREPARED: u32 = 0x0000_0002;

#[link(name = "winmm")]
extern "system" {
    fn waveOutOpen(
        phwo: *mut *mut c_void,
        u_device_id: u32,
        pwfx: *const WaveFormatEx,
        dw_callback: usize,
        dw_instance: usize,
        fdw_open: u32,
    ) -> u32;
    fn waveOutPrepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutWrite(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutUnprepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutReset(hwo: *mut c_void) -> u32;
    fn waveOutClose(hwo: *mut c_void) -> u32;
}

pub struct SoundEngine {
    clips: Arc<[Option<DecodedClip>; SOUND_COUNT]>,
    mixer: Arc<Mutex<MixerState>>,
    enabled: Arc<AtomicBool>,
    master_vol_bits: Arc<AtomicU32>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
    last_meow_at: Option<Instant>,
    last_pat_at: Option<Instant>,
    last_meow_idx: Option<usize>,
    rng_state: u64,
}

impl SoundEngine {
    pub fn new(enabled: bool, volume: f32) -> Self {
        let clips_arr: [Option<DecodedClip>; SOUND_COUNT] =
            std::array::from_fn(|i| decode_wav_mono(RAW_WAVS[i]));
        let clips = Arc::new(clips_arr);
        let mixer = Arc::new(Mutex::new(MixerState::default()));
        let enabled_flag = Arc::new(AtomicBool::new(enabled));
        let master_vol_bits = Arc::new(AtomicU32::new(volume.clamp(0.0, 1.5).to_bits()));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let clips_bg = Arc::clone(&clips);
        let mixer_bg = Arc::clone(&mixer);
        let enabled_bg = Arc::clone(&enabled_flag);
        let vol_bg = Arc::clone(&master_vol_bits);
        let stop_bg = Arc::clone(&stop_flag);

        let worker = thread::Builder::new()
            .name("cake-cursor-audio".into())
            .spawn(move || {
                run_waveout_loop(clips_bg, mixer_bg, enabled_bg, vol_bg, stop_bg);
            })
            .ok();

        let time_seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let rng_state = (0x9E37_79B9_7F4A_7C15_u64 ^ time_seed).max(1);

        Self {
            clips,
            mixer,
            enabled: enabled_flag,
            master_vol_bits,
            stop_flag,
            worker,
            last_meow_at: None,
            last_pat_at: None,
            last_meow_idx: None,
            rng_state,
        }
    }

    #[inline]
    fn next_rand01(&mut self) -> f64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        ((x >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
        if !on {
            self.hush();
        }
    }

    pub fn set_volume(&self, v: f32) {
        self.master_vol_bits
            .store(v.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }

    pub fn hush(&mut self) {
        if let Ok(mut m) = self.mixer.lock() {
            m.voices.clear();
            m.loops_active = [false; 1];
        }
    }

    fn play_once(
        &mut self,
        id: SoundId,
        rate: f64,
        vary: f64,
        gain: f32,
        is_fall: bool,
        is_yawn: bool,
        is_scratch: bool,
    ) {
        if !self.is_enabled() {
            return;
        }
        let Some(sr) = self.clips[id as usize].as_ref().map(|c| c.sample_rate) else {
            return;
        };
        let jitter = 1.0 + (self.next_rand01() - 0.5) * vary;
        let step = (sr as f64 / OUT_RATE as f64) * (rate * jitter).max(0.1);
        if let Ok(mut m) = self.mixer.lock() {
            if m.voices.len() < 24 {
                m.voices.push(Voice {
                    sound: id,
                    pos: 0.0,
                    step,
                    gain,
                    target_gain: gain,
                    fade_rate_per_sample: 0.0,
                    exp_decay_mul: None,
                    stop_after_samples: None,
                    loop_range: None,
                    is_fall_voice: is_fall,
                    is_yawn_voice: is_yawn,
                    is_scratch_voice: is_scratch,
                });
            }
        }
    }

    fn set_loop(
        &self,
        id: SoundId,
        want: bool,
        rate: f64,
        target_gain: f32,
        fade_in_sec: f64,
        fade_out_sec: f64,
    ) {
        let Some(slot) = loop_slot(id) else {
            return;
        };
        let want = want && self.is_enabled();
        let Ok(mut m) = self.mixer.lock() else {
            return;
        };
        let active = m.loops_active[slot];
        if want && !active {
            let Some(clip) = self.clips[id as usize].as_ref() else {
                return;
            };
            let Some((start_s, len_s)) = id.loop_window() else {
                return;
            };
            let sr = clip.sample_rate as f64;
            let l0 = (start_s * sr).min((clip.samples.len().saturating_sub(2)) as f64);
            let l1 = ((start_s + len_s) * sr).min(clip.samples.len() as f64);
            if l1 <= l0 + 8.0 {
                return;
            }
            let step = (sr / OUT_RATE as f64) * rate.max(0.1);
            let fade_samples = (fade_in_sec.max(0.01) * OUT_RATE as f64) as f32;
            m.loops_active[slot] = true;
            m.voices.push(Voice {
                sound: id,
                pos: l0,
                step,
                gain: 0.0001,
                target_gain,
                fade_rate_per_sample: target_gain / fade_samples,
                exp_decay_mul: None,
                stop_after_samples: None,
                loop_range: Some((l0, l1)),
                is_fall_voice: false,
                is_yawn_voice: false,
                is_scratch_voice: false,
            });
        } else if !want && active {
            m.loops_active[slot] = false;
            let tau_samples = ((fade_out_sec.max(0.02) / 3.0) * OUT_RATE as f64) as f32;
            let mul = (-1.0 / tau_samples.max(1.0)).exp();
            let stop_samples = (fade_out_sec.max(0.02) * 2.0 * OUT_RATE as f64) as usize;
            for v in &mut m.voices {
                if v.sound == id && v.loop_range.is_some() && v.stop_after_samples.is_none() {
                    v.exp_decay_mul = Some(mul);
                    v.stop_after_samples = Some(stop_samples);
                }
            }
        }
    }

    pub fn on_punch_hit(&mut self, side: ActionSide) {
        let now = Instant::now();
        if let Some(prev) = self.last_pat_at {
            if now.duration_since(prev).as_secs_f64() < 0.04 {
                return;
            }
        }
        self.last_pat_at = Some(now);
        match side {
            ActionSide::Left => self.play_once(SoundId::Pat, 1.22, 0.08, 0.44, false, false, false),
            ActionSide::Right => self.play_once(SoundId::Pat, 0.96, 0.08, 0.44, false, false, false),
            ActionSide::Both => self.play_once(SoundId::Pats, 1.00, 0.06, 0.46, false, false, false),
        }
    }

    pub fn on_toy_bump(&mut self, intensity: f32) {
        let gain = (intensity * 0.48).clamp(0.18, 0.44);
        self.play_once(SoundId::Pat, 1.08, 0.14, gain, false, false, false);
    }

    pub fn on_toy_drop(&mut self) {
        self.play_once(SoundId::Drop, 0.96, 0.10, 0.44, false, false, false);
    }

    pub fn pick_next_meow_id(&mut self) -> SoundId {
        let next = match self.last_meow_idx {
            None => ((self.next_rand01() * 4.0).floor() as usize).min(3),
            Some(prev) => {
                // Uniformly choose among the 3 remaining clips, strictly excluding the immediately previous one
                let step = 1 + ((self.next_rand01() * 3.0).floor() as usize).min(2);
                (prev + step) % 4
            }
        };
        self.last_meow_idx = Some(next);
        match next {
            0 => SoundId::Meow1,
            1 => SoundId::Meow2,
            2 => SoundId::Meow3,
            _ => SoundId::Meow4,
        }
    }

    pub fn on_meow(&mut self, loud: f64, ch: CharacterId) {
        let gain = if loud > 0.5 { 0.80 } else { 0.68 };
        let now = Instant::now();
        if let Some(prev) = self.last_meow_at {
            if now.duration_since(prev).as_secs_f64() < 0.32 {
                return;
            }
        }
        self.last_meow_at = Some(now);
        let id = self.pick_next_meow_id();
        self.play_once(id, ch.voice_rate(), 0.08, gain, false, false, false);
    }

    pub fn on_stretch_yawn(&mut self, ch: CharacterId) {
        let now = Instant::now();
        if let Some(prev) = self.last_meow_at {
            if now.duration_since(prev).as_secs_f64() < 0.35 {
                return;
            }
        }
        self.last_meow_at = Some(now);
        self.play_once(SoundId::Yawn, ch.voice_rate(), 0.06, 0.56, false, true, false);
    }

    pub fn on_scratch_squeak(&mut self) {
        // Exact 1.0x rate keeps the 2.25s 5-stroke window-wipe squeak locked to IdleScratch 0.75s..3.00s!
        self.play_once(SoundId::Scratch, 1.0, 0.0, 0.33, false, false, true);
    }

    pub fn on_state_change(&mut self, state: &str, prev: &str) {
        if state == "dragPush" || state == "toyPush" {
            self.play_once(SoundId::Rub, 1.0, 0.10, 0.42, false, false, false);
        } else if (prev == "dragPush" || prev == "toyPush") && state != "spinFall" {
            self.play_once(SoundId::Drop, 1.0, 0.10, 0.42, false, false, false);
        }
        if state == "spinFall" {
            self.play_once(SoundId::Fall, 1.0, 0.0, 0.46, true, false, false);
        } else if prev == "spinFall" {
            if let Ok(mut m) = self.mixer.lock() {
                m.voices.retain(|v| !v.is_fall_voice);
            }
        }
        if prev == "idleStretch" && state != "idleStretch" {
            if let Ok(mut m) = self.mixer.lock() {
                m.voices.retain(|v| !v.is_yawn_voice);
            }
        }
        if prev == "idleScratch" && state != "idleScratch" {
            if let Ok(mut m) = self.mixer.lock() {
                m.voices.retain(|v| !v.is_scratch_voice);
            }
        }
    }

    pub fn on_frame(&self, state: &str, ch: CharacterId) {
        let vr = ch.voice_rate();
        self.set_loop(
            SoundId::Purr,
            state == "gentleSpin" || state == "buttWiggle" || state == "bellyFlutter",
            vr,
            0.72,
            0.35,
            0.6,
        );
    }

    pub fn decoded_clip_count(&self) -> usize {
        self.clips.iter().filter(|c| c.is_some()).count()
    }
}

impl Drop for SoundEngine {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

fn run_waveout_loop(
    clips: Arc<[Option<DecodedClip>; SOUND_COUNT]>,
    mixer: Arc<Mutex<MixerState>>,
    enabled: Arc<AtomicBool>,
    master_vol_bits: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
) {
    let wfx = WaveFormatEx {
        w_format_tag: WAVE_FORMAT_PCM_TAG,
        n_channels: 2,
        n_samples_per_sec: OUT_RATE,
        n_avg_bytes_per_sec: OUT_RATE * 4,
        n_block_align: 4,
        w_bits_per_sample: 16,
        cb_size: 0,
    };
    let mut hwo: *mut c_void = null_mut();
    // SAFETY: `wfx` is a valid stack PCM `WAVEFORMATEX`, callback is 0, `hwo` owned by audio thread.
    let rc = unsafe { waveOutOpen(&mut hwo, WAVE_MAPPER_ID, &wfx, 0, 0, 0) };
    if rc != 0 || hwo.is_null() {
        return;
    }

    let hdr_size = std::mem::size_of::<WaveHdr>() as u32;
    let mut pcm_buffers: Vec<Box<[i16; BLOCK_FRAMES * 2]>> = (0..NUM_BUFFERS)
        .map(|_| Box::new([0i16; BLOCK_FRAMES * 2]))
        .collect();
    let mut headers: Vec<WaveHdr> = pcm_buffers
        .iter_mut()
        .map(|buf| WaveHdr {
            lp_data: buf.as_mut_ptr() as *mut u8,
            dw_buffer_length: (BLOCK_FRAMES * 4) as u32,
            dw_bytes_recorded: 0,
            dw_user: 0,
            dw_flags: 0,
            dw_loops: 0,
            lp_next: null_mut(),
            reserved: 0,
        })
        .collect();

    for hdr in &mut headers {
        // SAFETY: Each header points to a pinned `Box<[i16; BLOCK_FRAMES * 2]>` outliving unprepare.
        unsafe {
            if waveOutPrepareHeader(hwo, hdr as *mut WaveHdr, hdr_size) == 0 {
                let _ = waveOutWrite(hwo, hdr as *mut WaveHdr, hdr_size);
            }
        }
    }

    let mut mix_f32 = [0.0_f32; BLOCK_FRAMES];
    while !stop.load(Ordering::Relaxed) {
        let mut wrote_any = false;
        for idx in 0..NUM_BUFFERS {
            let flags = headers[idx].dw_flags;
            if (flags & WHDR_DONE) == 0 {
                continue;
            }
            wrote_any = true;
            mix_f32.fill(0.0);
            let master = if enabled.load(Ordering::Relaxed) {
                f32::from_bits(master_vol_bits.load(Ordering::Relaxed))
            } else {
                0.0
            };

            if master > 0.0001 {
                if let Ok(mut st) = mixer.lock() {
                    st.voices.retain_mut(|v| {
                        let Some(clip) = clips[v.sound as usize].as_ref() else {
                            return false;
                        };
                        let data = &clip.samples;
                        let len = data.len();
                        if len < 2 {
                            return false;
                        }
                        for out_s in &mut mix_f32 {
                            if let Some(rem) = v.stop_after_samples.as_mut() {
                                if *rem == 0 {
                                    return false;
                                }
                                *rem -= 1;
                            }
                            if let Some(mul) = v.exp_decay_mul {
                                v.gain *= mul;
                            } else if v.fade_rate_per_sample > 0.0 && v.gain < v.target_gain {
                                v.gain = (v.gain + v.fade_rate_per_sample).min(v.target_gain);
                            }
                            let i0 = v.pos.floor() as usize;
                            if i0 + 1 >= len {
                                if let Some((l0, l1)) = v.loop_range {
                                    v.pos = l0 + (v.pos - l0).rem_euclid((l1 - l0).max(1.0));
                                } else {
                                    return false;
                                }
                            }
                            let idx0 = (v.pos.floor() as usize).min(len - 2);
                            let frac = (v.pos - idx0 as f64) as f32;
                            let sample = data[idx0] + (data[idx0 + 1] - data[idx0]) * frac;
                            *out_s += sample * v.gain * master;
                            v.pos += v.step;
                            if let Some((l0, l1)) = v.loop_range {
                                if v.pos >= l1 {
                                    v.pos = l0 + (v.pos - l1).rem_euclid((l1 - l0).max(1.0));
                                }
                            } else if v.pos >= (len - 1) as f64 {
                                return false;
                            }
                        }
                        true
                    });
                }
            }

            let dst = &mut pcm_buffers[idx];
            for (i, &s) in mix_f32.iter().enumerate() {
                let q = (s.clamp(-1.0, 1.0) * 32760.0) as i16;
                dst[i * 2] = q;
                dst[i * 2 + 1] = q;
            }
            // SAFETY: Buffer `idx` has `WHDR_DONE` and remains prepared.
            unsafe {
                let _ = waveOutWrite(hwo, &mut headers[idx] as *mut WaveHdr, hdr_size);
            }
        }
        if !wrote_any {
            thread::sleep(Duration::from_millis(3));
        }
    }

    // SAFETY: Halts playback and unprepares all headers before closing.
    unsafe {
        let _ = waveOutReset(hwo);
        for hdr in &mut headers {
            if (hdr.dw_flags & WHDR_PREPARED) != 0 {
                let _ = waveOutUnprepareHeader(hwo, hdr as *mut WaveHdr, hdr_size);
            }
        }
        let _ = waveOutClose(hwo);
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

const CLSID_MMDEVICE_ENUMERATOR: Guid = Guid {
    d1: 0xBCDE_0395,
    d2: 0xE52F,
    d3: 0x467C,
    d4: [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
};
const IID_IMMDEVICE_ENUMERATOR: Guid = Guid {
    d1: 0xA956_64D2,
    d2: 0x9614,
    d3: 0x4F35,
    d4: [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
};
const IID_IAUDIO_ENDPOINT_VOLUME: Guid = Guid {
    d1: 0x5CDF_2C82,
    d2: 0x841E,
    d3: 0x4546,
    d4: [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A],
};

const COINIT_APARTMENTTHREADED: u32 = 0x2;
const CLSCTX_INPROC_SERVER: u32 = 0x1;

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pv_reserved: *const c_void, dw_coinit: u32) -> i32;
    fn CoCreateInstance(
        rclsid: *const Guid,
        p_unk_outer: *mut c_void,
        dw_cls_context: u32,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
}

#[repr(C)]
struct IUnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IMMDeviceEnumeratorVtbl {
    base: IUnknownVtbl,
    enum_audio_endpoints: usize,
    get_default_audio_endpoint:
        unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> i32,
}

#[repr(C)]
struct IMMDeviceVtbl {
    base: IUnknownVtbl,
    activate: unsafe extern "system" fn(
        *mut c_void,
        *const Guid,
        u32,
        *const c_void,
        *mut *mut c_void,
    ) -> i32,
}

#[repr(C)]
struct IAudioEndpointVolumeVtbl {
    base: IUnknownVtbl,
    register_control_change_notify: usize,
    unregister_control_change_notify: usize,
    get_channel_count: usize,
    set_master_volume_level: usize,
    set_master_volume_level_scalar: usize,
    get_master_volume_level: usize,
    get_master_volume_level_scalar: unsafe extern "system" fn(*mut c_void, *mut f32) -> i32,
    set_channel_volume_level: usize,
    set_channel_volume_level_scalar: usize,
    get_channel_volume_level: usize,
    get_channel_volume_level_scalar: usize,
    set_mute: usize,
    get_mute: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32,
}

pub struct SystemVolumeWatcher {
    endpoint_vol: *mut c_void,
    last_level: Option<f32>,
    last_muted: Option<bool>,
}

impl SystemVolumeWatcher {
    pub fn new() -> Self {
        // SAFETY: STA COM initialization and official Windows SDK WASAPI endpoint query.
        unsafe {
            let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED);
            let mut enumerator: *mut c_void = null_mut();
            let hr = CoCreateInstance(
                &CLSID_MMDEVICE_ENUMERATOR,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IMMDEVICE_ENUMERATOR,
                &mut enumerator,
            );
            if hr < 0 || enumerator.is_null() {
                return Self {
                    endpoint_vol: null_mut(),
                    last_level: None,
                    last_muted: None,
                };
            }
            let enum_vtbl = &**(enumerator as *mut *const IMMDeviceEnumeratorVtbl);
            let mut device: *mut c_void = null_mut();
            let hr_dev = (enum_vtbl.get_default_audio_endpoint)(enumerator, 0, 1, &mut device);
            (enum_vtbl.base.release)(enumerator);
            if hr_dev < 0 || device.is_null() {
                return Self {
                    endpoint_vol: null_mut(),
                    last_level: None,
                    last_muted: None,
                };
            }
            let dev_vtbl = &**(device as *mut *const IMMDeviceVtbl);
            let mut ep_vol: *mut c_void = null_mut();
            let hr_act = (dev_vtbl.activate)(
                device,
                &IID_IAUDIO_ENDPOINT_VOLUME,
                CLSCTX_INPROC_SERVER,
                null(),
                &mut ep_vol,
            );
            (dev_vtbl.base.release)(device);
            if hr_act < 0 || ep_vol.is_null() {
                return Self {
                    endpoint_vol: null_mut(),
                    last_level: None,
                    last_muted: None,
                };
            }
            let mut watcher = Self {
                endpoint_vol: ep_vol,
                last_level: None,
                last_muted: None,
            };
            let _ = watcher.poll_change();
            watcher
        }
    }

    pub fn poll_change(&mut self) -> Option<f64> {
        if self.endpoint_vol.is_null() {
            return None;
        }
        // SAFETY: `self.endpoint_vol` is a valid STA `IAudioEndpointVolume` COM pointer.
        unsafe {
            let vtbl = &**(self.endpoint_vol as *mut *const IAudioEndpointVolumeVtbl);
            let mut level = 0.0_f32;
            let mut mute_i = 0_i32;
            if (vtbl.get_master_volume_level_scalar)(self.endpoint_vol, &mut level) < 0 {
                return None;
            }
            if (vtbl.get_mute)(self.endpoint_vol, &mut mute_i) < 0 {
                return None;
            }
            let muted = mute_i != 0;
            let res = match (self.last_level, self.last_muted) {
                (Some(prev_l), Some(prev_m)) => {
                    if muted != prev_m {
                        Some(if muted { 0.0 } else { 1.0 })
                    } else if (level - prev_l).abs() >= 0.015 {
                        Some(if level > prev_l { 1.0 } else { 0.0 })
                    } else {
                        None
                    }
                }
                _ => None,
            };
            self.last_level = Some(level);
            self.last_muted = Some(muted);
            res
        }
    }
}

impl Drop for SystemVolumeWatcher {
    fn drop(&mut self) {
        if !self.endpoint_vol.is_null() {
            // SAFETY: Releases owned COM interface pointer once.
            unsafe {
                let vtbl = &**(self.endpoint_vol as *mut *const IAudioEndpointVolumeVtbl);
                (vtbl.base.release)(self.endpoint_vol);
            }
            self.endpoint_vol = null_mut();
        }
    }
}

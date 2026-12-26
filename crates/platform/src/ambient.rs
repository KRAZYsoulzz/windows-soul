//! Native WASAPI procedural focus soundscape synthesizer (Rain, Brown, Pink, Fireplace).
//! Zero audio files, zero external dependencies, and zero idle CPU when stopped.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Soundscape {
    #[default]
    Off = 0,
    Rain = 1,
    Brown = 2,
    Pink = 3,
    Fireplace = 4,
}

impl Soundscape {
    pub const ALL: &'static [Soundscape] = &[Soundscape::Off, Soundscape::Rain, Soundscape::Brown, Soundscape::Pink, Soundscape::Fireplace];
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Rain,
            2 => Self::Brown,
            3 => Self::Pink,
            4 => Self::Fireplace,
            _ => Self::Off,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Rain => "Rain",
            Self::Brown => "Brown noise",
            Self::Pink => "Pink noise",
            Self::Fireplace => "Fireplace",
        }
    }
}

static MODE: AtomicU8 = AtomicU8::new(0);
static VOL_BITS: AtomicU32 = AtomicU32::new(0x3eb3_3333); // 0.35f32
static RUNNING: AtomicBool = AtomicBool::new(false);
static LOCK: Mutex<()> = Mutex::new(());

pub fn current() -> Soundscape {
    Soundscape::from_u8(MODE.load(Relaxed))
}
pub fn volume() -> f32 {
    f32::from_bits(VOL_BITS.load(Relaxed)).clamp(0.0, 1.0)
}
pub fn set_volume(v: f32) {
    VOL_BITS.store(v.clamp(0.0, 1.0).to_bits(), Relaxed);
}

pub fn set_mode(mode: Soundscape) {
    let _guard = LOCK.lock();
    MODE.store(mode as u8, Relaxed);
    if mode == Soundscape::Off {
        return;
    }
    if !RUNNING.swap(true, Relaxed) {
        crate::util::thread("soundscape", || {
            let _ = run_loop();
            RUNNING.store(false, Relaxed);
        });
    }
}

pub fn stop() {
    MODE.store(Soundscape::Off as u8, Relaxed);
}

struct Synth {
    seed: u64,
    pink_l: [f32; 7],
    pink_r: [f32; 7],
    brown_l: f32,
    brown_r: f32,
    drop_env: f32,
    drop_pan: f32,
    crackle_env: f32,
    crackle_pan: f32,
    fade: f32,
}

impl Synth {
    fn new() -> Self {
        Self {
            seed: 0x9e37_79b9_7f4a_7c15,
            pink_l: [0.0; 7],
            pink_r: [0.0; 7],
            brown_l: 0.0,
            brown_r: 0.0,
            drop_env: 0.0,
            drop_pan: 0.5,
            crackle_env: 0.0,
            crackle_pan: 0.5,
            fade: 0.0,
        }
    }
    #[inline]
    fn rand(&mut self) -> f32 {
        // Fast xorshift64* -> [-1.0, 1.0]
        let mut x = self.seed;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.seed = x;
        let bits = x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40;
        (bits as f32 / 8_388_608.0) - 1.0
    }
    #[inline]
    fn pink(b: &mut [f32; 7], white: f32) -> f32 {
        // Paul Kellet refined 1/f filter
        b[0] = 0.99886 * b[0] + white * 0.0555179;
        b[1] = 0.99332 * b[1] + white * 0.0750759;
        b[2] = 0.96900 * b[2] + white * 0.153_852;
        b[3] = 0.86650 * b[3] + white * 0.3104856;
        b[4] = 0.55000 * b[4] + white * 0.5329522;
        b[5] = -0.7616 * b[5] - white * 0.0168980;
        let out = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + white * 0.5362;
        b[6] = white * 0.115926;
        out * 0.11
    }
    #[inline]
    fn next_stereo(&mut self, mode: Soundscape, gain: f32) -> (f32, f32) {
        let wl = self.rand();
        let wr = self.rand();
        let (l, r) = match mode {
            Soundscape::Off => (0.0, 0.0),
            Soundscape::Pink => (Self::pink(&mut self.pink_l, wl), Self::pink(&mut self.pink_r, wr)),
            Soundscape::Brown => {
                self.brown_l = (self.brown_l + wl * 0.032) * 0.985;
                self.brown_r = (self.brown_r + wr * 0.032) * 0.985;
                (self.brown_l * 1.35, self.brown_r * 1.35)
            }
            Soundscape::Rain => {
                let pl = Self::pink(&mut self.pink_l, wl) * 0.72 + wl * 0.06;
                let pr = Self::pink(&mut self.pink_r, wr) * 0.72 + wr * 0.06;
                if self.drop_env < 0.002 && wl > 0.9985 {
                    self.drop_env = 0.35 + wr.abs() * 0.35;
                    self.drop_pan = 0.2 + wr.abs() * 0.6;
                }
                let drop = self.drop_env * (wl * 0.7 + wr * 0.3);
                self.drop_env *= 0.988;
                (pl + drop * (1.0 - self.drop_pan), pr + drop * self.drop_pan)
            }
            Soundscape::Fireplace => {
                self.brown_l = (self.brown_l + wl * 0.024) * 0.99;
                self.brown_r = (self.brown_r + wr * 0.024) * 0.99;
                if self.crackle_env < 0.001 && wl > 0.9993 {
                    self.crackle_env = 0.65 + wr.abs() * 0.35;
                    self.crackle_pan = 0.15 + wr.abs() * 0.7;
                }
                let pop = self.crackle_env * wl * 0.75;
                self.crackle_env *= 0.965;
                let base_l = self.brown_l * 1.45 + Self::pink(&mut self.pink_l, wl) * 0.18;
                let base_r = self.brown_r * 1.45 + Self::pink(&mut self.pink_r, wr) * 0.18;
                (base_l + pop * (1.0 - self.crackle_pan), base_r + pop * self.crackle_pan)
            }
        };
        let target = if mode == Soundscape::Off { 0.0 } else { gain };
        self.fade += (target - self.fade) * 0.0012;
        ((l * self.fade).clamp(-0.95, 0.95), (r * self.fade).clamp(-0.95, 0.95))
    }
}

fn run_loop() -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let fmt_ptr = client.GetMixFormat()?;
        let fmt = *fmt_ptr;
        let channels = fmt.nChannels.max(1) as usize;
        let bits = fmt.wBitsPerSample;
        let is_float = fmt.wFormatTag == 3 || (fmt.wFormatTag == 0xFFFE && bits == 32);
        // 100ms shared-mode ring buffer (100ns units = 1_000_000)
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, fmt_ptr, None)?;
        CoTaskMemFree(Some(fmt_ptr as _));
        let frames_total = client.GetBufferSize()?;
        let render: IAudioRenderClient = client.GetService()?;
        let mut synth = Synth::new();
        client.Start()?;

        loop {
            let mode = current();
            if mode == Soundscape::Off && synth.fade < 0.001 {
                break;
            }
            let pad = client.GetCurrentPadding()?;
            let avail = frames_total.saturating_sub(pad);
            if avail > 0 {
                let buf = render.GetBuffer(avail)?;
                let gain = volume() * 0.55;
                if is_float && bits == 32 {
                    let out = std::slice::from_raw_parts_mut(buf as *mut f32, avail as usize * channels);
                    for frame in out.chunks_exact_mut(channels) {
                        let (l, r) = synth.next_stereo(mode, gain);
                        frame[0] = l;
                        if channels > 1 {
                            frame[1] = r;
                        }
                        for ch in frame.iter_mut().skip(2) {
                            *ch = (l + r) * 0.5;
                        }
                    }
                } else if bits == 16 {
                    let out = std::slice::from_raw_parts_mut(buf as *mut i16, avail as usize * channels);
                    for frame in out.chunks_exact_mut(channels) {
                        let (l, r) = synth.next_stereo(mode, gain);
                        frame[0] = (l * 32767.0) as i16;
                        if channels > 1 {
                            frame[1] = (r * 32767.0) as i16;
                        }
                    }
                }
                render.ReleaseBuffer(avail, 0)?;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = client.Stop();
        CoUninitialize();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synth_produces_bounded_stereo_samples() {
        let mut s = Synth::new();
        for mode in [Soundscape::Rain, Soundscape::Brown, Soundscape::Pink, Soundscape::Fireplace] {
            let mut energy = 0.0f32;
            for _ in 0..2000 {
                let (l, r) = s.next_stereo(mode, 0.5);
                assert!(l.is_finite() && r.is_finite() && l.abs() <= 1.0 && r.abs() <= 1.0);
                energy += l * l + r * r;
            }
            assert!(energy > 0.01, "mode {mode:?} was silent");
        }
    }
}

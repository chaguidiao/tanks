//! Sound effects, synthesised at start-up (TODO J4): no recorded assets, so nothing to license.
//! Restrained, as the visual style is: radio squelch and the press-to-talk click, distant gunfire
//! and artillery bursts heard from where the map is centred. Samples are 22 050 Hz mono, 16-bit.

pub const RATE: u32 = 22_050;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sfx {
    /// Squelch tail and key click: an incoming radio message.
    Radio,
    /// A tank gun, heard at a distance.
    Gun,
    /// An artillery burst, at a distance.
    Burst,
    /// Small arms or a machine gun burst, at a distance.
    SmallArms,
    /// UI confirmation tick.
    Tick,
}

impl Sfx {
    pub const ALL: [Sfx; 5] = [Sfx::Radio, Sfx::Gun, Sfx::Burst, Sfx::SmallArms, Sfx::Tick];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// Deterministic white noise (the client may use any source; a fixed one keeps sounds identical).
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// One-pole low-pass over a buffer.
fn lowpass(v: &mut [f32], cutoff_hz: f32) {
    let a = 1.0 - (-2.0 * std::f32::consts::PI * cutoff_hz / RATE as f32).exp();
    let mut y = 0.0;
    for x in v.iter_mut() {
        y += a * (*x - y);
        *x = y;
    }
}

fn secs(s: f32) -> usize {
    (s * RATE as f32) as usize
}

pub fn synth(s: Sfx) -> Vec<i16> {
    let mut n = Noise(0x9e37_79b9 ^ (s.index() as u32 * 7919));
    let mut v: Vec<f32> = match s {
        Sfx::Radio => {
            // 0.25 s of band-limited hiss decaying, ended by a short click.
            let len = secs(0.3);
            let mut v: Vec<f32> = (0..len).map(|_| n.next()).collect();
            lowpass(&mut v, 3000.0);
            for (i, x) in v.iter_mut().enumerate() {
                let t = i as f32 / len as f32;
                *x *= 0.35 * (1.0 - t).powf(1.5);
            }
            for i in 0..secs(0.006) {
                let k = len - secs(0.02) + i;
                v[k] += if i % 20 < 10 { 0.5 } else { -0.5 };
            }
            v
        }
        Sfx::Gun => {
            // A deep thump with a rolling tail: low-passed noise, fast attack, slow decay.
            let len = secs(1.4);
            let mut v: Vec<f32> = (0..len).map(|_| n.next()).collect();
            lowpass(&mut v, 260.0);
            lowpass(&mut v, 260.0);
            for (i, x) in v.iter_mut().enumerate() {
                let t = i as f32 / RATE as f32;
                *x *= 6.0 * (-t * 3.2).exp() * (1.0 - (-t * 200.0).exp());
            }
            v
        }
        Sfx::Burst => {
            let len = secs(1.8);
            let mut v: Vec<f32> = (0..len).map(|_| n.next()).collect();
            lowpass(&mut v, 180.0);
            lowpass(&mut v, 400.0);
            for (i, x) in v.iter_mut().enumerate() {
                let t = i as f32 / RATE as f32;
                *x *= 7.0 * (-t * 2.4).exp() * (1.0 - (-t * 120.0).exp());
            }
            v
        }
        Sfx::SmallArms => {
            // Five muffled cracks.
            let len = secs(0.7);
            let mut v = vec![0.0f32; len];
            for shot in 0..5 {
                let at = shot * secs(0.11);
                for i in 0..secs(0.05) {
                    if at + i < len {
                        let t = i as f32 / RATE as f32;
                        v[at + i] += n.next() * (-t * 90.0).exp();
                    }
                }
            }
            lowpass(&mut v, 1500.0);
            v.iter_mut().for_each(|x| *x *= 1.2);
            v
        }
        Sfx::Tick => (0..secs(0.03))
            .map(|i| {
                let t = i as f32 / RATE as f32;
                (2.0 * std::f32::consts::PI * 1800.0 * t).sin() * 0.25 * (-t * 150.0).exp()
            })
            .collect(),
    };
    for x in v.iter_mut() {
        *x = x.clamp(-1.0, 1.0);
    }
    v.into_iter().map(|x| (x * 30_000.0) as i16).collect()
}

/// A RIFF/WAVE file in memory (PCM, mono, 16-bit), as raylib loads sounds from memory.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

/// Loudness of a sound heard `d` metres from where the map is centred (0..1).
pub fn at_distance(d: f64, reach_m: f64) -> f32 {
    (1.0 - d / reach_m).clamp(0.0, 1.0).powf(1.5) as f32
}

/// Optional menu music (TODO V4), synthesised like the effects: a slow, quiet loop of soft pad
/// chords over a wind of filtered noise, in D minor (Dm, B flat, F, C; 12 s each, 48 s in all).
/// The loop ends where it starts, so it repeats without a seam.
pub fn menu_music() -> Vec<i16> {
    let chord_s = 12.0f32;
    let chords: [[f32; 4]; 4] = [
        [73.42, 146.83, 174.61, 220.00], // D2, D3, F3, A3
        [58.27, 116.54, 146.83, 174.61], // B flat 1, B flat 2, D3, F3
        [87.31, 130.81, 174.61, 220.00], // F2, C3, F3, A3
        [65.41, 130.81, 164.81, 196.00], // C2, C3, E3, G3
    ];
    let len = secs(chord_s * chords.len() as f32);
    let mut v = vec![0.0f32; len];
    let tau = std::f32::consts::TAU;
    for (ci, chord) in chords.iter().enumerate() {
        let start = ci as f32 * chord_s;
        for (k, &f) in chord.iter().enumerate() {
            // Two slightly detuned sines per note, faded in and out over 3 s, overlapping the
            // next chord by 3 s (wrapping round to the start for the last one).
            for detune in [-0.0025f32, 0.0025] {
                let freq = f * (1.0 + detune);
                let amp = if k == 0 { 0.16 } else { 0.10 };
                let n = secs(chord_s + 3.0);
                for i in 0..n {
                    let t = i as f32 / RATE as f32;
                    let env = (t / 3.0).min(1.0) * ((chord_s + 3.0 - t) / 3.0).clamp(0.0, 1.0);
                    let idx = (secs(start) + i) % len;
                    v[idx] += amp * env * (tau * freq * t + k as f32).sin();
                }
            }
        }
    }
    // Wind: low-passed noise with a slow swell, the same at both ends of the loop.
    let mut n = Noise(0x5eed_1985);
    let mut wind: Vec<f32> = (0..len).map(|_| n.next()).collect();
    lowpass(&mut wind, 220.0);
    lowpass(&mut wind, 220.0);
    for (i, x) in v.iter_mut().enumerate() {
        let t = i as f32 / len as f32;
        let swell = 0.5 + 0.5 * (tau * 2.0 * t).sin();
        *x += wind[i] * 0.6 * (0.4 + 0.6 * swell);
    }
    lowpass(&mut v, 1800.0);
    // The filters start from silence: fade both ends over half a second so the loop joins
    // without a click.
    let fade = secs(0.5);
    for i in 0..fade {
        let g = i as f32 / fade as f32;
        v[i] *= g;
        v[len - 1 - i] *= g;
    }
    let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs())).max(1e-6);
    v.iter().map(|x| (x / peak * 0.5 * i16::MAX as f32) as i16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_short_bounded_and_audible() {
        for s in Sfx::ALL {
            let v = synth(s);
            assert!(!v.is_empty() && v.len() < secs(2.0), "{s:?}");
            let peak = v.iter().map(|x| x.unsigned_abs()).max().unwrap();
            assert!(peak > 2_000, "{s:?} peak {peak}");
        }
        let w = wav(&synth(Sfx::Tick));
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + synth(Sfx::Tick).len() * 2);
    }
    #[test]
    fn the_menu_music_loops_quietly_without_a_seam() {
        let m = menu_music();
        assert_eq!(m.len(), secs(48.0));
        let peak = m.iter().map(|x| x.unsigned_abs()).max().unwrap();
        assert!(peak <= i16::MAX as u16 / 2 + 1, "{peak}");
        // The last and first samples are close: the loop does not click.
        let jump = (m[m.len() - 1] as i32 - m[0] as i32).abs();
        assert!(jump < 2000, "{jump}");
    }
}

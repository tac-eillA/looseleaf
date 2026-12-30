//! Optional high-pass and soft noise gate, applied once to the capture stream
//! so both live recognition and the finished WAV use the same audio.
#[derive(Default)]
pub(super) struct NoiseFilter {
    low_byte: Option<u8>,
    dc: f32,
    envelope: f32,
    gain: f32,
}

impl NoiseFilter {
    pub(super) fn process(&mut self, bytes: &mut Vec<u8>) {
        // Unix recorder reads can split an s16 sample across packets.
        if let Some(low) = self.low_byte.take() {
            bytes.insert(0, low);
        }
        if !bytes.len().is_multiple_of(2) {
            self.low_byte = bytes.pop();
        }
        for pair in bytes.as_chunks_mut::<2>().0 {
            let sample = i16::from_le_bytes(*pair) as f32;
            // At 16 kHz the one-pole high pass rolls off below ~70 Hz.
            self.dc += 0.027 * (sample - self.dc);
            let voice = sample - self.dc;
            // Peak detector with a ~60 ms release, soft knee between
            // -48 and -38 dBFS, ~1 ms opening and ~12 ms closing.
            self.envelope = (self.envelope * 0.999).max(voice.abs());
            let target = ((self.envelope - 128.) / 288.).clamp(0., 1.);
            self.gain += (target - self.gain) * if target > self.gain { 0.06 } else { 0.005 };
            *pair = ((voice * self.gain).round() as i16).to_le_bytes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attenuates_background_and_preserves_voice_across_split_samples() {
        let samples: Vec<u8> = (0..8000)
            .flat_map(|i| {
                let peak = if i < 2000 { 70. } else { 6000. };
                ((peak * (i as f32 * 0.18).sin()) as i16).to_le_bytes()
            })
            .collect();
        let mut together = samples.clone();
        NoiseFilter::default().process(&mut together);
        let mut filter = NoiseFilter::default();
        let pieces: Vec<u8> = samples
            .chunks(17)
            .flat_map(|part| {
                let mut bytes = part.to_vec();
                filter.process(&mut bytes);
                bytes
            })
            .collect();
        assert_eq!(pieces, together);
        assert_eq!(pieces.len(), samples.len());
        assert!(pieces[..4000].iter().all(|b| *b == 0));
        assert!(
            pieces[8000..]
                .as_chunks::<2>()
                .0
                .iter()
                .any(|c| i16::from_le_bytes(*c) > 5000)
        );
    }
}

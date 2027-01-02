//! From a decoded codeword to the call's audio: the one way a digital voice decoder vocodes a
//! frame and says what it was ([`TrackerOut::Audio`]). (TETRA's has a codec of its own:
//! [`crate::tetra::voice`].) Which frames count as bad is the frame's own answer
//! ([`VoiceFrame::bad`]), so no decoder counts them.

use super::frames::{AirBits, Codec, VoiceFrame};
use super::voice::TrackerOut;
use crate::mbe::{self, Kind, FRAME_SAMPLES};

/// What's known of a codeword besides its bits.
#[derive(Default)]
pub struct Sent {
    /// IMBE: the bit errors corrected in u0.
    pub e0: u32,
    /// Those in all of it.
    pub errs: u32,
    /// Not to be taken for voice: repeated, then muted.
    pub erased: bool,
    /// Frames before it that never arrived ([`VoiceFrame::lost`]).
    pub lost: u32,
    /// Its bits as they came.
    pub air: AirBits,
}

/// A voice channel's (or slot's) vocoder.
pub struct Vocoder(mbe::Decoder);

impl Vocoder {
    /// Its noise from `rng`, its voice as `sound` plays it.
    pub fn new(rng: mbe::Rng, sound: mbe::Sound) -> Vocoder {
        Vocoder(mbe::Decoder::new(rng, sound))
    }

    /// Error counts come from hard-decision FEC ([`mbe::Decoder::hard_fec`]).
    pub fn hard_fec(mut self) -> Vocoder {
        self.0.hard_fec();
        self
    }

    /// What comes next goes on from nothing before it.
    pub fn reset(&mut self) {
        self.0.reset();
    }

    /// An IMBE frame, decrypted if it was encrypted.
    pub fn imbe(&mut self, bits: &[u8; 88], s: Sent) -> TrackerOut {
        let mut buf = [0f32; FRAME_SAMPLES];
        let kind = self.0.imbe(bits, s.e0, s.errs, s.erased, &mut buf);
        self.out(Codec::Imbe, bits, s, kind, buf)
    }

    /// An AMBE+2 frame, decrypted if it was encrypted. (An erased one is its bits' errors to the vocoder: too many.)
    pub fn ambe(&mut self, bits: &[u8; 49], s: Sent) -> TrackerOut {
        let mut buf = [0f32; FRAME_SAMPLES];
        let kind = self.0.ambe(bits, s.errs, &mut buf);
        self.out(Codec::Ambe, bits, s, kind, buf)
    }

    fn out(&self, codec: Codec, bits: &[u8], s: Sent, kind: Kind, mut buf: [f32; FRAME_SAMPLES]) -> TrackerOut {
        mbe::to_limited(&mut buf);
        let Sent { e0, errs, erased, lost, air } = s;
        TrackerOut::Audio(buf.to_vec(), VoiceFrame { codec, bits: bits.to_vec(), e0, errs, erased, kind, tone: self.0.tone_played(kind), lost: Some(lost), air: Some(air) })
    }
}

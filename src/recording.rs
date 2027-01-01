/*
    Copyright (C) 2026 The AiQuokkaWannabe Authors <https://github.com/ai-quokka-wannabe/link>

    This program is free software: you can redistribute it and/or modify it under the terms of
    the GNU General Public License as published by the Free Software Foundation, either version
    3 of the License, or (at your option) any later version.

    This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY;
    without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
    See the GNU General Public License for more details.

    You should have received a copy of the GNU General Public License along with this program.
    If not, see <https://www.gnu.org/licenses/>.
*/

//! A client whose socket is a file: a Disk.
//!
//! The owner named it (2026-08-22): in Tron a program's identity disc holds everything it has
//! done and seen, and this file holds everything the world said - so a recording is a *Disk*
//! (`.disk`), and the program that reads Disks back, replays them and checks them is *Clu*.
//!
//! The state log the topology owes (TOPOLOGY.md § The protocol, "two logs on the server") is
//! not a second encoder: it is this library's own frames written to a file by a *recording* —
//! a server-held end with no peer, fed by the same per-subscriber send loop as every citizen —
//! and read back by a *replay* — a client-held end whose `poll` reads the file. A replay viewer
//! is therefore a spectator that opened a recording instead of dialling a world, and a
//! recording keeps working across simulation changes because it holds what was *said*, never
//! how it was computed. One encoder, one framing, one fingerprint check, in the one place they
//! cannot drift.
//!
//! The file opens with a header naming the wire it speaks and the world it was made in, because
//! a recording that cannot say which contract it carries is unreadable after the first protocol
//! change; then the frames, exactly as they went out, in order.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::codec::{EncodeError, Message, decode};
use crate::protocol::PROTOCOL_VERSION;
use crate::transport::{FrameReader, TransportError, WriteBuffer, recorded_fingerprint};

/// The recording file's opening bytes: the format and its revision, so a file of another shape
/// refuses at the door rather than decoding as frames. Revision 2 (protocol v13) appends the
/// world's reflection attenuation to the header.
pub const RECORDING_MAGIC: [u8; 8] = *b"DISK\0\0\0\x02";

/// The recording header, in the order it is written: what the file speaks, where it began.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RecordingHeader {
    pub protocol_version: u32,
    pub fingerprint: [u8; 32],
    pub world_fingerprint: u64,
    pub start_tick: u64,
    pub nominal_dt_seconds: f32,
    pub start_unix_seconds: u64,
    /// The world's reflection attenuation, as the WELCOME states it (protocol v13): a replay
    /// hands it back in the WELCOME it fills, so a replayed world looks and sounds as it did.
    pub reflection_attenuation: f32,
}

const HEADER_BYTES: usize = 8 + 4 + 32 + 8 + 8 + 4 + 8 + 4;

impl RecordingHeader {
    fn write_to(&self, sink: &mut impl Write) -> std::io::Result<()> {
        sink.write_all(&RECORDING_MAGIC)?;
        sink.write_all(&self.protocol_version.to_le_bytes())?;
        sink.write_all(&self.fingerprint)?;
        sink.write_all(&self.world_fingerprint.to_le_bytes())?;
        sink.write_all(&self.start_tick.to_le_bytes())?;
        sink.write_all(&self.nominal_dt_seconds.to_le_bytes())?;
        sink.write_all(&self.start_unix_seconds.to_le_bytes())?;
        sink.write_all(&self.reflection_attenuation.to_le_bytes())
    }

    fn read_from(source: &mut impl Read) -> Result<RecordingHeader, TransportError> {
        let mut bytes = [0u8; HEADER_BYTES];
        let mut filled = 0;
        while filled < bytes.len() {
            match source.read(&mut bytes[filled..]) {
                Ok(0) => return Err(TransportError::Garbled("a recording shorter than its own header")),
                Ok(read) => filled += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        if bytes[..8] != RECORDING_MAGIC {
            return Err(TransportError::Garbled("not a recording: the magic is wrong"));
        }
        let u32_at = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let u64_at = |at: usize| {
            let mut raw = [0u8; 8];
            raw.copy_from_slice(&bytes[at..at + 8]);
            u64::from_le_bytes(raw)
        };
        let mut fingerprint = [0u8; 32];
        fingerprint.copy_from_slice(&bytes[12..44]);
        let nominal_dt_seconds = f32::from_le_bytes([bytes[60], bytes[61], bytes[62], bytes[63]]);
        if !nominal_dt_seconds.is_finite() {
            return Err(TransportError::Garbled("a recording whose tick length is not finite"));
        }
        let reflection_attenuation = f32::from_le_bytes([bytes[72], bytes[73], bytes[74], bytes[75]]);
        if !is_reflection_attenuation(reflection_attenuation) {
            return Err(TransportError::Garbled("a recording whose reflection attenuation is not a fraction in [0, 1]"));
        }
        Ok(RecordingHeader {
            protocol_version: u32_at(8),
            fingerprint,
            world_fingerprint: u64_at(44),
            start_tick: u64_at(52),
            nominal_dt_seconds,
            start_unix_seconds: u64_at(64),
            reflection_attenuation,
        })
    }
}

/// The WELCOME's rule for the reflection attenuation, held by the Disk too: finite, in `[0, 1]`.
fn is_reflection_attenuation(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

/// The judgement every Disk path passes before a file is touched: it names a `.disk`, and it
/// never climbs - no `..` component - so a path handed across the ABI can reach only where the
/// caller's own working directory or absolute root says. The operator chooses the path; this
/// rule makes a typo a refusal rather than a file somewhere surprising.
fn judged_path(path: &Path) -> Result<&Path, TransportError> {
    if path.extension().and_then(|extension| extension.to_str()) != Some("disk") {
        return Err(TransportError::Refused {
            reason: "link: a Disk is named with the .disk extension".to_string(),
        });
    }
    if path.components().any(|component| matches!(component, std::path::Component::ParentDir)) {
        return Err(TransportError::Refused {
            reason: "link: a Disk path never climbs - no .. component".to_string(),
        });
    }
    Ok(path)
}

/// A server-held end with no peer: everything queued is written to the file on flush, exactly
/// as it would have gone down a socket.
pub struct Recorder {
    file: BufWriter<File>,
    writer: WriteBuffer,
    bytes_written: u64,
}

impl Recorder {
    /// Create the file and write its header. The fingerprint is this build's own; the world
    /// fingerprint, the start and the reflection attenuation are the caller's, as a WELCOME's
    /// would be - and both floats are judged as the codec judges a WELCOME's, before the
    /// file is touched.
    pub fn create(
        path: &Path,
        world_fingerprint: u64,
        start_tick: u64,
        nominal_dt_seconds: f32,
        reflection_attenuation: f32,
        start_unix_seconds: u64,
    ) -> Result<Recorder, TransportError> {
        let path = judged_path(path)?;
        if !nominal_dt_seconds.is_finite() {
            return Err(TransportError::Refused {
                reason: "link: a Disk's tick length must be finite".to_string(),
            });
        }
        if !is_reflection_attenuation(reflection_attenuation) {
            return Err(TransportError::Refused {
                reason: "link: a Disk's reflection attenuation is a fraction in [0, 1]".to_string(),
            });
        }
        let mut file = BufWriter::new(File::create(path)?);
        let header = RecordingHeader {
            protocol_version: PROTOCOL_VERSION,
            fingerprint: recorded_fingerprint(),
            world_fingerprint,
            start_tick,
            nominal_dt_seconds,
            start_unix_seconds,
            reflection_attenuation,
        };
        header.write_to(&mut file)?;
        file.flush()?;
        Ok(Recorder {
            file,
            writer: WriteBuffer::new(),
            bytes_written: HEADER_BYTES as u64,
        })
    }

    /// Stage a message, refusing exactly what the codec refuses. A file has no peer, so no
    /// direction rule applies: the caller records what it chooses to.
    pub fn queue(&mut self, message: &Message) -> Result<(), EncodeError> {
        self.writer.queue(message)
    }

    /// Write everything queued. Always everything: a file never says "later".
    pub fn flush(&mut self) -> Result<bool, TransportError> {
        let before = self.writer.pending_bytes();
        let result = self.writer.flush_into(&mut self.file);
        // What actually left, error or not - a rotation reads this, and a short write that
        // failed still wrote.
        self.bytes_written += (before - self.writer.pending_bytes()) as u64;
        let done = result?;
        self.file.flush()?;
        Ok(done)
    }

    /// Bytes on disk so far, header included - what a rotation policy reads.
    #[must_use]
    pub fn bytes_written(&self) -> u64 {
        self.bytes_written
    }

    /// Write the farewell and close: a recording ends with BYE as a world does, so a replay
    /// reaching it knows the world ended rather than the file being cut.
    pub fn close(mut self) {
        let _ = self.writer.queue(&Message::Bye);
        let _ = self.writer.flush_into(&mut self.file);
        let _ = self.file.flush();
    }
}

/// A client-held end whose socket is a file: `poll` yields the recorded frames in order, and the
/// end of the file is the peer closing.
pub struct Replayer {
    file: BufReader<File>,
    reader: FrameReader,
    header: RecordingHeader,
}

impl Replayer {
    /// Open a recording and judge its header as a handshake is judged: the wrong magic is
    /// garbled, another contract is refused naming both versions, and another world is refused
    /// naming both fingerprints - the same words a server would use, because a replay viewer is
    /// a client and deserves the same refusals.
    pub fn open(path: &Path, world_fingerprint: u64) -> Result<Replayer, TransportError> {
        let mut file = BufReader::new(File::open(judged_path(path)?)?);
        let header = RecordingHeader::read_from(&mut file)?;
        if header.protocol_version != PROTOCOL_VERSION || header.fingerprint != recorded_fingerprint() {
            return Err(TransportError::Refused {
                reason: if header.protocol_version == PROTOCOL_VERSION {
                    "link: this recording was made with a modified lnk_protocol.h at the same version - one of us carries a modified header".to_string()
                } else {
                    format!(
                        "link: this recording speaks protocol version {} and this build speaks version {PROTOCOL_VERSION}",
                        header.protocol_version
                    )
                },
            });
        }
        if header.world_fingerprint != world_fingerprint {
            return Err(TransportError::Refused {
                reason: format!(
                    "link: this recording was made in a different world - world fingerprint {:016X} there, {world_fingerprint:016X} here - replay it with the world it was made in",
                    header.world_fingerprint
                ),
            });
        }
        Ok(Replayer {
            file,
            reader: FrameReader::new(),
            header,
        })
    }

    /// The header the recording opened with: the contract, the world and where it began.
    #[must_use]
    pub fn header(&self) -> &RecordingHeader {
        &self.header
    }

    /// The next recorded frame, decoded and judged exactly as a socket's would be. The end of
    /// the file is [`TransportError::PeerClosed`]: the recording is over.
    pub fn poll(&mut self) -> Result<Option<Message>, TransportError> {
        match self.reader.pump(&mut self.file)? {
            None => Ok(None),
            Some((type_byte, payload)) => Ok(Some(decode(type_byte, &payload).map_err(TransportError::Frame)?)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{CreatureState, TickStateHeader, Welcome};

    fn scratch(name: &str) -> crate::scratch::Scratch {
        crate::scratch::scratch(&format!("link-disk-test-{name}.disk"))
    }

    #[test]
    fn a_recording_replays_what_was_said_in_order_and_ends_with_bye() {
        let path = scratch("roundtrip");
        let mut recorder = Recorder::create(&path, 0xABCD, 100, 0.031_25, 0.75, 1_700_000_000).expect("create");
        recorder
            .queue(&Message::Welcome(Welcome {
                current_tick: 100,
                nominal_dt_seconds: 0.031_25,
                client_id: 0,
                world_fingerprint: 0xABCD,
                reflection_attenuation: 0.9,
                reserved0: [0; 4],
            }))
            .expect("queue");
        recorder
            .queue(&Message::TickState {
                header: TickStateHeader {
                    tick: 101,
                    creature_count: 1,
                    food_count: 0,
                },
                states: vec![CreatureState {
                    creature_id: 7,
                    position: [1.0, 2.0, 3.0],
                    yaw: 0.5,
                    pitch: 0.0,
                    velocity: [0.0; 3],
                    yaw_rate: 0.0,
                    vocalisation: 0.0,
                    segment_count: 1,
                    segments: [crate::protocol::SegmentPose::default(); crate::protocol::TRAILING_SEGMENTS_MAX],
                }],
                foods: Vec::new(),
            })
            .expect("queue");
        assert!(recorder.flush().expect("flush"));
        assert!(recorder.bytes_written() > HEADER_BYTES as u64);
        recorder.close();

        let mut replay = Replayer::open(&path, 0xABCD).expect("open");
        assert_eq!(replay.header().start_tick, 100);
        assert_eq!(replay.header().protocol_version, PROTOCOL_VERSION);
        assert_eq!(
            replay.header().reflection_attenuation.to_bits(),
            0.75f32.to_bits(),
            "the header keeps the world's attenuation"
        );
        match replay.poll() {
            Ok(Some(Message::Welcome(welcome))) => assert_eq!(welcome.reflection_attenuation.to_bits(), 0.9f32.to_bits()),
            other => panic!("expected the WELCOME, got {other:?}"),
        }
        match replay.poll() {
            Ok(Some(Message::TickState { header, states, .. })) => {
                assert_eq!(header.tick, 101);
                assert_eq!(states[0].creature_id, 7);
            }
            other => panic!("expected the tick, got {other:?}"),
        }
        assert!(matches!(replay.poll(), Ok(Some(Message::Bye))));
        assert!(matches!(replay.poll(), Err(TransportError::PeerClosed)), "the end of the file is the peer closing");
    }

    #[test]
    fn a_disk_path_must_be_a_disk_and_must_not_climb() {
        let climbing = std::path::PathBuf::from("../somewhere/else.disk");
        assert!(matches!(Recorder::create(&climbing, 1, 0, 0.031_25, 0.9, 0), Err(TransportError::Refused { .. })));
        assert!(matches!(Replayer::open(&climbing, 1), Err(TransportError::Refused { .. })));
        let not_a_disk = crate::scratch::scratch("link-not-a-disk.txt");
        assert!(matches!(Recorder::create(&not_a_disk, 1, 0, 0.031_25, 0.9, 0), Err(TransportError::Refused { .. })));
        assert!(!not_a_disk.exists(), "a refused path is never touched");
    }

    #[test]
    fn a_disk_refuses_a_non_finite_tick_length_before_it_replaces_a_file() {
        let path = scratch("tick-length");
        std::fs::write(&path, b"keep me").expect("write");
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(matches!(Recorder::create(&path, 1, 0, bad, 0.9, 0), Err(TransportError::Refused { .. })));
            assert_eq!(std::fs::read(&path).expect("untouched"), b"keep me");
        }
    }

    #[test]
    fn a_disk_refuses_a_non_finite_tick_length_on_replay() {
        let path = scratch("tick-length-replay");
        Recorder::create(&path, 1, 0, 0.031_25, 0.9, 0).expect("create").close();
        let mut bytes = std::fs::read(&path).expect("read");
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            bytes[60..64].copy_from_slice(&bad.to_le_bytes());
            std::fs::write(&path, &bytes).expect("write");
            assert!(matches!(Replayer::open(&path, 1), Err(TransportError::Garbled(words)) if words.contains("tick length")));
        }
    }

    #[test]
    fn a_disk_refuses_a_reflection_attenuation_that_is_not_a_fraction_both_ways() {
        let path = scratch("attenuation");
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 1.01] {
            assert!(
                matches!(Recorder::create(&path, 1, 0, 0.031_25, bad, 0), Err(TransportError::Refused { .. })),
                "{bad} is not a reflection attenuation"
            );
            assert!(!path.exists(), "a refused Disk is never created");
        }
        for good in [0.0, 0.9, 1.0] {
            Recorder::create(&path, 1, 0, 0.031_25, good, 0).expect("a fraction opens").close();
            let replay = Replayer::open(&path, 1).expect("open");
            assert_eq!(replay.header().reflection_attenuation.to_bits(), f32::to_bits(good));
        }
        // A header written by hand with a value no recorder would write is garbled on the way in.
        let header = RecordingHeader {
            protocol_version: PROTOCOL_VERSION,
            fingerprint: recorded_fingerprint(),
            world_fingerprint: 1,
            start_tick: 0,
            nominal_dt_seconds: 0.031_25,
            start_unix_seconds: 0,
            reflection_attenuation: f32::NAN,
        };
        let mut bytes = Vec::new();
        header.write_to(&mut bytes).expect("a header into memory");
        std::fs::write(&path, bytes).expect("write");
        assert!(matches!(Replayer::open(&path, 1), Err(TransportError::Garbled(words)) if words.contains("reflection attenuation")));
    }

    #[test]
    fn another_world_and_a_wrong_magic_are_refused_in_words() {
        let path = scratch("refusals");
        Recorder::create(&path, 1, 0, 0.031_25, 0.9, 0).expect("create").close();
        match Replayer::open(&path, 2) {
            Err(TransportError::Refused { reason }) => assert!(reason.contains("different world"), "{reason}"),
            other => panic!("expected a worded refusal, got {:?}", other.err()),
        }
        // A whole header's worth of bytes, so it is the magic that refuses and not the length.
        std::fs::write(&path, [b'x'; HEADER_BYTES]).expect("write");
        assert!(matches!(Replayer::open(&path, 1), Err(TransportError::Garbled(words)) if words.contains("magic")));
        std::fs::write(&path, b"short").expect("write");
        assert!(matches!(Replayer::open(&path, 1), Err(TransportError::Garbled(words)) if words.contains("shorter")));
    }

    #[test]
    fn another_contract_is_refused_naming_both_versions_or_the_modified_header() {
        let path = scratch("contracts");
        let write = |protocol_version: u32, fingerprint: [u8; 32]| {
            let header = RecordingHeader {
                protocol_version,
                fingerprint,
                world_fingerprint: 1,
                start_tick: 0,
                nominal_dt_seconds: 0.031_25,
                start_unix_seconds: 0,
                reflection_attenuation: 0.9,
            };
            let mut bytes = Vec::new();
            header.write_to(&mut bytes).expect("a header into memory");
            assert_eq!(bytes.len(), HEADER_BYTES, "the header is exactly the bytes it is read back as");
            std::fs::write(&path, bytes).expect("write");
        };
        let mut other = recorded_fingerprint();
        other[0] ^= 0xFF;

        write(PROTOCOL_VERSION - 1, other);
        match Replayer::open(&path, 1) {
            Err(TransportError::Refused { reason }) => {
                assert!(reason.contains(&format!("version {}", PROTOCOL_VERSION - 1)), "{reason}");
                assert!(reason.contains(&format!("version {PROTOCOL_VERSION}")), "{reason}");
            }
            other => panic!("expected a worded refusal, got {:?}", other.err()),
        }

        // The fingerprint tool omits the version line. Either disagreement alone is enough.
        write(PROTOCOL_VERSION - 1, recorded_fingerprint());
        assert!(matches!(Replayer::open(&path, 1), Err(TransportError::Refused { reason })
            if reason.contains(&format!("version {}", PROTOCOL_VERSION - 1)) && reason.contains(&format!("version {PROTOCOL_VERSION}"))));

        write(PROTOCOL_VERSION, other);
        match Replayer::open(&path, 1) {
            Err(TransportError::Refused { reason }) => assert!(reason.contains("modified lnk_protocol.h"), "{reason}"),
            other => panic!("expected a worded refusal, got {:?}", other.err()),
        }

        write(PROTOCOL_VERSION, recorded_fingerprint());
        assert!(Replayer::open(&path, 1).is_ok(), "this build's own contract opens");
    }
}

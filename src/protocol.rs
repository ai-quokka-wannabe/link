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

//! The Link protocol's contract, Rust side.
//!
//! The contract of record is the C header, `include/lnk/lnk_protocol.h` — fingerprinted by
//! `tools/check_protocol_version.py`, carried in every HELLO, and read by consumers that never
//! see this crate's source. The types here mirror it field for field, and the asserts at the
//! bottom pin the same sizes the header pins, so the two languages cannot drift apart without
//! one of them refusing to build.
//!
//! Wire structs keep primitive fields rather than Rust enums, deliberately: a `#[repr(u8)]` enum
//! field would make a hostile byte an invalid bit pattern rather than a value to refuse, and the
//! wire's whole doctrine is that hostile bytes are refused, never trusted. The enums exist for
//! the library's own vocabulary; the codec maps bytes to them by refusal.

// The layouts are little-endian on the wire, exactly as an x86-64 host lays them out. A
// big-endian host would need a swap layer that nothing needs today, so it is refused rather
// than half-supported.
#[cfg(target_endian = "big")]
compile_error!("The Link protocol is little-endian on the wire; a big-endian host needs a swap layer that does not exist.");

/// `LNK_PROTOCOL_VERSION`: bumped whenever any declaration changes meaning or layout. The
/// handshake and the Disk both carry this number and the header's fingerprint. Each must
/// agree with this build, as the fingerprint leaves out the version line.
pub const PROTOCOL_VERSION: u32 = 14;

/// `LNK_DEFAULT_PORT`: where Master Control listens when nobody names another port. A default
/// and only a default. The number is the owner's: 30702, from JA-307020 — Tron's program
/// designation — because the port is the doorway into the Grid and Tron is the security
/// program who guards the system.
pub const DEFAULT_PORT: u16 = 30_702;

/// `LNK_KEEPALIVE_PING_MILLIS`: heard nothing for this long — send a PING. The library carries
/// the constant and the obligation; the caller owns the clock.
pub const KEEPALIVE_PING_MILLIS: u32 = 1_000;

/// `LNK_KEEPALIVE_DEAD_MILLIS`: heard nothing for this long — the peer is dead, close the
/// connection. What makes the dead-host liveness rule fire deterministically.
pub const KEEPALIVE_DEAD_MILLIS: u32 = 10_000;

/// `LNK_ACTIONS_REPEAT_TICKS`: how long a connected host's last accepted intent is re-applied
/// when its ACTIONS are merely missing, before zeroed coast. One — repeat the last input, never
/// stall, never rewind — bounded so a longer stall becomes honest coasting.
pub const ACTIONS_REPEAT_TICKS: u32 = 1;

/// The first four bytes a client ever sends: `LNK1`. Anything else earns a refusal and a closed
/// connection before any frame is read.
pub const MAGIC: [u8; 4] = *b"LNK1";

/// Bytes of frame header on the wire: two of little-endian payload length, one of message type.
/// There is deliberately no struct for it — a struct holding a `u16` and a `u8` is padded to
/// four bytes in both languages, and a layout that exists only with padding suppressed is a
/// trap. Read and write the three bytes as bytes.
pub const FRAME_HEADER_BYTES: usize = 3;

/// The framing's own ceiling: length is a `u16`, so no payload can exceed this.
pub const FRAME_PAYLOAD_LIMIT: usize = 65_535;

/// `LNK_TICK_STATE_MAX_CREATURES`: the most creatures one TICK_STATE may carry. A cap rather than a target — 256 rows of 188
/// bytes are 48,128; with the header and a full larder of food the largest legal TICK_STATE is
/// 49,680 bytes against the framing's 65,535 ceiling.
pub const TICK_STATE_MAX_CREATURES: u32 = 256;

/// `LNK_TICK_STATE_MAX_FOOD`: the most orbs of food one TICK_STATE may carry (protocol v12).
/// Sixty-four rows of twenty-four bytes are 1,536.
pub const TICK_STATE_MAX_FOOD: u32 = 64;

/// `LNK_ODOUR_RECEPTORS`: receptor types per amphid. An odour is a pattern of activity across a
/// few types, not a name (tron-grid-lite docs/CHEMORECEPTION.md).
pub const ODOUR_RECEPTORS: u32 = 8;

/// `LNK_AMPHIDS`: the paired sense organs at the nose - left (index 0), then right (index 1).
pub const AMPHIDS: u32 = 2;

/// Every odour reading the letter carries: both amphids' receptors, left amphid first.
pub const ODOUR_READINGS: usize = (AMPHIDS * ODOUR_RECEPTORS) as usize;

/// Message types as they appear in the frame header's third byte. Zero is invalid,
/// deliberately: a zeroed buffer read as a message refuses loudly instead of meaning something.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MessageType {
    Hello = 1,
    Welcome = 2,
    Rez = 3,
    TickState = 4,
    Actions = 5,
    Event = 6,
    Derez = 7,
    Ping = 8,
    Pong = 9,
    Bye = 10,
    Proprioception = 11,
    Refused = 12,
}

/// What a client is, stated in HELLO. Zero is invalid. A spectator never sends ACTIONS, and the
/// refusal lives in this library on both ends: the sending half refuses to stage ACTIONS on a
/// spectator connection, and the server half treats an ACTIONS frame arriving on one as a
/// protocol violation and closes it.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Spectator = 1,
    CreatureHost = 2,
}

/// Event kinds. Zero is invalid. Events are tick-stamped notifications and never load-bearing
/// state: a client that misses one has missed a sound, not the world.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EventKind {
    Vocalisation = 1,
    /// A body sliding along a face: footsteps, a scrape along a wall, a brush past another.
    Scratch = 2,
    /// An orb of food eaten to nothing, gone with a pew sounded at its centre: `creature_id` the
    /// creature whose last bite emptied it, `strength` the pew's loudness, (0, 1] (protocol v12).
    FoodGone = 3,
}

/// `LnkWorldDefinition`: the shared simulation truth, gathered so it can be fingerprinted -
/// the floor physics collides against, the tick length, the standing height. Perception
/// (materials, sensor layouts) is deliberately absent: skew there mis-shades a picture; skew
/// here corrupts the world, silently, which is why the handshake refuses it instead.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WorldDefinition {
    pub floor_cells: u32,
    pub floor_cell_size: f32,
    pub floor_height: f32,
    pub relief_amplitude: f32,
    pub relief_wavelength: f32,
    pub relief_octaves: u32,
    pub relief_terraces: u32,
    pub relief_seed: u32,
    pub dt_seconds: f32,
    pub body_half_height: f32,
}

/// The one implementation of the world fingerprint: FNV-1a over the definition's bytes in
/// field order. Exposed through the vtable so every citizen computes its own through this very
/// function - two ends disagreeing can only mean their *values* disagree.
#[must_use]
pub fn world_fingerprint(definition: &WorldDefinition) -> u64 {
    let mut hash: u64 = 14_695_981_039_346_656_037;
    let mut mix = |bits: u32| {
        for byte in 0..4 {
            hash ^= u64::from((bits >> (byte * 8)) & 0xFF);
            hash = hash.wrapping_mul(1_099_511_628_211);
        }
    };
    mix(definition.floor_cells);
    mix(definition.floor_cell_size.to_bits());
    mix(definition.floor_height.to_bits());
    mix(definition.relief_amplitude.to_bits());
    mix(definition.relief_wavelength.to_bits());
    mix(definition.relief_octaves);
    mix(definition.relief_terraces);
    mix(definition.relief_seed);
    mix(definition.dt_seconds.to_bits());
    mix(definition.body_half_height.to_bits());
    hash
}

/// HELLO, client to server, the first frame after the magic. The fingerprint is the raw SHA-256
/// of the C header as the fingerprint tool hashes it; a mismatch earns a human-readable refusal
/// naming both versions, then a closed connection — refusal, not negotiation. The world
/// fingerprint is compared the same way: a client living on a different floor is refused in
/// words, never welcomed into a world it would silently disagree with.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hello {
    pub protocol_version: u32,
    pub fingerprint: [u8; 32],
    /// `Role` as a raw byte; the codec refuses anything but 1 or 2.
    pub role: u8,
    /// Always zero.
    pub reserved0: [u8; 3],
    /// [`world_fingerprint`] over the client's [`WorldDefinition`].
    pub world_fingerprint: u64,
}

/// WELCOME, server to client, the acceptance of a HELLO. After it the server sends the REZ of
/// every live creature and then the next TICK_STATE — late join is not a special case. The
/// world fingerprint travels back too: the skew check bites in both directions. Since v13 it
/// also carries the world's [`reflection_attenuation`](Welcome::reflection_attenuation), which
/// every client adopts from the server rather than from the fingerprint.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Welcome {
    /// The tick the next TICK_STATE will carry or exceed.
    pub current_tick: u64,
    /// Seconds per tick, the same number `TglLibraryInfo` carries.
    pub nominal_dt_seconds: f32,
    /// The server's name for this connection.
    pub client_id: u32,
    /// [`world_fingerprint`] over the server's [`WorldDefinition`].
    pub world_fingerprint: u64,
    /// The fraction of radiance and of acoustic energy a surface returns at each specular
    /// bounce, `[0, 1]`, finite: one number for the Grid's surfaces and every creature's body,
    /// owned by Master Control (protocol v13). Not part of the world fingerprint - `HELLO` is
    /// sent before a client could know a value the server chose at launch - so it travels
    /// here, and the codec refuses a value non-finite or outside `[0, 1]` both ways.
    pub reflection_attenuation: f32,
    /// Always zero. Counted rather than left as invisible alignment padding.
    pub reserved0: [u8; 4],
}

/// REZ, both directions: a creature enters the world. The header; then `vertex_count`
/// [`RezVertex`] rows, `triangle_count` [`RezTriangle`] rows, `material_count` [`RezMaterial`]
/// rows, the frame length equal to that sum exactly. What travels of the descriptor is the
/// slice the world needs — the bounds and the contact budget; sensor layouts stay host-local.
/// Bodiless is legitimate: three zero counts, no rows.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rez {
    pub creature_id: u32,
    pub max_forward_speed: f32,
    pub max_turn_rate: f32,
    pub max_vocalisation_strength: f32,
    pub max_contact_count: u32,
    pub vertex_count: u32,
    pub triangle_count: u32,
    pub material_count: u32,
    /// Segments in this creature's chain, the head counted: 1 for a single rigid body, at most
    /// [`SEGMENTS_MAX`]. Every segment wears the one model these rows describe.
    pub segment_count: u32,
    /// Metres between consecutive segments' origins along the head's path; zero for a chain of
    /// one, strictly positive and finite otherwise - refused by name either way.
    pub segment_spacing: f32,
    /// The most a servo is asked to hold, radians, the bound the server clamps every joint
    /// target to; zero means the body has no servos - a bound of zero is no such actuator,
    /// the Program ABI's own rule. Finite and non-negative or the REZ is refused.
    pub max_joint_angle: f32,
    /// The most torque a servo can hold with, newton-metres; zero with a zero angle bound.
    pub max_joint_torque: f32,
}

/// One vertex position in body frame, metres.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RezVertex {
    pub position: [f32; 3],
}

/// One triangle: three vertex indices and the material its surface wears.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RezTriangle {
    pub vertices: [u32; 3],
    pub material: u32,
}

/// One material, exactly the ABI's `TglRenderMaterial` shape: the smooth-limit model.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RezMaterial {
    pub colour: [f32; 3],
    pub index_of_refraction: f32,
    pub emission: [f32; 3],
    pub transmission: f32,
}

// The three caps of the one variable-size client input. The material cap is the one most
// likely to be forgotten — it guards the slot space every triangle indexes into.

/// `LNK_REZ_MAX_VERTICES`: the most [`RezVertex`] rows one REZ may carry.
pub const REZ_MAX_VERTICES: u32 = 1_024;
/// `LNK_REZ_MAX_TRIANGLES`: the most [`RezTriangle`] rows one REZ may carry.
pub const REZ_MAX_TRIANGLES: u32 = 2_048;
/// `LNK_REZ_MAX_MATERIALS`: the most [`RezMaterial`] rows one REZ may carry - the slot space
/// every triangle's material index points into.
pub const REZ_MAX_MATERIALS: u32 = 16;

/// `LNK_SEGMENTS_MAX`: the most segments one creature's chain may have, the head counted: a chain is the head -
/// today's rigid body - and up to seven trailing segments the world places along the head's
/// recorded path (protocol v7; TOPOLOGY.md § The chain). Eight is a worm of eight icosahedra,
/// and with every pose twenty bytes and, since v12, a full larder of food rows, a full
/// TICK_STATE is 49,680 bytes - the largest legal frame, comfortably under the framing's ceiling.
pub const SEGMENTS_MAX: u32 = 8;
/// The trailing segments a [`CreatureState`] row carries: every segment but the head.
pub const TRAILING_SEGMENTS_MAX: usize = (SEGMENTS_MAX - 1) as usize;

/// One trailing segment's pose: where it is and which way it faces, world space, the head's
/// conventions. Twenty bytes, no padding.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct SegmentPose {
    /// Metres, world space, right-handed, Y up.
    pub position: [f32; 3],
    /// Radians about +Y, right-handed.
    pub yaw: f32,
    /// Radians about the segment's own right axis (+X in its frame), right-handed: positive is
    /// nose up. A segment over a terrace edge droops from its pivot; on the flat it is zero.
    pub pitch: f32,
}

/// One creature's row in a TICK_STATE: the head's pose, velocity and actuator, then the chain -
/// how many segments the creature has and the poses of every trailing one, in a fixed array
/// so a row is always the same 188 bytes and every consumer copies rows by count. The slots
/// beyond `segment_count - 1` are zero, and a nonzero one is refused: the bytes of a tick are
/// hashed and recorded, and a slot nobody means must not carry whatever was in memory.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CreatureState {
    /// Stable for the creature's whole rez-to-derez life.
    pub creature_id: u32,
    /// Metres, world space, right-handed, Y up.
    pub position: [f32; 3],
    /// Radians about +Y, right-handed — the roster's own convention.
    pub yaw: f32,
    /// Radians about the head's right axis, positive nose up: zero for a single body, which the
    /// world keeps level; a chain's head pitches as its own vertices meet the floor.
    pub pitch: f32,
    /// Metres per second, world space.
    pub velocity: [f32; 3],
    /// Radians per second about +Y.
    pub yaw_rate: f32,
    /// The voice actuator as physics settled it, 0 when silent.
    pub vocalisation: f32,
    /// Segments in the chain, the head counted: 1 to [`SEGMENTS_MAX`].
    pub segment_count: u32,
    /// The trailing segments' poses, `segment_count - 1` of them meaningful, the rest zero.
    pub segments: [SegmentPose; TRAILING_SEGMENTS_MAX],
}

/// One orb of food, as the world holds it this tick (protocol v12): placed by Master Control,
/// depleted by the mouths, drawn by the spectator and seen by the senses as a glow. Every float
/// finite, the radius positive, the quantity in (0, 1], or the row is refused. Twenty-four bytes.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FoodState {
    /// Stable for the orb's life; never reused within a world.
    pub food_id: u32,
    /// Metres, world space: the orb's centre.
    pub position: [f32; 3],
    /// Metres, strictly positive and finite.
    pub radius: f32,
    /// Fraction of the orb left, (0, 1], finite; its glow scales with it.
    pub quantity: f32,
}

/// TICK_STATE, server to every client, every tick: the whole settled world, no deltas, no acks.
/// The payload is this header followed immediately by `creature_count` [`CreatureState`] rows,
/// then `food_count` [`FoodState`] rows, and the frame length must equal
/// `size_of::<TickStateHeader>() + creature_count * size_of::<CreatureState>() + food_count * size_of::<FoodState>()`
/// with `creature_count <= TICK_STATE_MAX_CREATURES` and `food_count <= TICK_STATE_MAX_FOOD` —
/// all checked before any copy.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TickStateHeader {
    /// The tick these rows are the settled truth of.
    pub tick: u64,
    pub creature_count: u32,
    /// [`FoodState`] rows after the creatures, at most [`TICK_STATE_MAX_FOOD`]. Since v12 it
    /// holds the four bytes that were reserved.
    pub food_count: u32,
}

/// ACTIONS, creature host to server: the Program's staged intent for a future tick — the forty
/// bytes of `TglActions` plus the address, and the previous tick's forty piggybacked beside
/// them so one lost or late message loses nothing. The server accepts through the window
/// `[N, N+1)`, latest per (creature, tick) wins, dedupe makes the piggyback free; silence rules
/// and [`ACTIONS_REPEAT_TICKS`] are documented in full on the C header and in TOPOLOGY.md.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Actions {
    /// The tick this intent is staged for.
    pub tick: u64,
    pub creature_id: u32,
    /// Metres per second, clamped server-side to the body.
    pub desired_forward_speed: f32,
    /// Radians per second, clamped server-side to the body.
    pub desired_turn_rate: f32,
    /// 0 to 1, clamped server-side.
    pub vocalisation_strength: f32,
    /// The tick-1 intent, resent whole. Zeroes when none exists.
    pub previous_forward_speed: f32,
    /// See `previous_forward_speed`.
    pub previous_turn_rate: f32,
    /// See `previous_forward_speed`.
    pub previous_vocalisation: f32,
    /// The angle each servo is asked to hold this tick, radians, joint `k` between segments
    /// `k` and `k + 1`, positive bending to the head's left; `segment_count - 1` meaningful,
    /// the rest zero. Clamped server-side to the body's `max_joint_angle`. The muscle.
    pub joint_targets: [f32; SEGMENTS_MAX as usize - 1],
    /// The tick-1 targets, resent whole. Zeroes when none exist.
    pub previous_joint_targets: [f32; SEGMENTS_MAX as usize - 1],
    /// Always zero. Counted rather than left as invisible alignment padding.
    pub reserved0: [u8; 4],
}

/// EVENT, server to every client: a tick-stamped notification, never load-bearing state. The
/// spectator synthesises its audio from these.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Event {
    pub tick: u64,
    /// Where it happened, metres, world space.
    pub position: [f32; 3],
    /// Kind-specific magnitude; for a vocalisation, the actuator value.
    pub strength: f32,
    /// Who caused it.
    pub creature_id: u32,
    /// `EventKind` as a raw byte; the codec refuses anything unknown.
    pub kind: u8,
    /// Always zero.
    pub reserved0: [u8; 3],
}

/// `LNK_CONTACTS_MAX`: the most contacts a PROPRIOCEPTION carries, and the most a body may
/// declare - the letter must be able to carry every contact the body feels.
pub const CONTACTS_MAX: u32 = 16;

/// One contact a body felt this tick, in the body frame exactly as the Program ABI's `TglContact`
/// hands it to a brain: where, the impulse delivered there, the face's normal, how deep the body
/// stood past it, and the slip. Fifty-two bytes.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Contact {
    /// Metres, body frame.
    pub position: [f32; 3],
    /// Newton-seconds, body frame - the direction the body was pushed.
    pub impulse: [f32; 3],
    /// Unit, world frame: which way the face pushes.
    pub normal: [f32; 3],
    /// Metres past the face before the body was stood back; zero at rest.
    pub depth: f32,
    /// Metres per second along the face, body frame.
    pub slip: [f32; 3],
}

/// PROPRIOCEPTION, server to the one host that owns the creature - a letter, not a broadcast.
/// Every tick after that tick's TICK_STATE: the specific force, whether the feet are on the
/// ground, the angle every servo holds and the torque it holds it with, and `contact_count`
/// [`Contact`] rows in the same frame; since v12 also what the body swallowed and what its two
/// amphids smell; since v14 the rotation sense, `angular_velocity`, beside the specific force,
/// so the host derives nothing. One hundred and sixty-eight bytes, no padding.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Proprioception {
    pub tick: u64,
    pub creature_id: u32,
    /// 1 when the feet touch the ground this tick, else 0.
    pub grounded: u8,
    /// Always zero.
    pub reserved0: [u8; 3],
    /// Metres per second squared, BODY frame - what an otolith reads; `{0, +9.81, 0}` at rest.
    /// Finite always.
    pub specific_force: [f32; 3],
    /// Radians per second, BODY frame, right-handed - what semicircular canals read;
    /// `{0, 0, 0}` at rest. Composed by the world as the specific force is (protocol v14).
    /// Finite always.
    pub angular_velocity: [f32; 3],
    /// The angle each servo holds this tick, radians, joint `k` between segments `k` and
    /// `k + 1` in the sign [`Actions::joint_targets`] asks in, within a turn;
    /// `segment_count - 1` meaningful, the rest zero, all zero for a body of one segment.
    /// The encoder's reading - what the joint did, not what it was asked - so a Program can
    /// close its gait on what it feels. Finite always.
    pub joint_angles: [f32; SEGMENTS_MAX as usize - 1],
    /// The torque each servo holds its angle with at the tick's end, newton-metres, signed in
    /// the angle's sense; at most the body's declared `max_joint_torque` in magnitude, and at
    /// exactly that when the servo stalls. A motor's current sense, a tendon's organ: the load
    /// the joint bears, which no pose can yield. Same slots as the angles. Finite always.
    pub joint_torques: [f32; SEGMENTS_MAX as usize - 1],
    pub contact_count: u32,
    /// What the body swallowed this tick, in the world's food unit: zero on most ticks, one
    /// bite on a pump. Interoception. Non-negative and finite, or refused.
    pub intake: f32,
    /// Bound fraction per receptor type, `[0, 1]`, finite: left amphid `0..8`, right `8..16`.
    /// What a nose measures - never a concentration, a position or a direction.
    pub odour: [f32; ODOUR_READINGS],
}

/// DEREZ: a host can request a leave for its own creature. Master Control checks ownership,
/// stamps the leave with the world's tick and broadcasts it to every client.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Derez {
    pub tick: u64,
    pub creature_id: u32,
    /// Always zero.
    pub reserved0: [u8; 4],
}

/// Why a REZ was not honoured, on the wire. Zero is invalid, deliberately, and the codec
/// refuses anything it does not know: a refusal is named or it is not sent.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RefusalReason {
    /// Another host wears this identity; the REZ changed nothing.
    Owned = 1,
    /// The world could not carry one more row.
    Full = 2,
    /// Every spot of the spawn lattice is taken, and a body is never stood on another.
    Crowded = 3,
    /// A declared bound, or the mesh, is outside what the world allows.
    Bounds = 4,
}

/// REFUSED, server to the one host whose REZ it did not honour - a letter, not a broadcast:
/// the tick it was judged at, the creature the REZ named, and the reason by name. Sixteen
/// bytes. Until v8 a host learned of a refusal only by never hearing its body relayed; a
/// world that refuses by name in its own log now says so to the one it refused.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Refused {
    pub tick: u64,
    pub creature_id: u32,
    /// A [`RefusalReason`] as a raw byte; the codec refuses anything unknown.
    pub reason: u8,
    /// Always zero.
    pub reserved0: [u8; 3],
}

/// PING, either direction. The nonce comes back verbatim in a PONG, so each end measures its
/// own round trip without trusting the other's clock.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ping {
    pub nonce: u64,
}

/// PONG, the answer to a PING, carrying the same nonce.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pong {
    pub nonce: u64,
}

/// The exact payload size a fixed-size message must have — not a maximum: a frame whose length
/// differs is refused before any copy. `None` for the three messages whose size is not a single
/// number: TICK_STATE (header plus rows, rule on [`TickStateHeader`]), REZ (header plus rows,
/// rule on [`Rez`]) and PROPRIOCEPTION (header plus contacts, rule on [`Proprioception`]).
/// BYE is fixed at zero: a courtesy carries nothing.
#[must_use]
pub const fn exact_payload_bytes(message: MessageType) -> Option<usize> {
    match message {
        MessageType::Hello => Some(size_of::<Hello>()),
        MessageType::Welcome => Some(size_of::<Welcome>()),
        MessageType::Rez => None,
        MessageType::TickState => None,
        MessageType::Actions => Some(size_of::<Actions>()),
        MessageType::Event => Some(size_of::<Event>()),
        MessageType::Derez => Some(size_of::<Derez>()),
        MessageType::Ping => Some(size_of::<Ping>()),
        MessageType::Pong => Some(size_of::<Pong>()),
        MessageType::Bye => Some(0),
        MessageType::Proprioception => None,
        MessageType::Refused => Some(size_of::<Refused>()),
    }
}

// The same numbers the C header pins, pinned again. A sum of the declared fields beside the
// whole struct's size, so a silently grown padding byte fails the build here exactly as it
// fails it there.
const _: () = assert!(size_of::<Hello>() == 4 + 32 + 1 + 3 + 8 && size_of::<Hello>() == 48);
const _: () = assert!(size_of::<Welcome>() == 8 + 4 + 4 + 8 + 4 + 4 && size_of::<Welcome>() == 32);
const _: () = assert!(size_of::<WorldDefinition>() == 10 * 4 && size_of::<WorldDefinition>() == 40);
const _: () = assert!(size_of::<Rez>() == 12 * 4 && size_of::<Rez>() == 48);
const _: () = assert!(size_of::<SegmentPose>() == 12 + 4 + 4 && size_of::<SegmentPose>() == 20);
const _: () = assert!(size_of::<RezVertex>() == 12 && size_of::<RezTriangle>() == 16 && size_of::<RezMaterial>() == 32);
const _: () = assert!(
    size_of::<Rez>()
        + REZ_MAX_VERTICES as usize * size_of::<RezVertex>()
        + REZ_MAX_TRIANGLES as usize * size_of::<RezTriangle>()
        + REZ_MAX_MATERIALS as usize * size_of::<RezMaterial>()
        <= FRAME_PAYLOAD_LIMIT
);
const _: () = assert!(size_of::<CreatureState>() == 4 + 12 + 4 + 4 + 12 + 4 + 4 + 4 + TRAILING_SEGMENTS_MAX * 20 && size_of::<CreatureState>() == 188);
const _: () = assert!(size_of::<TickStateHeader>() == 8 + 4 + 4 && size_of::<TickStateHeader>() == 16);
const _: () = assert!(size_of::<FoodState>() == 4 + 12 + 4 + 4 && size_of::<FoodState>() == 24);
const _: () = assert!(size_of::<Actions>() == 8 + 4 + 4 + 4 + 4 + 4 + 4 + 4 + 7 * 4 + 7 * 4 + 4 && size_of::<Actions>() == 96);
const _: () = assert!(size_of::<Event>() == 8 + 12 + 4 + 4 + 1 + 3 && size_of::<Event>() == 32);
const _: () = assert!(size_of::<Derez>() == 8 + 4 + 4 && size_of::<Derez>() == 16);
const _: () = assert!(size_of::<Refused>() == 8 + 4 + 1 + 3 && size_of::<Refused>() == 16);
const _: () = assert!(size_of::<Contact>() == 12 + 12 + 12 + 4 + 12 && size_of::<Contact>() == 52);
const _: () = assert!(size_of::<Proprioception>() == 8 + 4 + 1 + 3 + 12 + 12 + 28 + 28 + 4 + 4 + ODOUR_READINGS * 4 && size_of::<Proprioception>() == 168);
const _: () = assert!(
    std::mem::offset_of!(Proprioception, tick) == 0
        && std::mem::offset_of!(Proprioception, creature_id) == 8
        && std::mem::offset_of!(Proprioception, grounded) == 12
        && std::mem::offset_of!(Proprioception, reserved0) == 13
        && std::mem::offset_of!(Proprioception, specific_force) == 16
        && std::mem::offset_of!(Proprioception, angular_velocity) == 28
        && std::mem::offset_of!(Proprioception, joint_angles) == 40
        && std::mem::offset_of!(Proprioception, joint_torques) == 68
        && std::mem::offset_of!(Proprioception, contact_count) == 96
        && std::mem::offset_of!(Proprioception, intake) == 100
        && std::mem::offset_of!(Proprioception, odour) == 104
);
const _: () = assert!(size_of::<Proprioception>() + CONTACTS_MAX as usize * size_of::<Contact>() <= FRAME_PAYLOAD_LIMIT);
const _: () = assert!(size_of::<Ping>() == 8 && size_of::<Pong>() == 8);
const _: () = assert!(
    size_of::<TickStateHeader>() + TICK_STATE_MAX_CREATURES as usize * size_of::<CreatureState>() + TICK_STATE_MAX_FOOD as usize * size_of::<FoodState>()
        <= FRAME_PAYLOAD_LIMIT
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fixed_message_declares_its_exact_size() {
        assert_eq!(exact_payload_bytes(MessageType::Hello), Some(48));
        assert_eq!(exact_payload_bytes(MessageType::Welcome), Some(32));
        assert_eq!(exact_payload_bytes(MessageType::Rez), None);
        assert_eq!(exact_payload_bytes(MessageType::TickState), None);
        assert_eq!(exact_payload_bytes(MessageType::Actions), Some(96));
        assert_eq!(exact_payload_bytes(MessageType::Event), Some(32));
        assert_eq!(exact_payload_bytes(MessageType::Derez), Some(16));
        assert_eq!(exact_payload_bytes(MessageType::Ping), Some(8));
        assert_eq!(exact_payload_bytes(MessageType::Pong), Some(8));
        assert_eq!(exact_payload_bytes(MessageType::Bye), Some(0));
        assert_eq!(exact_payload_bytes(MessageType::Proprioception), None);
        assert_eq!(exact_payload_bytes(MessageType::Refused), Some(16));
    }

    #[test]
    fn every_fixed_payload_fits_one_frame() {
        for message in [
            MessageType::Hello,
            MessageType::Welcome,
            MessageType::Actions,
            MessageType::Event,
            MessageType::Derez,
            MessageType::Ping,
            MessageType::Pong,
            MessageType::Bye,
            MessageType::Refused,
        ] {
            let bytes = exact_payload_bytes(message).expect("fixed messages declare a size");
            assert!(bytes <= FRAME_PAYLOAD_LIMIT, "{message:?} cannot fit one frame");
        }
    }

    #[test]
    fn a_full_tick_state_fits_one_frame_and_since_v11_outweighs_a_maximal_rez() {
        // Since v7 a row carries its chain, since v11 every pose its pitch, and since v12 a full
        // larder rides beside the creatures, so a full tick is 49,680 bytes rather than v6's
        // 10,256: it fits one frame, and it is the frame the receive buffer is sized by - a
        // maximal REZ (45,616) no longer outweighs it. The headroom the cap once had to
        // quadruple is spent; the framing is now exactly as interesting as TOPOLOGY.md's
        // delta-compression trigger says it may become.
        let full = size_of::<TickStateHeader>() + TICK_STATE_MAX_CREATURES as usize * size_of::<CreatureState>() + TICK_STATE_MAX_FOOD as usize * size_of::<FoodState>();
        assert_eq!(full, 49_680);
        assert!(full <= FRAME_PAYLOAD_LIMIT);
        let rez = size_of::<Rez>()
            + REZ_MAX_VERTICES as usize * size_of::<RezVertex>()
            + REZ_MAX_TRIANGLES as usize * size_of::<RezTriangle>()
            + REZ_MAX_MATERIALS as usize * size_of::<RezMaterial>();
        assert_eq!(rez, 45_616);
        assert!(full > rez, "since v11 the receive buffer rests on the tick: a full world outweighs a full body");
    }

    #[test]
    fn the_magic_is_lnk1_and_the_type_numbers_are_the_headers() {
        assert_eq!(MAGIC, [0x4C, 0x4E, 0x4B, 0x31]);
        assert_eq!(MessageType::Hello as u8, 1);
        assert_eq!(MessageType::Bye as u8, 10);
        assert_eq!(MessageType::Refused as u8, 12);
        assert_eq!(RefusalReason::Owned as u8, 1);
        assert_eq!(RefusalReason::Bounds as u8, 4);
        assert_eq!(Role::Spectator as u8, 1);
        assert_eq!(Role::CreatureHost as u8, 2);
        assert_eq!(EventKind::Vocalisation as u8, 1);
        assert_eq!(EventKind::Scratch as u8, 2);
        assert_eq!(EventKind::FoodGone as u8, 3);
        assert_eq!(PROTOCOL_VERSION, 14);
        assert_eq!(DEFAULT_PORT, 30_702);
    }

    /// The protocol header's own twin check: the two constants that must never drift between
    /// the C side and this mirror, parsed out of the header this crate compiles in.
    #[test]
    fn the_protocol_header_and_this_mirror_agree_on_version_and_port() {
        let header = include_str!("../include/lnk/lnk_protocol.h");
        assert!(
            header.contains(&format!("#define LNK_PROTOCOL_VERSION {PROTOCOL_VERSION}u")),
            "LNK_PROTOCOL_VERSION drifted"
        );
        assert!(header.contains(&format!("#define LNK_DEFAULT_PORT {DEFAULT_PORT}u")), "LNK_DEFAULT_PORT drifted");
        assert!(
            header.contains(&format!("#define LNK_KEEPALIVE_PING_MILLIS {KEEPALIVE_PING_MILLIS}u")),
            "LNK_KEEPALIVE_PING_MILLIS drifted"
        );
        assert!(
            header.contains(&format!("#define LNK_KEEPALIVE_DEAD_MILLIS {KEEPALIVE_DEAD_MILLIS}u")),
            "LNK_KEEPALIVE_DEAD_MILLIS drifted"
        );
        assert!(
            header.contains(&format!("#define LNK_ACTIONS_REPEAT_TICKS {ACTIONS_REPEAT_TICKS}u")),
            "LNK_ACTIONS_REPEAT_TICKS drifted"
        );
        assert!(
            header.contains(&format!("#define LNK_REZ_MAX_VERTICES {REZ_MAX_VERTICES}u")),
            "LNK_REZ_MAX_VERTICES drifted"
        );
        assert!(
            header.contains(&format!("#define LNK_REZ_MAX_TRIANGLES {REZ_MAX_TRIANGLES}u")),
            "LNK_REZ_MAX_TRIANGLES drifted"
        );
        assert!(
            header.contains(&format!("#define LNK_REZ_MAX_MATERIALS {REZ_MAX_MATERIALS}u")),
            "LNK_REZ_MAX_MATERIALS drifted"
        );
        assert!(header.contains(&format!("#define LNK_SEGMENTS_MAX {SEGMENTS_MAX}u")), "LNK_SEGMENTS_MAX drifted");
        assert!(
            header.contains(&format!("#define LNK_TICK_STATE_MAX_CREATURES {TICK_STATE_MAX_CREATURES}u")),
            "LNK_TICK_STATE_MAX_CREATURES drifted"
        );
        assert!(
            header.contains(&format!("#define LNK_TICK_STATE_MAX_FOOD {TICK_STATE_MAX_FOOD}u")),
            "LNK_TICK_STATE_MAX_FOOD drifted"
        );
        assert!(
            header.contains(&format!("#define LNK_ODOUR_RECEPTORS {ODOUR_RECEPTORS}u")),
            "LNK_ODOUR_RECEPTORS drifted"
        );
        assert!(header.contains(&format!("#define LNK_AMPHIDS {AMPHIDS}u")), "LNK_AMPHIDS drifted");
        assert!(header.contains(&format!("#define LNK_CONTACTS_MAX {CONTACTS_MAX}u")), "LNK_CONTACTS_MAX drifted");
        for (name, kind) in [
            ("LNK_EVENT_VOCALISATION", EventKind::Vocalisation),
            ("LNK_EVENT_SCRATCH", EventKind::Scratch),
            ("LNK_EVENT_FOOD_GONE", EventKind::FoodGone),
        ] {
            assert!(header.contains(&format!("#define {name} {}u", kind as u8)), "{name} drifted");
        }
        // The numbers every byte on the wire is judged by: the frame, the magic, every message
        // type, both roles and every refusal reason - each spelt once in each language.
        assert!(
            header.contains(&format!("#define LNK_FRAME_HEADER_BYTES {FRAME_HEADER_BYTES}u")),
            "LNK_FRAME_HEADER_BYTES drifted"
        );
        assert!(
            header.contains(&format!("#define LNK_FRAME_PAYLOAD_LIMIT {FRAME_PAYLOAD_LIMIT}u")),
            "LNK_FRAME_PAYLOAD_LIMIT drifted"
        );
        for (index, byte) in MAGIC.iter().enumerate() {
            assert!(
                header.contains(&format!("#define LNK_PROTOCOL_MAGIC_BYTE_{index} 0x{byte:02X}u")),
                "LNK_PROTOCOL_MAGIC_BYTE_{index} drifted"
            );
        }
        for (name, message) in [
            ("LNK_MSG_HELLO", MessageType::Hello),
            ("LNK_MSG_WELCOME", MessageType::Welcome),
            ("LNK_MSG_REZ", MessageType::Rez),
            ("LNK_MSG_TICK_STATE", MessageType::TickState),
            ("LNK_MSG_ACTIONS", MessageType::Actions),
            ("LNK_MSG_EVENT", MessageType::Event),
            ("LNK_MSG_DEREZ", MessageType::Derez),
            ("LNK_MSG_PING", MessageType::Ping),
            ("LNK_MSG_PONG", MessageType::Pong),
            ("LNK_MSG_BYE", MessageType::Bye),
            ("LNK_MSG_PROPRIOCEPTION", MessageType::Proprioception),
            ("LNK_MSG_REFUSED", MessageType::Refused),
        ] {
            assert!(header.contains(&format!("#define {name} {}u", message as u8)), "{name} drifted");
        }
        for (name, role) in [("LNK_ROLE_SPECTATOR", Role::Spectator), ("LNK_ROLE_CREATURE_HOST", Role::CreatureHost)] {
            assert!(header.contains(&format!("#define {name} {}u", role as u8)), "{name} drifted");
        }
        for (name, reason) in [
            ("LNK_REFUSED_OWNED", RefusalReason::Owned),
            ("LNK_REFUSED_FULL", RefusalReason::Full),
            ("LNK_REFUSED_CROWDED", RefusalReason::Crowded),
            ("LNK_REFUSED_BOUNDS", RefusalReason::Bounds),
        ] {
            assert!(header.contains(&format!("#define {name} {}u", reason as u8)), "{name} drifted");
        }
    }

    #[test]
    fn the_world_fingerprint_answers_and_discriminates() {
        let definition = WorldDefinition {
            floor_cells: 64,
            floor_cell_size: 2.0,
            floor_height: 0.0,
            relief_amplitude: 5.0,
            relief_wavelength: 46.0,
            relief_octaves: 3,
            relief_terraces: 6,
            relief_seed: 42,
            dt_seconds: 0.031_25,
            body_half_height: 0.05,
        };
        let fingerprint = world_fingerprint(&definition);
        assert_ne!(fingerprint, 0, "a fingerprint of zero would look like an unset field");
        assert_eq!(fingerprint, world_fingerprint(&definition), "the same world answers the same bits");

        let mut other_floor = definition;
        other_floor.relief_seed = 43;
        assert_ne!(world_fingerprint(&other_floor), fingerprint, "a different landscape is a different world");

        let mut other_dt = definition;
        other_dt.dt_seconds = 0.02;
        assert_ne!(world_fingerprint(&other_dt), fingerprint, "a bent dt is a different world too");
    }

    #[test]
    fn the_letter_carries_intake_and_two_amphids_of_eight_receptors() {
        // v12: the letter grows from 96 to 160 bytes - intake, sixteen bound fractions, and a
        // four-byte reserve that rounds it to its alignment. v14: the rotation sense takes twelve
        // bytes after the force and the reserve goes, so 168 bytes with nothing unnamed.
        assert_eq!(size_of::<Proprioception>(), 168);
        assert_eq!(std::mem::offset_of!(Proprioception, angular_velocity), 28);
        assert_eq!(std::mem::offset_of!(Proprioception, odour), 104);
        assert_eq!(ODOUR_READINGS, 16);
        assert_eq!(size_of::<FoodState>(), 24);
        assert!(size_of::<Proprioception>() + CONTACTS_MAX as usize * size_of::<Contact>() <= FRAME_PAYLOAD_LIMIT);
    }

    #[test]
    fn actions_carries_the_abis_forty_bytes_twice_plus_the_address() {
        let intent_bytes = size_of::<f32>() * 3 + size_of::<f32>() * (SEGMENTS_MAX as usize - 1);
        assert_eq!(
            intent_bytes, 40,
            "TglActions is three floats and seven servo targets; if that moved, this mirror moves with a version bump"
        );
        assert_eq!(
            size_of::<Actions>(),
            8 + 4 + intent_bytes + intent_bytes + 4,
            "current intent plus the previous tick's resent whole, and a counted reserved word instead of invisible padding"
        );
    }
}

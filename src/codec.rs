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

//! Bytes to messages and back, by refusal.
//!
//! The codec is pure: no sockets, no allocation before validation, no `unsafe`. Every field is
//! read and written explicitly in little-endian, so nothing here reinterprets memory and the
//! wire's byte order is a fact of the code rather than of the host. Strictness is symmetric:
//! [`encode`] refuses to produce any frame [`decode`] would refuse to accept, so an invalid
//! frame from this library is unrepresentable rather than unlikely.
//!
//! The receiving order is the audit's gold-plated rule made into an API: read the three header
//! bytes, ask [`payload_rule`] what the type may carry — refusing unknown types and impossible
//! lengths *before* any payload is read or copied — and only then hand the payload to
//! [`decode`]. The codec never panics on any input; every failure is a named [`DecodeError`].

use crate::protocol::{
    Actions, CONTACTS_MAX, Contact, CreatureState, Derez, Event, EventKind, FRAME_HEADER_BYTES, FoodState, Hello, MessageType, ODOUR_READINGS, Ping, Pong,
    Proprioception, REZ_MAX_MATERIALS, REZ_MAX_TRIANGLES, REZ_MAX_VERTICES, RefusalReason, Refused, Rez, RezMaterial, RezTriangle, RezVertex, Role, SEGMENTS_MAX,
    SegmentPose, TICK_STATE_MAX_CREATURES, TICK_STATE_MAX_FOOD, TRAILING_SEGMENTS_MAX, TickStateHeader, Welcome,
};

/// A decoded message, owning its payload. TICK_STATE's rows live in `Vec`s sized only after
/// both counts have been validated against their caps and the length — bounded allocation,
/// after refusal has had its chance.
#[derive(Clone, PartialEq, Debug)]
pub enum Message {
    Hello(Hello),
    Welcome(Welcome),
    Rez {
        header: Rez,
        vertices: Vec<RezVertex>,
        triangles: Vec<RezTriangle>,
        materials: Vec<RezMaterial>,
    },
    TickState {
        header: TickStateHeader,
        states: Vec<CreatureState>,
        /// The orbs of food, after the creatures (protocol v12).
        foods: Vec<FoodState>,
    },
    Actions(Actions),
    Event(Event),
    Derez(Derez),
    Refused(Refused),
    /// The owner's letter: the body's feel this tick, contacts copied out.
    Proprioception {
        header: Proprioception,
        contacts: Vec<Contact>,
    },
    Ping(Ping),
    Pong(Pong),
    Bye,
}

/// Why a frame was refused. Every variant names the field that betrayed it, because a refusal
/// that cannot be diagnosed gets worked around instead of fixed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DecodeError {
    /// The type byte names no message: zero, which is invalid by design, or a number past the
    /// last message this version defines.
    UnknownOrReservedType(u8),
    /// The payload length does not match what the type demands.
    WrongLength {
        expected: usize,
        got: usize,
    },
    /// A TICK_STATE length that cannot be a header plus whole creature and food rows within
    /// their caps, whatever the counts inside say.
    RaggedTickState {
        got: usize,
    },
    /// A TICK_STATE whose creature count exceeds the cap.
    CountOverCap {
        count: u32,
    },
    /// A TICK_STATE whose food count exceeds [`TICK_STATE_MAX_FOOD`].
    FoodOverCap {
        count: u32,
    },
    /// A TICK_STATE whose declared counts disagree with its length.
    CountLengthMismatch {
        creatures: u32,
        foods: u32,
        expected: usize,
        got: usize,
    },
    /// A food row with a float that is not a real number.
    FoodNotFinite {
        food_id: u32,
    },
    /// A food row whose radius is not strictly positive.
    FoodRadiusInvalid {
        food_id: u32,
    },
    /// A food row whose quantity left is outside (0, 1]: an orb eaten to nothing is gone, not
    /// a row of zero.
    FoodQuantityInvalid {
        food_id: u32,
    },
    /// A letter whose intake is negative: a gut swallows, it does not give back.
    IntakeNegative,
    /// A letter whose odour reading, at this index, is outside [0, 1] - a bound fraction, so
    /// nothing else is a reading.
    OdourOutOfRange {
        index: u32,
    },
    /// A PROPRIOCEPTION length that cannot be a header plus whole contacts, or more contacts
    /// than the cap, or a count disagreeing with the length.
    RaggedProprioception {
        got: usize,
    },
    ContactsOverCap {
        count: u32,
    },
    ContactsLengthMismatch {
        count: u32,
        rows_by_length: usize,
    },
    /// A grounded byte that is neither 0 nor 1.
    InvalidGrounded(u8),
    /// A force, servo, intake, odour or contact value that is not finite.
    ProprioceptionNotFinite,
    /// A WELCOME whose dt or reflection attenuation is not finite (protocol v13).
    WelcomeNotFinite,
    /// A WELCOME whose reflection attenuation is finite but outside `[0, 1]`: a surface
    /// returns a fraction of what reaches it, never more and never less than nothing.
    ReflectionAttenuationOutOfRange,
    /// An ACTIONS intent or servo target that is not finite (protocol v13). The world clamps
    /// what is finite; a NaN has no clamp, so it never crosses the wire.
    ActionsNotFinite,
    /// An EVENT position or strength that is not finite (protocol v13).
    EventNotFinite,
    /// A role byte that is neither spectator nor creature host.
    InvalidRole(u8),
    /// An event kind byte no v1 end emits.
    InvalidEventKind(u8),
    /// A REFUSED with a reason nobody named.
    InvalidRefusalReason(u8),
    /// Reserved bytes must be zero. A nonzero one is either corruption or a future version
    /// talking to a past one, and both deserve refusal rather than a shrug.
    ReservedNotZero,
    /// A REZ count beyond its cap — refused before any row is read, because the one
    /// variable-size client input is exactly where parsers die.
    RezCountOverCap {
        vertices: u32,
        triangles: u32,
        materials: u32,
    },
    /// No choice of whole rows within the three REZ caps can fill this frame.
    RaggedRez {
        got: usize,
    },
    /// A REZ whose declared counts do not sum to its frame length.
    RezLengthMismatch {
        expected: usize,
        got: usize,
    },
    /// A triangle naming a vertex or material that does not exist.
    RezIndexOutOfRange {
        triangle: u32,
    },
    /// A REZ float that is not a real number. A NaN vertex entering a hierarchy poisons a
    /// traversal that fails somewhere else entirely, so it never crosses the wire.
    RezNotFinite,
    /// A chain of no segments, or of more than the cap - a creature has at least its head.
    RezSegmentCountOutOfRange {
        count: u32,
    },
    /// A spacing that is not finite, not positive for a chain, or not zero for a single body.
    RezSpacingInvalid,
    /// REZ declared servos that cannot be: a bound not finite or negative, or an angle
    /// without torque or torque without an angle.
    RezServoInvalid,
    /// A TICK_STATE row whose chain is empty or over the cap.
    SegmentCountOutOfRange {
        creature_id: u32,
        count: u32,
    },
    /// A TICK_STATE float - the head's or a segment's - that is not a real number.
    TickStateNotFinite {
        creature_id: u32,
    },
    /// A segment slot beyond the chain's length that is not all zero: a row's bytes are hashed
    /// and recorded, so a slot nobody means must not carry whatever was in memory.
    SegmentSlotNotZero {
        creature_id: u32,
    },
}

/// Why a message was refused at the sending end. Encode refuses exactly what decode refuses,
/// minus the errors only raw bytes can have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EncodeError {
    CountOverCap {
        count: usize,
    },
    /// A TICK_STATE header whose declared count disagrees with the rows actually supplied.
    CountRowsMismatch {
        count: u32,
        rows: usize,
    },
    /// The food refusals, sending side - exactly what decode refuses.
    FoodOverCap {
        count: usize,
    },
    FoodRowsMismatch {
        count: u32,
        rows: usize,
    },
    FoodNotFinite {
        food_id: u32,
    },
    FoodRadiusInvalid {
        food_id: u32,
    },
    FoodQuantityInvalid {
        food_id: u32,
    },
    IntakeNegative,
    OdourOutOfRange {
        index: u32,
    },
    InvalidRole(u8),
    InvalidEventKind(u8),
    /// A REFUSED with a reason nobody named.
    InvalidRefusalReason(u8),
    ReservedNotZero,
    /// The REZ refusals, sending side — encode refuses exactly what decode refuses.
    RezCountOverCap {
        vertices: u32,
        triangles: u32,
        materials: u32,
    },
    RezCountRowsMismatch,
    RezIndexOutOfRange {
        triangle: u32,
    },
    RezNotFinite,
    /// The PROPRIOCEPTION refusals, sending side.
    ContactsOverCap {
        count: usize,
    },
    ContactsRowsMismatch {
        count: u32,
        rows: usize,
    },
    /// The chain refusals, sending side - exactly what decode refuses.
    RezSegmentCountOutOfRange {
        count: u32,
    },
    RezSpacingInvalid,
    /// REZ declared servos that cannot be: a bound not finite or negative, or an angle
    /// without torque or torque without an angle.
    RezServoInvalid,
    SegmentCountOutOfRange {
        creature_id: u32,
        count: u32,
    },
    TickStateNotFinite {
        creature_id: u32,
    },
    SegmentSlotNotZero {
        creature_id: u32,
    },
    InvalidGrounded(u8),
    ProprioceptionNotFinite,
    /// The v13 refusals, sending side - exactly what decode refuses.
    WelcomeNotFinite,
    ReflectionAttenuationOutOfRange,
    ActionsNotFinite,
    EventNotFinite,
}

/// What a type byte's payload may look like, answerable from the three header bytes alone —
/// before any payload is read, copied or allocated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PayloadRule {
    /// The length must equal this exactly.
    Exact(usize),
    /// TICK_STATE: the length must be `header + creatures * row + foods * food row` for some
    /// `creatures <= TICK_STATE_MAX_CREATURES` and `foods <= TICK_STATE_MAX_FOOD`; the counts
    /// inside the header then judge the exact sum before any row is copied.
    TickState,
    /// REZ: its header plus whole vertex, triangle and material rows within their caps.
    /// The payload counts must then give the exact sum before any row is copied.
    Rez,
    /// PROPRIOCEPTION: `header + contacts * row` with `contacts <= CONTACTS_MAX`.
    Proprioception,
}

const PROPRIOCEPTION_HEADER_BYTES: usize = size_of::<Proprioception>();
const CONTACT_BYTES: usize = size_of::<Contact>();

/// A contact's thirteen floats in wire order: position, impulse, normal, depth, slip.
fn contact_values(contact: &Contact) -> impl Iterator<Item = f32> + '_ {
    contact
        .position
        .iter()
        .chain(contact.impulse.iter())
        .chain(contact.normal.iter())
        .chain(std::iter::once(&contact.depth))
        .chain(contact.slip.iter())
        .copied()
}

const TICK_HEADER_BYTES: usize = size_of::<TickStateHeader>();
const CREATURE_STATE_BYTES: usize = size_of::<CreatureState>();
const FOOD_STATE_BYTES: usize = size_of::<FoodState>();
const REZ_HEADER_BYTES: usize = size_of::<Rez>();

/// The largest legal TICK_STATE payload: every creature and a full larder (49,680 bytes).
const fn max_tick_state_payload_bytes() -> usize {
    TICK_HEADER_BYTES + TICK_STATE_MAX_CREATURES as usize * CREATURE_STATE_BYTES + TICK_STATE_MAX_FOOD as usize * FOOD_STATE_BYTES
}

/// Whether a TICK_STATE payload length can be a header plus whole creature rows and whole food
/// rows, each within its cap - the header-time gate, answerable before a byte of payload is
/// read. At most sixty-five trial splits, one per possible food count.
const fn tick_state_length_fits(length: usize) -> bool {
    if length < TICK_HEADER_BYTES || length > max_tick_state_payload_bytes() {
        return false;
    }
    let rows = length - TICK_HEADER_BYTES;
    let mut foods = 0;
    while foods <= TICK_STATE_MAX_FOOD as usize {
        let food_bytes = foods * FOOD_STATE_BYTES;
        if food_bytes > rows {
            return false;
        }
        let creature_bytes = rows - food_bytes;
        if creature_bytes.is_multiple_of(CREATURE_STATE_BYTES) && creature_bytes / CREATURE_STATE_BYTES <= TICK_STATE_MAX_CREATURES as usize {
            return true;
        }
        foods += 1;
    }
    false
}

const fn max_rez_payload_bytes() -> usize {
    REZ_HEADER_BYTES
        + REZ_MAX_VERTICES as usize * size_of::<RezVertex>()
        + REZ_MAX_TRIANGLES as usize * size_of::<RezTriangle>()
        + REZ_MAX_MATERIALS as usize * size_of::<RezMaterial>()
}

/// Whether whole rows under their caps can fill a REZ of this length. A material occupies
/// two triangle slots, so the two sections together can fill every whole slot up to their
/// combined cap. Start with enough vertices to leave at most that much. Four successive
/// vertex counts cover every possible alignment of 12-byte vertices against 16-byte slots.
const fn rez_length_fits(length: usize) -> bool {
    if length < REZ_HEADER_BYTES || length > max_rez_payload_bytes() {
        return false;
    }
    const VERTEX: usize = size_of::<RezVertex>();
    const SLOT: usize = size_of::<RezTriangle>();
    const _: () = assert!(size_of::<RezMaterial>() == 2 * SLOT);
    let rows = length - REZ_HEADER_BYTES;
    let tail_cap = max_rez_payload_bytes() - REZ_HEADER_BYTES - REZ_MAX_VERTICES as usize * VERTEX;
    if !rows.is_multiple_of(size_of::<u32>()) {
        return false;
    }
    let mut vertices = rows.saturating_sub(tail_cap).div_ceil(VERTEX);
    while vertices <= REZ_MAX_VERTICES as usize && vertices * VERTEX <= rows {
        if (rows - vertices * VERTEX).is_multiple_of(SLOT) {
            return true;
        }
        vertices += 1;
    }
    false
}

/// The most bytes any legal frame occupies on the wire, header included — a receive buffer this
/// big can hold anything a lawful end may send. Since v11 a full TICK_STATE outweighs a maximal
/// REZ (45,616); since v12 it is 49,680 bytes with a full larder. From v4 to v10 it was the
/// other way about.
#[must_use]
pub const fn max_frame_bytes() -> usize {
    let tick = max_tick_state_payload_bytes();
    let rez = max_rez_payload_bytes();
    FRAME_HEADER_BYTES + if rez > tick { rez } else { tick }
}

/// The three header bytes, decoded: payload length and raw type byte. The inverse of what
/// [`encode`] writes first.
#[must_use]
pub const fn decode_frame_header(header: [u8; 3]) -> (u16, u8) {
    (u16::from_le_bytes([header[0], header[1]]), header[2])
}

/// The rule a type byte's payload must satisfy, or the refusal for a type no v1 end speaks.
/// This is the before-any-copy gate: call it with the header bytes' type, check the length
/// against the answer, and only then read the payload.
pub const fn payload_rule(type_byte: u8) -> Result<PayloadRule, DecodeError> {
    match type_byte {
        t if t == MessageType::Hello as u8 => Ok(PayloadRule::Exact(size_of::<Hello>())),
        t if t == MessageType::Welcome as u8 => Ok(PayloadRule::Exact(size_of::<Welcome>())),
        t if t == MessageType::Rez as u8 => Ok(PayloadRule::Rez),
        t if t == MessageType::TickState as u8 => Ok(PayloadRule::TickState),
        t if t == MessageType::Actions as u8 => Ok(PayloadRule::Exact(size_of::<Actions>())),
        t if t == MessageType::Event as u8 => Ok(PayloadRule::Exact(size_of::<Event>())),
        t if t == MessageType::Derez as u8 => Ok(PayloadRule::Exact(size_of::<Derez>())),
        t if t == MessageType::Ping as u8 => Ok(PayloadRule::Exact(size_of::<Ping>())),
        t if t == MessageType::Pong as u8 => Ok(PayloadRule::Exact(size_of::<Pong>())),
        t if t == MessageType::Bye as u8 => Ok(PayloadRule::Exact(0)),
        t if t == MessageType::Proprioception as u8 => Ok(PayloadRule::Proprioception),
        t if t == MessageType::Refused as u8 => Ok(PayloadRule::Exact(size_of::<Refused>())),
        other => Err(DecodeError::UnknownOrReservedType(other)),
    }
}

/// The length check the rule implies, separated from [`payload_rule`] so the transport can run
/// it on the header alone and hang up without reading a byte of a hostile payload.
pub const fn check_length(rule: PayloadRule, length: usize) -> Result<(), DecodeError> {
    match rule {
        PayloadRule::Exact(expected) => {
            if length == expected {
                Ok(())
            } else {
                Err(DecodeError::WrongLength { expected, got: length })
            }
        }
        PayloadRule::TickState => {
            // Two row sizes share the frame since v12, so the length alone no longer names the
            // counts; it must still be some lawful split, and the counts inside then judge the
            // exact sum before a row is copied.
            if tick_state_length_fits(length) {
                Ok(())
            } else {
                Err(DecodeError::RaggedTickState { got: length })
            }
        }
        PayloadRule::Proprioception => {
            if length < PROPRIOCEPTION_HEADER_BYTES || !(length - PROPRIOCEPTION_HEADER_BYTES).is_multiple_of(CONTACT_BYTES) {
                return Err(DecodeError::RaggedProprioception { got: length });
            }
            let rows = (length - PROPRIOCEPTION_HEADER_BYTES) / CONTACT_BYTES;
            if rows > CONTACTS_MAX as usize {
                return Err(DecodeError::ContactsOverCap { count: rows as u32 });
            }
            Ok(())
        }
        PayloadRule::Rez => {
            // The header-time bound: the counts live inside the payload, so the exact sum is
            // judged in decode — but a frame that cannot possibly be a REZ dies here, before
            // the transport asks the socket for its payload.
            if !rez_length_fits(length) {
                Err(DecodeError::RaggedRez { got: length })
            } else {
                Ok(())
            }
        }
    }
}

/// A whole payload to a message, every refusal a named error, no panic on any input. The
/// payload must already have passed [`check_length`] for its rule; this function re-checks
/// rather than trusts, because "the caller surely validated" is how parsers die.
pub fn decode(type_byte: u8, payload: &[u8]) -> Result<Message, DecodeError> {
    let rule = payload_rule(type_byte)?;
    check_length(rule, payload.len())?;

    match rule {
        PayloadRule::TickState => decode_tick_state(payload),
        PayloadRule::Rez => decode_rez(payload),
        PayloadRule::Proprioception => decode_proprioception(payload),
        PayloadRule::Exact(_) => match type_byte {
            t if t == MessageType::Hello as u8 => decode_hello(payload),
            t if t == MessageType::Welcome as u8 => {
                if payload[28..32] != [0; 4] {
                    return Err(DecodeError::ReservedNotZero);
                }
                let welcome = Welcome {
                    current_tick: read_u64(payload, 0),
                    nominal_dt_seconds: read_f32(payload, 8),
                    client_id: read_u32(payload, 12),
                    world_fingerprint: read_u64(payload, 16),
                    reflection_attenuation: read_f32(payload, 24),
                    reserved0: [0; 4],
                };
                match judge_welcome(&welcome) {
                    WelcomeVerdict::Valid => Ok(Message::Welcome(welcome)),
                    WelcomeVerdict::NotFinite => Err(DecodeError::WelcomeNotFinite),
                    WelcomeVerdict::OutOfRange => Err(DecodeError::ReflectionAttenuationOutOfRange),
                }
            }
            t if t == MessageType::Actions as u8 => {
                if payload[92..96] != [0; 4] {
                    return Err(DecodeError::ReservedNotZero);
                }
                let actions = Actions {
                    tick: read_u64(payload, 0),
                    creature_id: read_u32(payload, 8),
                    desired_forward_speed: read_f32(payload, 12),
                    desired_turn_rate: read_f32(payload, 16),
                    vocalisation_strength: read_f32(payload, 20),
                    previous_forward_speed: read_f32(payload, 24),
                    previous_turn_rate: read_f32(payload, 28),
                    previous_vocalisation: read_f32(payload, 32),
                    joint_targets: read_f32x7(payload, 36),
                    previous_joint_targets: read_f32x7(payload, 64),
                    reserved0: [0; 4],
                };
                if actions_floats(&actions).any(|value| !value.is_finite()) {
                    return Err(DecodeError::ActionsNotFinite);
                }
                Ok(Message::Actions(actions))
            }
            t if t == MessageType::Event as u8 => decode_event(payload),
            t if t == MessageType::Derez as u8 => {
                if payload[12..16] != [0u8; 4] {
                    return Err(DecodeError::ReservedNotZero);
                }
                Ok(Message::Derez(Derez {
                    tick: read_u64(payload, 0),
                    creature_id: read_u32(payload, 8),
                    reserved0: [0; 4],
                }))
            }
            t if t == MessageType::Ping as u8 => Ok(Message::Ping(Ping { nonce: read_u64(payload, 0) })),
            t if t == MessageType::Pong as u8 => Ok(Message::Pong(Pong { nonce: read_u64(payload, 0) })),
            t if t == MessageType::Bye as u8 => Ok(Message::Bye),
            t if t == MessageType::Refused as u8 => {
                let reason = payload[12];
                if !is_refusal_reason(reason) {
                    return Err(DecodeError::InvalidRefusalReason(reason));
                }
                if payload[13..16] != [0u8; 3] {
                    return Err(DecodeError::ReservedNotZero);
                }
                Ok(Message::Refused(Refused {
                    tick: read_u64(payload, 0),
                    creature_id: read_u32(payload, 8),
                    reason,
                    reserved0: [0; 3],
                }))
            }
            other => Err(DecodeError::UnknownOrReservedType(other)),
        },
    }
}

fn decode_hello(payload: &[u8]) -> Result<Message, DecodeError> {
    let role = payload[36];
    if role != Role::Spectator as u8 && role != Role::CreatureHost as u8 {
        return Err(DecodeError::InvalidRole(role));
    }
    if payload[37..40] != [0u8; 3] {
        return Err(DecodeError::ReservedNotZero);
    }
    let mut fingerprint = [0u8; 32];
    fingerprint.copy_from_slice(&payload[4..36]);
    Ok(Message::Hello(Hello {
        protocol_version: read_u32(payload, 0),
        fingerprint,
        role,
        reserved0: [0; 3],
        world_fingerprint: read_u64(payload, 40),
    }))
}

/// The one variable-size client input, judged whole before a single row is copied: counts
/// against caps, the exact length against the counts, every index against its count, every
/// float for finiteness. Single-pass, refuses entire — the shape that survives its postmortems.
fn decode_rez(payload: &[u8]) -> Result<Message, DecodeError> {
    let header = Rez {
        creature_id: read_u32(payload, 0),
        max_forward_speed: read_f32(payload, 4),
        max_turn_rate: read_f32(payload, 8),
        max_vocalisation_strength: read_f32(payload, 12),
        max_contact_count: read_u32(payload, 16),
        vertex_count: read_u32(payload, 20),
        triangle_count: read_u32(payload, 24),
        material_count: read_u32(payload, 28),
        segment_count: read_u32(payload, 32),
        segment_spacing: read_f32(payload, 36),
        max_joint_angle: read_f32(payload, 40),
        max_joint_torque: read_f32(payload, 44),
    };

    if header.vertex_count > REZ_MAX_VERTICES || header.triangle_count > REZ_MAX_TRIANGLES || header.material_count > REZ_MAX_MATERIALS {
        return Err(DecodeError::RezCountOverCap {
            vertices: header.vertex_count,
            triangles: header.triangle_count,
            materials: header.material_count,
        });
    }

    let expected = REZ_HEADER_BYTES
        + header.vertex_count as usize * size_of::<RezVertex>()
        + header.triangle_count as usize * size_of::<RezTriangle>()
        + header.material_count as usize * size_of::<RezMaterial>();
    if payload.len() != expected {
        return Err(DecodeError::RezLengthMismatch { expected, got: payload.len() });
    }

    if !header.max_forward_speed.is_finite() || !header.max_turn_rate.is_finite() || !header.max_vocalisation_strength.is_finite() {
        return Err(DecodeError::RezNotFinite);
    }
    if header.segment_count == 0 || header.segment_count > SEGMENTS_MAX {
        return Err(DecodeError::RezSegmentCountOutOfRange { count: header.segment_count });
    }
    if !spacing_fits(header.segment_count, header.segment_spacing) {
        return Err(DecodeError::RezSpacingInvalid);
    }
    if !servos_fit(header.max_joint_angle, header.max_joint_torque) {
        return Err(DecodeError::RezServoInvalid);
    }

    let mut at = REZ_HEADER_BYTES;
    let mut vertices = Vec::with_capacity(header.vertex_count as usize);
    for _ in 0..header.vertex_count {
        let position = [read_f32(payload, at), read_f32(payload, at + 4), read_f32(payload, at + 8)];
        if position.iter().any(|axis| !axis.is_finite()) {
            return Err(DecodeError::RezNotFinite);
        }
        vertices.push(RezVertex { position });
        at += size_of::<RezVertex>();
    }

    let mut triangles = Vec::with_capacity(header.triangle_count as usize);
    for index in 0..header.triangle_count {
        let corner = [read_u32(payload, at), read_u32(payload, at + 4), read_u32(payload, at + 8)];
        let material = read_u32(payload, at + 12);
        if corner.iter().any(|vertex| *vertex >= header.vertex_count) || material >= header.material_count {
            return Err(DecodeError::RezIndexOutOfRange { triangle: index });
        }
        triangles.push(RezTriangle { vertices: corner, material });
        at += size_of::<RezTriangle>();
    }

    let mut materials = Vec::with_capacity(header.material_count as usize);
    for _ in 0..header.material_count {
        let material = RezMaterial {
            colour: [read_f32(payload, at), read_f32(payload, at + 4), read_f32(payload, at + 8)],
            index_of_refraction: read_f32(payload, at + 12),
            emission: [read_f32(payload, at + 16), read_f32(payload, at + 20), read_f32(payload, at + 24)],
            transmission: read_f32(payload, at + 28),
        };
        let fields = [
            material.colour[0],
            material.colour[1],
            material.colour[2],
            material.index_of_refraction,
            material.emission[0],
            material.emission[1],
            material.emission[2],
            material.transmission,
        ];
        if fields.iter().any(|field| !field.is_finite()) {
            return Err(DecodeError::RezNotFinite);
        }
        materials.push(material);
        at += size_of::<RezMaterial>();
    }

    Ok(Message::Rez {
        header,
        vertices,
        triangles,
        materials,
    })
}

/// The reasons a REFUSED may name - the enum's values, and nothing else.
const fn is_refusal_reason(reason: u8) -> bool {
    reason == RefusalReason::Owned as u8 || reason == RefusalReason::Full as u8 || reason == RefusalReason::Crowded as u8 || reason == RefusalReason::Bounds as u8
}

/// The kinds an EVENT may name - the enum's values, and nothing else.
const fn is_event_kind(kind: u8) -> bool {
    kind == EventKind::Vocalisation as u8 || kind == EventKind::Scratch as u8 || kind == EventKind::FoodGone as u8
}

fn decode_event(payload: &[u8]) -> Result<Message, DecodeError> {
    let kind = payload[28];
    if !is_event_kind(kind) {
        return Err(DecodeError::InvalidEventKind(kind));
    }
    if payload[29..32] != [0u8; 3] {
        return Err(DecodeError::ReservedNotZero);
    }
    let event = Event {
        tick: read_u64(payload, 0),
        position: [read_f32(payload, 8), read_f32(payload, 12), read_f32(payload, 16)],
        strength: read_f32(payload, 20),
        creature_id: read_u32(payload, 24),
        kind,
        reserved0: [0; 3],
    };
    if event_floats(&event).any(|value| !value.is_finite()) {
        return Err(DecodeError::EventNotFinite);
    }
    Ok(Message::Event(event))
}

/// What a WELCOME's two floats may be, both ways (protocol v13): finite, and the reflection
/// attenuation a fraction in `[0, 1]`. The dt is judged finite only - its value is the world's,
/// and the world fingerprint already pins the one the client agreed to.
enum WelcomeVerdict {
    Valid,
    NotFinite,
    OutOfRange,
}

fn judge_welcome(welcome: &Welcome) -> WelcomeVerdict {
    if !welcome.nominal_dt_seconds.is_finite() || !welcome.reflection_attenuation.is_finite() {
        WelcomeVerdict::NotFinite
    } else if !(0.0..=1.0).contains(&welcome.reflection_attenuation) {
        WelcomeVerdict::OutOfRange
    } else {
        WelcomeVerdict::Valid
    }
}

/// An ACTIONS' floats in wire order, for the finiteness judgement (protocol v13).
fn actions_floats(actions: &Actions) -> impl Iterator<Item = f32> + '_ {
    [
        actions.desired_forward_speed,
        actions.desired_turn_rate,
        actions.vocalisation_strength,
        actions.previous_forward_speed,
        actions.previous_turn_rate,
        actions.previous_vocalisation,
    ]
    .into_iter()
    .chain(actions.joint_targets.iter().copied())
    .chain(actions.previous_joint_targets.iter().copied())
}

/// An EVENT's floats in wire order, for the finiteness judgement (protocol v13).
fn event_floats(event: &Event) -> impl Iterator<Item = f32> + '_ {
    event.position.iter().copied().chain(std::iter::once(event.strength))
}

fn decode_proprioception(payload: &[u8]) -> Result<Message, DecodeError> {
    let grounded = payload[12];
    if grounded > 1 {
        return Err(DecodeError::InvalidGrounded(grounded));
    }
    if payload[13..16] != [0u8; 3] {
        return Err(DecodeError::ReservedNotZero);
    }
    let count = read_u32(payload, 96);
    let rows_by_length = (payload.len() - PROPRIOCEPTION_HEADER_BYTES) / CONTACT_BYTES;
    if count as usize != rows_by_length {
        return Err(DecodeError::ContactsLengthMismatch { count, rows_by_length });
    }
    let specific_force = [read_f32(payload, 16), read_f32(payload, 20), read_f32(payload, 24)];
    if specific_force.iter().any(|axis| !axis.is_finite()) {
        return Err(DecodeError::ProprioceptionNotFinite);
    }
    // v14: the rotation sense, judged exactly as the force is.
    let angular_velocity = [read_f32(payload, 28), read_f32(payload, 32), read_f32(payload, 36)];
    if angular_velocity.iter().any(|axis| !axis.is_finite()) {
        return Err(DecodeError::ProprioceptionNotFinite);
    }
    let joint_angles = read_f32x7(payload, 40);
    if joint_angles.iter().any(|angle| !angle.is_finite()) {
        return Err(DecodeError::ProprioceptionNotFinite);
    }
    let joint_torques = read_f32x7(payload, 68);
    if joint_torques.iter().any(|torque| !torque.is_finite()) {
        return Err(DecodeError::ProprioceptionNotFinite);
    }
    let intake = read_f32(payload, 100);
    let mut odour = [0.0f32; ODOUR_READINGS];
    for (index, reading) in odour.iter_mut().enumerate() {
        *reading = read_f32(payload, 104 + index * 4);
    }
    match judge_chemoreception(intake, &odour) {
        Ok(()) => {}
        Err(Chemoreception::NotFinite) => return Err(DecodeError::ProprioceptionNotFinite),
        Err(Chemoreception::IntakeNegative) => return Err(DecodeError::IntakeNegative),
        Err(Chemoreception::OdourOutOfRange(index)) => return Err(DecodeError::OdourOutOfRange { index }),
    }
    let mut contacts = Vec::with_capacity(rows_by_length);
    for row in 0..rows_by_length {
        let at = PROPRIOCEPTION_HEADER_BYTES + row * CONTACT_BYTES;
        let contact = Contact {
            position: [read_f32(payload, at), read_f32(payload, at + 4), read_f32(payload, at + 8)],
            impulse: [read_f32(payload, at + 12), read_f32(payload, at + 16), read_f32(payload, at + 20)],
            normal: [read_f32(payload, at + 24), read_f32(payload, at + 28), read_f32(payload, at + 32)],
            depth: read_f32(payload, at + 36),
            slip: [read_f32(payload, at + 40), read_f32(payload, at + 44), read_f32(payload, at + 48)],
        };
        if contact_values(&contact).any(|value| !value.is_finite()) {
            return Err(DecodeError::ProprioceptionNotFinite);
        }
        contacts.push(contact);
    }
    Ok(Message::Proprioception {
        header: Proprioception {
            tick: read_u64(payload, 0),
            creature_id: read_u32(payload, 8),
            grounded,
            reserved0: [0; 3],
            specific_force,
            angular_velocity,
            joint_angles,
            joint_torques,
            contact_count: count,
            intake,
            odour,
        },
        contacts,
    })
}

/// Why the letter's chemoreception was refused; each end turns it into its own vocabulary.
enum Chemoreception {
    NotFinite,
    IntakeNegative,
    OdourOutOfRange(u32),
}

/// The letter's chemoreception, both ways: every value finite, the intake not negative, every
/// odour reading a bound fraction in [0, 1].
fn judge_chemoreception(intake: f32, odour: &[f32; ODOUR_READINGS]) -> Result<(), Chemoreception> {
    if !intake.is_finite() || odour.iter().any(|reading| !reading.is_finite()) {
        return Err(Chemoreception::NotFinite);
    }
    if intake < 0.0 {
        return Err(Chemoreception::IntakeNegative);
    }
    if let Some(index) = odour.iter().position(|reading| !(0.0..=1.0).contains(reading)) {
        #[allow(clippy::cast_possible_truncation)]
        return Err(Chemoreception::OdourOutOfRange(index as u32));
    }
    Ok(())
}

/// Why a food row was refused; each end turns it into its own vocabulary.
enum FoodVerdict {
    NotFinite,
    RadiusInvalid,
    QuantityInvalid,
}

/// One orb's row, both ways: every float finite, the radius strictly positive, the quantity in
/// (0, 1] - an orb eaten to nothing is gone, with its event, not carried as a row of zero.
fn judge_food(food: &FoodState) -> Result<(), FoodVerdict> {
    if food.position.iter().chain([&food.radius, &food.quantity]).any(|value| !value.is_finite()) {
        return Err(FoodVerdict::NotFinite);
    }
    if food.radius <= 0.0 {
        return Err(FoodVerdict::RadiusInvalid);
    }
    if !(food.quantity > 0.0 && food.quantity <= 1.0) {
        return Err(FoodVerdict::QuantityInvalid);
    }
    Ok(())
}

/// The servos' bounds as REZ may declare them: both finite and non-negative, and zero
/// together or set together - a servo with no torque, or torque with no swing, is a body
/// describing an actuator it does not have.
fn servos_fit(max_joint_angle: f32, max_joint_torque: f32) -> bool {
    max_joint_angle.is_finite()
        && max_joint_torque.is_finite()
        && max_joint_angle >= 0.0
        && max_joint_torque >= 0.0
        && ((max_joint_angle == 0.0) == (max_joint_torque == 0.0))
}

/// The spacing rule: finite always; zero for a chain of one, strictly positive otherwise.
fn spacing_fits(segment_count: u32, spacing: f32) -> bool {
    spacing.is_finite() && if segment_count > 1 { spacing > 0.0 } else { spacing == 0.0 }
}

/// The head's nine floats and every trailing pose in wire order, for the finiteness judgement.
fn state_floats(state: &CreatureState) -> impl Iterator<Item = f32> + '_ {
    state
        .position
        .iter()
        .copied()
        .chain([state.yaw, state.pitch])
        .chain(state.velocity.iter().copied())
        .chain([state.yaw_rate, state.vocalisation])
        .chain(state.segments.iter().flat_map(|pose| pose.position.iter().copied().chain([pose.yaw, pose.pitch])))
}

/// Why a creature row was refused; each end turns it into its own vocabulary.
enum StateVerdict {
    /// The chain is empty or over the cap; the count it declared.
    SegmentCountOutOfRange(u32),
    NotFinite,
    SlotNotZero,
}

/// The chain rules of one row, both ways: a count in range, every float finite, every slot
/// beyond the chain all zero.
fn judge_state(state: &CreatureState) -> Result<(), StateVerdict> {
    if state.segment_count == 0 || state.segment_count > SEGMENTS_MAX {
        return Err(StateVerdict::SegmentCountOutOfRange(state.segment_count));
    }
    if state_floats(state).any(|value| !value.is_finite()) {
        return Err(StateVerdict::NotFinite);
    }
    let meaningful = (state.segment_count - 1) as usize;
    if state.segments[meaningful..]
        .iter()
        .any(|pose| pose.position.iter().any(|axis| axis.to_bits() != 0) || pose.yaw.to_bits() != 0 || pose.pitch.to_bits() != 0)
    {
        return Err(StateVerdict::SlotNotZero);
    }
    Ok(())
}

fn decode_tick_state(payload: &[u8]) -> Result<Message, DecodeError> {
    let count = read_u32(payload, 8);
    let food_count = read_u32(payload, 12);
    if count > TICK_STATE_MAX_CREATURES {
        return Err(DecodeError::CountOverCap { count });
    }
    if food_count > TICK_STATE_MAX_FOOD {
        return Err(DecodeError::FoodOverCap { count: food_count });
    }
    // Both counts are capped, so the sum cannot overflow; it must equal the length exactly.
    let expected = TICK_HEADER_BYTES + count as usize * CREATURE_STATE_BYTES + food_count as usize * FOOD_STATE_BYTES;
    if payload.len() != expected {
        return Err(DecodeError::CountLengthMismatch {
            creatures: count,
            foods: food_count,
            expected,
            got: payload.len(),
        });
    }

    let mut states = Vec::with_capacity(count as usize);
    for row in 0..count as usize {
        let at = TICK_HEADER_BYTES + row * CREATURE_STATE_BYTES;
        let mut state = CreatureState {
            creature_id: read_u32(payload, at),
            position: [read_f32(payload, at + 4), read_f32(payload, at + 8), read_f32(payload, at + 12)],
            yaw: read_f32(payload, at + 16),
            pitch: read_f32(payload, at + 20),
            velocity: [read_f32(payload, at + 24), read_f32(payload, at + 28), read_f32(payload, at + 32)],
            yaw_rate: read_f32(payload, at + 36),
            vocalisation: read_f32(payload, at + 40),
            segment_count: read_u32(payload, at + 44),
            segments: [SegmentPose::default(); TRAILING_SEGMENTS_MAX],
        };
        for (slot, pose) in state.segments.iter_mut().enumerate() {
            let base = at + 48 + slot * size_of::<SegmentPose>();
            pose.position = [read_f32(payload, base), read_f32(payload, base + 4), read_f32(payload, base + 8)];
            pose.yaw = read_f32(payload, base + 12);
            pose.pitch = read_f32(payload, base + 16);
        }
        match judge_state(&state) {
            Ok(()) => {}
            Err(StateVerdict::SegmentCountOutOfRange(count)) => {
                return Err(DecodeError::SegmentCountOutOfRange {
                    creature_id: state.creature_id,
                    count,
                });
            }
            Err(StateVerdict::NotFinite) => {
                return Err(DecodeError::TickStateNotFinite { creature_id: state.creature_id });
            }
            Err(StateVerdict::SlotNotZero) => {
                return Err(DecodeError::SegmentSlotNotZero { creature_id: state.creature_id });
            }
        }
        states.push(state);
    }
    let mut foods = Vec::with_capacity(food_count as usize);
    for row in 0..food_count as usize {
        let at = TICK_HEADER_BYTES + count as usize * CREATURE_STATE_BYTES + row * FOOD_STATE_BYTES;
        let food = FoodState {
            food_id: read_u32(payload, at),
            position: [read_f32(payload, at + 4), read_f32(payload, at + 8), read_f32(payload, at + 12)],
            radius: read_f32(payload, at + 16),
            quantity: read_f32(payload, at + 20),
        };
        match judge_food(&food) {
            Ok(()) => {}
            Err(FoodVerdict::NotFinite) => return Err(DecodeError::FoodNotFinite { food_id: food.food_id }),
            Err(FoodVerdict::RadiusInvalid) => return Err(DecodeError::FoodRadiusInvalid { food_id: food.food_id }),
            Err(FoodVerdict::QuantityInvalid) => return Err(DecodeError::FoodQuantityInvalid { food_id: food.food_id }),
        }
        foods.push(food);
    }
    Ok(Message::TickState {
        header: TickStateHeader {
            tick: read_u64(payload, 0),
            creature_count: count,
            food_count,
        },
        states,
        foods,
    })
}

/// A message to a whole frame — header and payload — appended to `out`. Refuses exactly what
/// [`decode`] refuses: an invalid frame from this end is unrepresentable, not unlikely.
pub fn encode(message: &Message, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    match message {
        Message::Hello(hello) => {
            if hello.role != Role::Spectator as u8 && hello.role != Role::CreatureHost as u8 {
                return Err(EncodeError::InvalidRole(hello.role));
            }
            if hello.reserved0 != [0; 3] {
                return Err(EncodeError::ReservedNotZero);
            }
            frame_header(out, MessageType::Hello, size_of::<Hello>());
            out.extend_from_slice(&hello.protocol_version.to_le_bytes());
            out.extend_from_slice(&hello.fingerprint);
            out.push(hello.role);
            out.extend_from_slice(&hello.reserved0);
            out.extend_from_slice(&hello.world_fingerprint.to_le_bytes());
        }
        Message::Welcome(welcome) => {
            if welcome.reserved0 != [0; 4] {
                return Err(EncodeError::ReservedNotZero);
            }
            match judge_welcome(welcome) {
                WelcomeVerdict::Valid => {}
                WelcomeVerdict::NotFinite => return Err(EncodeError::WelcomeNotFinite),
                WelcomeVerdict::OutOfRange => return Err(EncodeError::ReflectionAttenuationOutOfRange),
            }
            frame_header(out, MessageType::Welcome, size_of::<Welcome>());
            out.extend_from_slice(&welcome.current_tick.to_le_bytes());
            out.extend_from_slice(&welcome.nominal_dt_seconds.to_le_bytes());
            out.extend_from_slice(&welcome.client_id.to_le_bytes());
            out.extend_from_slice(&welcome.world_fingerprint.to_le_bytes());
            out.extend_from_slice(&welcome.reflection_attenuation.to_le_bytes());
            out.extend_from_slice(&welcome.reserved0);
        }
        Message::Rez {
            header,
            vertices,
            triangles,
            materials,
        } => {
            if header.vertex_count > REZ_MAX_VERTICES || header.triangle_count > REZ_MAX_TRIANGLES || header.material_count > REZ_MAX_MATERIALS {
                return Err(EncodeError::RezCountOverCap {
                    vertices: header.vertex_count,
                    triangles: header.triangle_count,
                    materials: header.material_count,
                });
            }
            if header.vertex_count as usize != vertices.len() || header.triangle_count as usize != triangles.len() || header.material_count as usize != materials.len() {
                return Err(EncodeError::RezCountRowsMismatch);
            }
            if !header.max_forward_speed.is_finite() || !header.max_turn_rate.is_finite() || !header.max_vocalisation_strength.is_finite() {
                return Err(EncodeError::RezNotFinite);
            }
            if header.segment_count == 0 || header.segment_count > SEGMENTS_MAX {
                return Err(EncodeError::RezSegmentCountOutOfRange { count: header.segment_count });
            }
            if !spacing_fits(header.segment_count, header.segment_spacing) {
                return Err(EncodeError::RezSpacingInvalid);
            }
            if !servos_fit(header.max_joint_angle, header.max_joint_torque) {
                return Err(EncodeError::RezServoInvalid);
            }
            for (index, triangle) in triangles.iter().enumerate() {
                if triangle.vertices.iter().any(|vertex| *vertex >= header.vertex_count) || triangle.material >= header.material_count {
                    #[allow(clippy::cast_possible_truncation)]
                    return Err(EncodeError::RezIndexOutOfRange { triangle: index as u32 });
                }
            }
            for vertex in vertices {
                if vertex.position.iter().any(|axis| !axis.is_finite()) {
                    return Err(EncodeError::RezNotFinite);
                }
            }
            for material in materials {
                let fields = [
                    material.colour[0],
                    material.colour[1],
                    material.colour[2],
                    material.index_of_refraction,
                    material.emission[0],
                    material.emission[1],
                    material.emission[2],
                    material.transmission,
                ];
                if fields.iter().any(|field| !field.is_finite()) {
                    return Err(EncodeError::RezNotFinite);
                }
            }

            let bytes =
                REZ_HEADER_BYTES + vertices.len() * size_of::<RezVertex>() + triangles.len() * size_of::<RezTriangle>() + materials.len() * size_of::<RezMaterial>();
            frame_header(out, MessageType::Rez, bytes);
            out.extend_from_slice(&header.creature_id.to_le_bytes());
            out.extend_from_slice(&header.max_forward_speed.to_le_bytes());
            out.extend_from_slice(&header.max_turn_rate.to_le_bytes());
            out.extend_from_slice(&header.max_vocalisation_strength.to_le_bytes());
            out.extend_from_slice(&header.max_contact_count.to_le_bytes());
            out.extend_from_slice(&header.vertex_count.to_le_bytes());
            out.extend_from_slice(&header.triangle_count.to_le_bytes());
            out.extend_from_slice(&header.material_count.to_le_bytes());
            out.extend_from_slice(&header.segment_count.to_le_bytes());
            out.extend_from_slice(&header.segment_spacing.to_le_bytes());
            out.extend_from_slice(&header.max_joint_angle.to_le_bytes());
            out.extend_from_slice(&header.max_joint_torque.to_le_bytes());
            for vertex in vertices {
                for axis in vertex.position {
                    out.extend_from_slice(&axis.to_le_bytes());
                }
            }
            for triangle in triangles {
                for corner in triangle.vertices {
                    out.extend_from_slice(&corner.to_le_bytes());
                }
                out.extend_from_slice(&triangle.material.to_le_bytes());
            }
            for material in materials {
                for channel in material.colour {
                    out.extend_from_slice(&channel.to_le_bytes());
                }
                out.extend_from_slice(&material.index_of_refraction.to_le_bytes());
                for channel in material.emission {
                    out.extend_from_slice(&channel.to_le_bytes());
                }
                out.extend_from_slice(&material.transmission.to_le_bytes());
            }
        }
        Message::TickState { header, states, foods } => {
            if states.len() > TICK_STATE_MAX_CREATURES as usize {
                return Err(EncodeError::CountOverCap { count: states.len() });
            }
            if foods.len() > TICK_STATE_MAX_FOOD as usize {
                return Err(EncodeError::FoodOverCap { count: foods.len() });
            }
            if header.food_count as usize != foods.len() {
                return Err(EncodeError::FoodRowsMismatch {
                    count: header.food_count,
                    rows: foods.len(),
                });
            }
            if header.creature_count as usize != states.len() {
                // A header disagreeing with its own rows is the mismatch decode refuses — named
                // as what it is, not mislabelled as a cap violation.
                return Err(EncodeError::CountRowsMismatch {
                    count: header.creature_count,
                    rows: states.len(),
                });
            }
            for state in states {
                match judge_state(state) {
                    Ok(()) => {}
                    Err(StateVerdict::SegmentCountOutOfRange(count)) => {
                        return Err(EncodeError::SegmentCountOutOfRange {
                            creature_id: state.creature_id,
                            count,
                        });
                    }
                    Err(StateVerdict::NotFinite) => {
                        return Err(EncodeError::TickStateNotFinite { creature_id: state.creature_id });
                    }
                    Err(StateVerdict::SlotNotZero) => {
                        return Err(EncodeError::SegmentSlotNotZero { creature_id: state.creature_id });
                    }
                }
            }
            for food in foods {
                match judge_food(food) {
                    Ok(()) => {}
                    Err(FoodVerdict::NotFinite) => return Err(EncodeError::FoodNotFinite { food_id: food.food_id }),
                    Err(FoodVerdict::RadiusInvalid) => return Err(EncodeError::FoodRadiusInvalid { food_id: food.food_id }),
                    Err(FoodVerdict::QuantityInvalid) => return Err(EncodeError::FoodQuantityInvalid { food_id: food.food_id }),
                }
            }
            frame_header(
                out,
                MessageType::TickState,
                TICK_HEADER_BYTES + states.len() * CREATURE_STATE_BYTES + foods.len() * FOOD_STATE_BYTES,
            );
            out.extend_from_slice(&header.tick.to_le_bytes());
            out.extend_from_slice(&header.creature_count.to_le_bytes());
            out.extend_from_slice(&header.food_count.to_le_bytes());
            for state in states {
                out.extend_from_slice(&state.creature_id.to_le_bytes());
                for axis in state.position {
                    out.extend_from_slice(&axis.to_le_bytes());
                }
                out.extend_from_slice(&state.yaw.to_le_bytes());
                out.extend_from_slice(&state.pitch.to_le_bytes());
                for axis in state.velocity {
                    out.extend_from_slice(&axis.to_le_bytes());
                }
                out.extend_from_slice(&state.yaw_rate.to_le_bytes());
                out.extend_from_slice(&state.vocalisation.to_le_bytes());
                out.extend_from_slice(&state.segment_count.to_le_bytes());
                for pose in &state.segments {
                    for axis in pose.position {
                        out.extend_from_slice(&axis.to_le_bytes());
                    }
                    out.extend_from_slice(&pose.yaw.to_le_bytes());
                    out.extend_from_slice(&pose.pitch.to_le_bytes());
                }
            }
            for food in foods {
                out.extend_from_slice(&food.food_id.to_le_bytes());
                for axis in food.position {
                    out.extend_from_slice(&axis.to_le_bytes());
                }
                out.extend_from_slice(&food.radius.to_le_bytes());
                out.extend_from_slice(&food.quantity.to_le_bytes());
            }
        }
        Message::Actions(actions) => {
            if actions.reserved0 != [0; 4] {
                return Err(EncodeError::ReservedNotZero);
            }
            if actions_floats(actions).any(|value| !value.is_finite()) {
                return Err(EncodeError::ActionsNotFinite);
            }
            frame_header(out, MessageType::Actions, size_of::<Actions>());
            out.extend_from_slice(&actions.tick.to_le_bytes());
            out.extend_from_slice(&actions.creature_id.to_le_bytes());
            out.extend_from_slice(&actions.desired_forward_speed.to_le_bytes());
            out.extend_from_slice(&actions.desired_turn_rate.to_le_bytes());
            out.extend_from_slice(&actions.vocalisation_strength.to_le_bytes());
            out.extend_from_slice(&actions.previous_forward_speed.to_le_bytes());
            out.extend_from_slice(&actions.previous_turn_rate.to_le_bytes());
            out.extend_from_slice(&actions.previous_vocalisation.to_le_bytes());
            for target in &actions.joint_targets {
                out.extend_from_slice(&target.to_le_bytes());
            }
            for target in &actions.previous_joint_targets {
                out.extend_from_slice(&target.to_le_bytes());
            }
            out.extend_from_slice(&actions.reserved0);
        }
        Message::Event(event) => {
            if !is_event_kind(event.kind) {
                return Err(EncodeError::InvalidEventKind(event.kind));
            }
            if event.reserved0 != [0; 3] {
                return Err(EncodeError::ReservedNotZero);
            }
            if event_floats(event).any(|value| !value.is_finite()) {
                return Err(EncodeError::EventNotFinite);
            }
            frame_header(out, MessageType::Event, size_of::<Event>());
            out.extend_from_slice(&event.tick.to_le_bytes());
            for axis in event.position {
                out.extend_from_slice(&axis.to_le_bytes());
            }
            out.extend_from_slice(&event.strength.to_le_bytes());
            out.extend_from_slice(&event.creature_id.to_le_bytes());
            out.push(event.kind);
            out.extend_from_slice(&event.reserved0);
        }
        Message::Proprioception { header, contacts } => {
            if contacts.len() > CONTACTS_MAX as usize {
                return Err(EncodeError::ContactsOverCap { count: contacts.len() });
            }
            if header.contact_count as usize != contacts.len() {
                return Err(EncodeError::ContactsRowsMismatch {
                    count: header.contact_count,
                    rows: contacts.len(),
                });
            }
            if header.grounded > 1 {
                return Err(EncodeError::InvalidGrounded(header.grounded));
            }
            if header.reserved0 != [0; 3] {
                return Err(EncodeError::ReservedNotZero);
            }
            if header.specific_force.iter().any(|axis| !axis.is_finite())
                || header.angular_velocity.iter().any(|axis| !axis.is_finite())
                || header.joint_angles.iter().any(|angle| !angle.is_finite())
                || header.joint_torques.iter().any(|torque| !torque.is_finite())
                || contacts.iter().any(|contact| contact_values(contact).any(|value| !value.is_finite()))
            {
                return Err(EncodeError::ProprioceptionNotFinite);
            }
            match judge_chemoreception(header.intake, &header.odour) {
                Ok(()) => {}
                Err(Chemoreception::NotFinite) => return Err(EncodeError::ProprioceptionNotFinite),
                Err(Chemoreception::IntakeNegative) => return Err(EncodeError::IntakeNegative),
                Err(Chemoreception::OdourOutOfRange(index)) => return Err(EncodeError::OdourOutOfRange { index }),
            }
            frame_header(out, MessageType::Proprioception, PROPRIOCEPTION_HEADER_BYTES + contacts.len() * CONTACT_BYTES);
            out.extend_from_slice(&header.tick.to_le_bytes());
            out.extend_from_slice(&header.creature_id.to_le_bytes());
            out.push(header.grounded);
            out.extend_from_slice(&[0; 3]);
            for axis in header.specific_force {
                out.extend_from_slice(&axis.to_le_bytes());
            }
            for axis in header.angular_velocity {
                out.extend_from_slice(&axis.to_le_bytes());
            }
            for angle in header.joint_angles {
                out.extend_from_slice(&angle.to_le_bytes());
            }
            for torque in header.joint_torques {
                out.extend_from_slice(&torque.to_le_bytes());
            }
            out.extend_from_slice(&header.contact_count.to_le_bytes());
            out.extend_from_slice(&header.intake.to_le_bytes());
            for reading in header.odour {
                out.extend_from_slice(&reading.to_le_bytes());
            }
            for contact in contacts {
                for value in contact_values(contact) {
                    out.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
        Message::Derez(derez) => {
            if derez.reserved0 != [0; 4] {
                return Err(EncodeError::ReservedNotZero);
            }
            frame_header(out, MessageType::Derez, size_of::<Derez>());
            out.extend_from_slice(&derez.tick.to_le_bytes());
            out.extend_from_slice(&derez.creature_id.to_le_bytes());
            out.extend_from_slice(&derez.reserved0);
        }
        Message::Refused(refused) => {
            if !is_refusal_reason(refused.reason) {
                return Err(EncodeError::InvalidRefusalReason(refused.reason));
            }
            if refused.reserved0 != [0; 3] {
                return Err(EncodeError::ReservedNotZero);
            }
            frame_header(out, MessageType::Refused, size_of::<Refused>());
            out.extend_from_slice(&refused.tick.to_le_bytes());
            out.extend_from_slice(&refused.creature_id.to_le_bytes());
            out.push(refused.reason);
            out.extend_from_slice(&refused.reserved0);
        }
        Message::Ping(ping) => {
            frame_header(out, MessageType::Ping, size_of::<Ping>());
            out.extend_from_slice(&ping.nonce.to_le_bytes());
        }
        Message::Pong(pong) => {
            frame_header(out, MessageType::Pong, size_of::<Pong>());
            out.extend_from_slice(&pong.nonce.to_le_bytes());
        }
        Message::Bye => frame_header(out, MessageType::Bye, 0),
    }
    Ok(())
}

/// The three header bytes. `length` is always a validated payload size well under the u16
/// ceiling — the protocol asserts pin that — so the cast cannot truncate.
fn frame_header(out: &mut Vec<u8>, message: MessageType, length: usize) {
    let length = length as u16;
    out.extend_from_slice(&length.to_le_bytes());
    out.push(message as u8);
}

// Field readers. Callers have already proved the payload long enough through check_length, and
// each reader re-proves it structurally: a wrong offset is a slice-bounds panic in every test
// run rather than a silent misread. The panic is unreachable from any input that passed the
// length gate, which the never-panics test demonstrates by bombardment.
fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn read_u64(bytes: &[u8], at: usize) -> u64 {
    let mut eight = [0u8; 8];
    eight.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(eight)
}

/// Seven floats in a row, one per joint: the shape of the servo targets, angles and torques.
fn read_f32x7(payload: &[u8], at: usize) -> [f32; 7] {
    let mut out = [0.0f32; 7];
    for (index, value) in out.iter_mut().enumerate() {
        *value = read_f32(payload, at + index * 4);
    }
    out
}

fn read_f32(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{FRAME_PAYLOAD_LIMIT, PROTOCOL_VERSION};

    fn sample_hello() -> Message {
        Message::Hello(Hello {
            protocol_version: PROTOCOL_VERSION,
            fingerprint: [0xA5; 32],
            role: Role::CreatureHost as u8,
            reserved0: [0; 3],
            world_fingerprint: 0x5EED,
        })
    }

    /// A REZ with every count as asked, each triangle indexing real vertices and a real
    /// material - the body the tests rez, up to the largest one the wire admits.
    fn sample_rez(vertices: u32, triangles: u32, materials: u32) -> Message {
        let header = Rez {
            creature_id: 42,
            max_forward_speed: 1.0,
            max_turn_rate: 1.5,
            max_vocalisation_strength: 1.0,
            max_contact_count: 4,
            vertex_count: vertices,
            triangle_count: triangles,
            material_count: materials,
            segment_count: 1,
            segment_spacing: 0.0,
            max_joint_angle: 0.0,
            max_joint_torque: 0.0,
        };
        Message::Rez {
            header,
            vertices: (0..vertices)
                .map(|index| RezVertex {
                    position: [index as f32, 0.5, -1.0],
                })
                .collect(),
            triangles: (0..triangles)
                .map(|index| RezTriangle {
                    vertices: [index % vertices.max(1), (index + 1) % vertices.max(1), (index + 2) % vertices.max(1)],
                    material: index % materials.max(1),
                })
                .collect(),
            materials: (0..materials)
                .map(|index| RezMaterial {
                    colour: [0.1, 0.2, index as f32],
                    index_of_refraction: 1.5,
                    emission: [0.0; 3],
                    transmission: 0.0,
                })
                .collect(),
        }
    }

    /// A worm: the sample body, eight segments half a metre apart.
    fn chained_rez() -> Message {
        let Message::Rez {
            header,
            vertices,
            triangles,
            materials,
        } = sample_rez(4, 2, 1)
        else {
            unreachable!()
        };
        Message::Rez {
            header: Rez {
                segment_count: SEGMENTS_MAX,
                segment_spacing: 0.54,
                max_joint_angle: 0.0,
                max_joint_torque: 0.0,
                ..header
            },
            vertices,
            triangles,
            materials,
        }
    }

    /// The owner's letter with `contacts` rows, every float distinct so a swapped field shows.
    fn sample_proprioception(contacts: u32) -> Message {
        Message::Proprioception {
            header: Proprioception {
                tick: 4_242,
                creature_id: 7,
                grounded: u8::from(contacts > 0),
                reserved0: [0; 3],
                specific_force: [0.0, 9.81, -0.5],
                angular_velocity: [0.75, -1.25, 2.5],
                joint_angles: [0.1, -0.2, 0.3, -0.4, 0.5, -0.6, 0.7],
                joint_torques: [1.5, -2.5, 3.5, -4.5, 0.5, -0.25, 5.0],
                contact_count: contacts,
                intake: 0.125,
                // Both amphids, every reading distinct, the two ends of the range among them.
                odour: std::array::from_fn(|index| index as f32 / 15.0),
            },
            contacts: (0..contacts)
                .map(|index| Contact {
                    position: [index as f32, 0.05, -1.0],
                    impulse: [0.0, 0.3 + index as f32, 0.0],
                    normal: [0.0, 1.0, 0.0],
                    depth: 0.0,
                    slip: [0.25, 0.0, 0.0],
                })
                .collect(),
        }
    }

    /// A chain of `count` segments behind a head: every meaningful slot distinct, the rest zero.
    fn chain(count: u32) -> [SegmentPose; TRAILING_SEGMENTS_MAX] {
        let mut segments = [SegmentPose::default(); TRAILING_SEGMENTS_MAX];
        for (slot, pose) in segments.iter_mut().enumerate().take((count - 1) as usize) {
            *pose = SegmentPose {
                position: [slot as f32, 2.0, 3.0 + slot as f32 * 0.5],
                yaw: 0.1 * slot as f32,
                pitch: -0.05 * slot as f32,
            };
        }
        segments
    }

    /// An orb: every field distinct, the quantity inside (0, 1].
    fn orb(index: u32) -> FoodState {
        FoodState {
            food_id: 1_000 + index,
            position: [index as f32 * 1.5, 0.25, -2.0 - index as f32],
            radius: 0.25,
            quantity: 1.0 / (1.0 + index as f32),
        }
    }

    fn sample_tick_state(rows: u32) -> Message {
        sample_tick_state_with_food(rows, 0)
    }

    fn sample_tick_state_with_food(rows: u32, orbs: u32) -> Message {
        let states = (0..rows)
            .map(|index| CreatureState {
                creature_id: index,
                position: [1.0, 2.0, 3.0],
                yaw: 0.5,
                pitch: 0.1,
                velocity: [-1.0, 0.0, 4.5],
                yaw_rate: -0.25,
                vocalisation: 0.75,
                // Chains of every length across the rows, the single body among them.
                segment_count: 1 + (index % SEGMENTS_MAX),
                segments: chain(1 + (index % SEGMENTS_MAX)),
            })
            .collect();
        Message::TickState {
            header: TickStateHeader {
                tick: 777,
                creature_count: rows,
                food_count: orbs,
            },
            states,
            foods: (0..orbs).map(orb).collect(),
        }
    }

    fn everything() -> Vec<Message> {
        vec![
            sample_hello(),
            sample_rez(0, 0, 0),
            sample_rez(4, 2, 1),
            sample_rez(REZ_MAX_VERTICES, REZ_MAX_TRIANGLES, REZ_MAX_MATERIALS),
            chained_rez(),
            sample_proprioception(0),
            sample_proprioception(2),
            sample_proprioception(CONTACTS_MAX),
            Message::Welcome(Welcome {
                current_tick: 41,
                nominal_dt_seconds: 0.03125,
                client_id: 7,
                world_fingerprint: 0x5EED,
                reflection_attenuation: 0.9,
                reserved0: [0; 4],
            }),
            sample_tick_state(0),
            sample_tick_state(3),
            sample_tick_state(TICK_STATE_MAX_CREATURES),
            sample_tick_state_with_food(0, 2),
            sample_tick_state_with_food(3, 5),
            sample_tick_state_with_food(TICK_STATE_MAX_CREATURES, TICK_STATE_MAX_FOOD),
            Message::Actions(Actions {
                tick: 42,
                creature_id: 3,
                desired_forward_speed: 1.5,
                desired_turn_rate: -0.5,
                vocalisation_strength: 1.0,
                previous_forward_speed: 1.25,
                previous_turn_rate: 0.5,
                previous_vocalisation: 0.0,
                joint_targets: [0.0; 7],
                previous_joint_targets: [0.0; 7],
                reserved0: [0; 4],
            }),
            Message::Event(Event {
                tick: 43,
                position: [10.0, 0.0, -4.0],
                strength: 0.9,
                creature_id: 3,
                kind: EventKind::Vocalisation as u8,
                reserved0: [0; 3],
            }),
            Message::Event(Event {
                tick: 44,
                position: [6.0, 0.25, -3.0],
                strength: 0.6,
                creature_id: 3,
                kind: EventKind::FoodGone as u8,
                reserved0: [0; 3],
            }),
            Message::Derez(Derez {
                tick: 44,
                creature_id: 3,
                reserved0: [0; 4],
            }),
            Message::Ping(Ping { nonce: 0xDEAD_BEEF }),
            Message::Pong(Pong { nonce: 0xDEAD_BEEF }),
            Message::Bye,
            Message::Refused(Refused {
                tick: 45,
                creature_id: 3,
                reason: RefusalReason::Crowded as u8,
                reserved0: [0; 3],
            }),
        ]
    }

    #[test]
    fn a_refusal_is_named_or_it_is_refused_both_ways() {
        // Every named reason rides; zero and the first unnamed value are refused by name on
        // both sides, and a refused encode writes nothing.
        for reason in [RefusalReason::Owned, RefusalReason::Full, RefusalReason::Crowded, RefusalReason::Bounds] {
            let message = Message::Refused(Refused {
                tick: 9,
                creature_id: 512,
                reason: reason as u8,
                reserved0: [0; 3],
            });
            let frame = frame_of(&message);
            assert_eq!(frame.len(), FRAME_HEADER_BYTES + 16);
            assert_eq!(decode(frame[2], &frame[FRAME_HEADER_BYTES..]), Ok(message));
        }
        for unnamed in [0u8, 5, 255] {
            let mut out = Vec::new();
            let refused = Refused {
                tick: 9,
                creature_id: 512,
                reason: unnamed,
                reserved0: [0; 3],
            };
            assert_eq!(encode(&Message::Refused(refused), &mut out), Err(EncodeError::InvalidRefusalReason(unnamed)));
            assert!(out.is_empty(), "a refused encode writes nothing");
            let mut payload = [0u8; 16];
            payload[12] = unnamed;
            assert_eq!(decode(MessageType::Refused as u8, &payload), Err(DecodeError::InvalidRefusalReason(unnamed)));
        }
        let mut payload = [0u8; 16];
        payload[12] = RefusalReason::Owned as u8;
        payload[15] = 1;
        assert_eq!(decode(MessageType::Refused as u8, &payload), Err(DecodeError::ReservedNotZero));
    }

    fn frame_of(message: &Message) -> Vec<u8> {
        let mut out = Vec::new();
        encode(message, &mut out).expect("test messages are valid");
        out
    }

    #[test]
    fn every_message_survives_the_round_trip() {
        for original in everything() {
            let frame = frame_of(&original);
            let (length, type_byte) = decode_frame_header([frame[0], frame[1], frame[2]]);
            assert_eq!(length as usize, frame.len() - FRAME_HEADER_BYTES);
            let rule = payload_rule(type_byte).expect("encoded types are known");
            check_length(rule, length as usize).expect("encoded lengths are legal");
            let decoded = decode(type_byte, &frame[FRAME_HEADER_BYTES..]).expect("encoded frames decode");
            assert_eq!(decoded, original, "the wire must not launder a message into a different one");
        }
    }

    #[test]
    fn truncated_and_padded_payloads_are_refused_for_every_type() {
        for original in everything() {
            let frame = frame_of(&original);
            let type_byte = frame[2];
            let payload = &frame[FRAME_HEADER_BYTES..];

            if !payload.is_empty() {
                let truncated = &payload[..payload.len() - 1];
                assert!(decode(type_byte, truncated).is_err(), "type {type_byte} accepted a truncated payload");
            }

            let mut padded = payload.to_vec();
            padded.push(0);
            assert!(decode(type_byte, &padded).is_err(), "type {type_byte} accepted a padded payload");
        }
    }

    #[test]
    fn unknown_and_reserved_types_are_refused_before_any_copy() {
        // Twelve became REFUSED in v8; thirteen is the first number nobody has taken.
        for type_byte in [0u8, 13, 200, 255] {
            assert_eq!(payload_rule(type_byte), Err(DecodeError::UnknownOrReservedType(type_byte)));
        }
    }

    #[test]
    fn the_tick_state_length_rules_refuse_ragged_overfull_and_lying_frames() {
        // Header-time: a length no lawful split of creature and food rows can make.
        let ragged = TICK_HEADER_BYTES + 7;
        assert_eq!(check_length(PayloadRule::TickState, ragged), Err(DecodeError::RaggedTickState { got: ragged }));
        assert_eq!(
            check_length(PayloadRule::TickState, TICK_HEADER_BYTES - 1),
            Err(DecodeError::RaggedTickState { got: TICK_HEADER_BYTES - 1 })
        );
        let past_the_largest = max_frame_bytes() - FRAME_HEADER_BYTES + 4;
        assert_eq!(
            check_length(PayloadRule::TickState, past_the_largest),
            Err(DecodeError::RaggedTickState { got: past_the_largest })
        );
        // Every lawful split passes the gate: rows alone, food alone, both, both full.
        for (creatures, foods) in [
            (0usize, 0usize),
            (2, 0),
            (0, 3),
            (3, 5),
            (TICK_STATE_MAX_CREATURES as usize, TICK_STATE_MAX_FOOD as usize),
        ] {
            let length = TICK_HEADER_BYTES + creatures * CREATURE_STATE_BYTES + foods * FOOD_STATE_BYTES;
            assert_eq!(check_length(PayloadRule::TickState, length), Ok(()), "{creatures} creatures, {foods} orbs");
        }

        // Payload-time: a count over its cap is refused by name before the sum is judged - even
        // in a frame whose length a lawful split could have made.
        let frame = frame_of(&sample_tick_state(2));
        let mut payload = frame[FRAME_HEADER_BYTES..].to_vec();
        payload[8..12].copy_from_slice(&(TICK_STATE_MAX_CREATURES + 1).to_le_bytes());
        assert_eq!(
            decode(MessageType::TickState as u8, &payload),
            Err(DecodeError::CountOverCap {
                count: TICK_STATE_MAX_CREATURES + 1
            })
        );

        // A frame whose length carries two rows but whose header claims three: the count lies.
        let mut payload = frame[FRAME_HEADER_BYTES..].to_vec();
        payload[8..12].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(
            decode(MessageType::TickState as u8, &payload),
            Err(DecodeError::CountLengthMismatch {
                creatures: 3,
                foods: 0,
                expected: TICK_HEADER_BYTES + 3 * CREATURE_STATE_BYTES,
                got: payload.len()
            })
        );
    }

    #[test]
    fn food_rows_are_judged_whole_and_refused_by_name_both_ways() {
        // The counts first: a food count over the cap, then one the length does not carry.
        let frame = frame_of(&sample_tick_state_with_food(2, 3));
        let payload = &frame[FRAME_HEADER_BYTES..];
        let mut over = payload.to_vec();
        over[12..16].copy_from_slice(&(TICK_STATE_MAX_FOOD + 1).to_le_bytes());
        assert_eq!(
            decode(MessageType::TickState as u8, &over),
            Err(DecodeError::FoodOverCap { count: TICK_STATE_MAX_FOOD + 1 })
        );
        let mut lying = payload.to_vec();
        lying[12..16].copy_from_slice(&2u32.to_le_bytes());
        assert_eq!(
            decode(MessageType::TickState as u8, &lying),
            Err(DecodeError::CountLengthMismatch {
                creatures: 2,
                foods: 2,
                expected: TICK_HEADER_BYTES + 2 * CREATURE_STATE_BYTES + 2 * FOOD_STATE_BYTES,
                got: payload.len()
            })
        );

        // Then each row, patched one field at a time into the third orb (id 1,002): a NaN or an
        // infinity anywhere, a radius of zero or below, a quantity of zero, above one, or not a
        // number at all.
        let orb_at = TICK_HEADER_BYTES + 2 * CREATURE_STATE_BYTES + 2 * FOOD_STATE_BYTES;
        let food_id = 1_002;
        for (offset, value, refusal) in [
            (4usize, f32::NAN, DecodeError::FoodNotFinite { food_id }),
            (12, f32::INFINITY, DecodeError::FoodNotFinite { food_id }),
            (16, f32::NAN, DecodeError::FoodNotFinite { food_id }),
            (20, f32::NEG_INFINITY, DecodeError::FoodNotFinite { food_id }),
            (16, 0.0, DecodeError::FoodRadiusInvalid { food_id }),
            (16, -0.25, DecodeError::FoodRadiusInvalid { food_id }),
            (20, 0.0, DecodeError::FoodQuantityInvalid { food_id }),
            (20, -0.5, DecodeError::FoodQuantityInvalid { food_id }),
            (20, 1.000_001, DecodeError::FoodQuantityInvalid { food_id }),
        ] {
            let mut poisoned = payload.to_vec();
            poisoned[orb_at + offset..orb_at + offset + 4].copy_from_slice(&value.to_le_bytes());
            assert_eq!(decode(MessageType::TickState as u8, &poisoned), Err(refusal), "offset {offset} value {value}");
        }
        // A whole orb, a quantity of exactly one, is lawful.
        let mut whole = payload.to_vec();
        whole[orb_at + 20..orb_at + 24].copy_from_slice(&1.0f32.to_le_bytes());
        assert!(decode(MessageType::TickState as u8, &whole).is_ok());

        // Encode side: the same refusals before a byte is written.
        let Message::TickState { header, states, foods } = sample_tick_state_with_food(2, 3) else {
            unreachable!()
        };
        let mut out = Vec::new();
        let larder = vec![orb(0); TICK_STATE_MAX_FOOD as usize + 1];
        assert_eq!(
            encode(
                &Message::TickState {
                    header: TickStateHeader {
                        food_count: TICK_STATE_MAX_FOOD + 1,
                        ..header
                    },
                    states: states.clone(),
                    foods: larder
                },
                &mut out
            ),
            Err(EncodeError::FoodOverCap {
                count: TICK_STATE_MAX_FOOD as usize + 1
            })
        );
        assert_eq!(
            encode(
                &Message::TickState {
                    header,
                    states: states.clone(),
                    foods: foods[..2].to_vec()
                },
                &mut out
            ),
            Err(EncodeError::FoodRowsMismatch { count: 3, rows: 2 })
        );
        for (spoil, refusal) in [
            (
                FoodState {
                    position: [0.0, f32::NAN, 0.0],
                    ..foods[2]
                },
                EncodeError::FoodNotFinite { food_id },
            ),
            (FoodState { radius: 0.0, ..foods[2] }, EncodeError::FoodRadiusInvalid { food_id }),
            (FoodState { quantity: 0.0, ..foods[2] }, EncodeError::FoodQuantityInvalid { food_id }),
            (FoodState { quantity: 2.0, ..foods[2] }, EncodeError::FoodQuantityInvalid { food_id }),
        ] {
            let mut spoiled = foods.clone();
            spoiled[2] = spoil;
            assert_eq!(
                encode(
                    &Message::TickState {
                        header,
                        states: states.clone(),
                        foods: spoiled
                    },
                    &mut out
                ),
                Err(refusal)
            );
        }
        assert!(out.is_empty(), "nothing is written before a refusal");
    }

    #[test]
    fn the_letters_chemoreception_is_refused_by_name_both_ways() {
        let frame = frame_of(&sample_proprioception(2));
        let payload = &frame[FRAME_HEADER_BYTES..];
        // Decode side: intake at 100, the sixteen readings from 104.
        for (offset, value, refusal) in [
            (100usize, -0.001f32, DecodeError::IntakeNegative),
            (100, f32::NAN, DecodeError::ProprioceptionNotFinite),
            (100, f32::INFINITY, DecodeError::ProprioceptionNotFinite),
            (104, -0.01, DecodeError::OdourOutOfRange { index: 0 }),
            (104 + 4 * 7, 1.01, DecodeError::OdourOutOfRange { index: 7 }),
            (104 + 4 * 8, 2.0, DecodeError::OdourOutOfRange { index: 8 }),
            (104 + 4 * 15, f32::NAN, DecodeError::ProprioceptionNotFinite),
        ] {
            let mut poisoned = payload.to_vec();
            poisoned[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert_eq!(decode(MessageType::Proprioception as u8, &poisoned), Err(refusal), "offset {offset} value {value}");
        }
        // The range's own ends are readings: an empty stomach, an unbound and a saturated receptor.
        let mut ends = payload.to_vec();
        ends[100..104].copy_from_slice(&0.0f32.to_le_bytes());
        ends[104..108].copy_from_slice(&0.0f32.to_le_bytes());
        ends[104 + 4 * 15..104 + 4 * 16].copy_from_slice(&1.0f32.to_le_bytes());
        assert!(decode(MessageType::Proprioception as u8, &ends).is_ok());

        // Encode side: the same refusals before a byte is written.
        let Message::Proprioception { header, contacts } = sample_proprioception(2) else {
            unreachable!()
        };
        let mut out = Vec::new();
        let mut hungry = header;
        hungry.intake = -1.0;
        let mut blind = header;
        blind.odour[11] = -0.5;
        let mut drowned = header;
        drowned.odour[3] = 1.5;
        let mut noisy = header;
        noisy.odour[0] = f32::NAN;
        let mut bloated = header;
        bloated.intake = f32::INFINITY;
        for (letter, refusal) in [
            (hungry, EncodeError::IntakeNegative),
            (blind, EncodeError::OdourOutOfRange { index: 11 }),
            (drowned, EncodeError::OdourOutOfRange { index: 3 }),
            (noisy, EncodeError::ProprioceptionNotFinite),
            (bloated, EncodeError::ProprioceptionNotFinite),
        ] {
            assert_eq!(
                encode(
                    &Message::Proprioception {
                        header: letter,
                        contacts: contacts.clone()
                    },
                    &mut out
                ),
                Err(refusal)
            );
        }
        assert!(out.is_empty(), "nothing is written before a refusal");
    }

    #[test]
    fn invalid_roles_kinds_and_nonzero_reserved_bytes_are_refused_both_ways() {
        // Decode side: corrupt genuine frames one field at a time.
        let hello = frame_of(&sample_hello());
        for bad_role in [0u8, 3, 255] {
            let mut payload = hello[FRAME_HEADER_BYTES..].to_vec();
            payload[36] = bad_role;
            assert_eq!(decode(MessageType::Hello as u8, &payload), Err(DecodeError::InvalidRole(bad_role)));
        }
        let mut payload = hello[FRAME_HEADER_BYTES..].to_vec();
        payload[38] = 1;
        assert_eq!(decode(MessageType::Hello as u8, &payload), Err(DecodeError::ReservedNotZero));

        let event = frame_of(
            everything()
                .iter()
                .find(|message| matches!(message, Message::Event(_)))
                .expect("the sample set carries an EVENT"),
        );
        let mut payload = event[FRAME_HEADER_BYTES..].to_vec();
        payload[28] = 0;
        assert_eq!(decode(MessageType::Event as u8, &payload), Err(DecodeError::InvalidEventKind(0)));
        // The scratch is a kind, and since v12 so is the pew of food gone; four is not yet.
        payload[28] = EventKind::Scratch as u8;
        assert!(matches!(decode(MessageType::Event as u8, &payload), Ok(Message::Event(scratch)) if scratch.kind == EventKind::Scratch as u8));
        payload[28] = EventKind::FoodGone as u8;
        assert!(matches!(decode(MessageType::Event as u8, &payload), Ok(Message::Event(pew)) if pew.kind == EventKind::FoodGone as u8));
        payload[28] = 4;
        assert_eq!(decode(MessageType::Event as u8, &payload), Err(DecodeError::InvalidEventKind(4)));
        let mut out = Vec::new();
        let unknown = Message::Event(Event {
            tick: 1,
            position: [0.0; 3],
            strength: 0.5,
            creature_id: 1,
            kind: 4,
            reserved0: [0; 3],
        });
        assert_eq!(encode(&unknown, &mut out), Err(EncodeError::InvalidEventKind(4)));
        assert!(out.is_empty(), "a refused encode must write nothing");

        // Encode side: the same refusals, before a byte is written.
        let mut out = Vec::new();
        let bad_role = Message::Hello(Hello {
            protocol_version: PROTOCOL_VERSION,
            fingerprint: [0; 32],
            role: 9,
            reserved0: [0; 3],
            world_fingerprint: 0x5EED,
        });
        assert_eq!(encode(&bad_role, &mut out), Err(EncodeError::InvalidRole(9)));
        assert!(out.is_empty(), "a refused encode must write nothing");

        let overfull = sample_tick_state(TICK_STATE_MAX_CREATURES);
        let Message::TickState { header, mut states, foods } = overfull else {
            unreachable!()
        };
        states.push(states[0]);
        let one_too_many = Message::TickState {
            header: TickStateHeader {
                creature_count: header.creature_count + 1,
                ..header
            },
            states,
            foods,
        };
        assert_eq!(
            encode(&one_too_many, &mut out),
            Err(EncodeError::CountOverCap {
                count: TICK_STATE_MAX_CREATURES as usize + 1
            })
        );

        // A header claiming three rows over two actual ones, both under the cap: the refusal
        // names the mismatch it is, not a cap nobody exceeded.
        let lying = sample_tick_state(2);
        let Message::TickState { header, states, .. } = lying else { unreachable!() };
        let lying_count = Message::TickState {
            header: TickStateHeader { creature_count: 3, ..header },
            states,
            foods: Vec::new(),
        };
        assert_eq!(encode(&lying_count, &mut out), Err(EncodeError::CountRowsMismatch { count: 3, rows: 2 }));
        assert!(out.is_empty(), "a refused encode must write nothing");
    }

    #[test]
    fn an_actions_reserved_word_must_be_zero_both_ways() {
        fn sample_actions() -> Message {
            Message::Actions(Actions {
                tick: 42,
                creature_id: 3,
                desired_forward_speed: 1.5,
                desired_turn_rate: -0.5,
                vocalisation_strength: 1.0,
                previous_forward_speed: 1.25,
                previous_turn_rate: 0.5,
                previous_vocalisation: 0.0,
                joint_targets: [0.0; 7],
                previous_joint_targets: [0.0; 7],
                reserved0: [0; 4],
            })
        }

        let Message::Actions(mut actions) = sample_actions() else { unreachable!() };
        actions.reserved0 = [1, 0, 0, 0];
        let mut out = Vec::new();
        assert_eq!(encode(&Message::Actions(actions), &mut out), Err(EncodeError::ReservedNotZero));
        assert!(out.is_empty(), "a refused encode must write nothing");

        let mut frame = frame_of(&sample_actions());
        let reserved_offset = FRAME_HEADER_BYTES + 92;
        frame[reserved_offset] = 1;
        assert_eq!(decode(MessageType::Actions as u8, &frame[FRAME_HEADER_BYTES..]), Err(DecodeError::ReservedNotZero));
    }

    fn sample_welcome(reflection_attenuation: f32) -> Welcome {
        Welcome {
            current_tick: 41,
            nominal_dt_seconds: 0.031_25,
            client_id: 7,
            world_fingerprint: 0x5EED,
            reflection_attenuation,
            reserved0: [0; 4],
        }
    }

    /// The payload of `frame` with the four bytes at `offset` overwritten by `value`.
    fn with_f32_at(frame: &[u8], offset: usize, value: f32) -> Vec<u8> {
        let mut payload = frame[FRAME_HEADER_BYTES..].to_vec();
        payload[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        payload
    }

    #[test]
    fn a_welcome_carries_the_reflection_attenuation_bit_for_bit_at_offset_24() {
        // v13: thirty-two bytes, the attenuation at 24 and a counted reserved word at 28.
        for value in [0.0, 0.9, 1.0, f32::MIN_POSITIVE, 1.0 - f32::EPSILON] {
            let original = Message::Welcome(sample_welcome(value));
            let frame = frame_of(&original);
            assert_eq!(frame.len(), FRAME_HEADER_BYTES + 32);
            assert_eq!(frame[FRAME_HEADER_BYTES + 24..FRAME_HEADER_BYTES + 28], value.to_le_bytes());
            assert_eq!(frame[FRAME_HEADER_BYTES + 28..], [0; 4]);
            match decode(MessageType::Welcome as u8, &frame[FRAME_HEADER_BYTES..]) {
                Ok(Message::Welcome(welcome)) => assert_eq!(welcome.reflection_attenuation.to_bits(), value.to_bits()),
                other => panic!("expected the WELCOME back, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_welcome_whose_floats_are_not_finite_or_whose_attenuation_is_not_a_fraction_is_refused_both_ways() {
        let valid = frame_of(&Message::Welcome(sample_welcome(0.9)));
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut out = Vec::new();
            assert_eq!(encode(&Message::Welcome(sample_welcome(bad)), &mut out), Err(EncodeError::WelcomeNotFinite), "{bad}");
            assert!(out.is_empty(), "a refused encode must write nothing");
            assert_eq!(
                decode(MessageType::Welcome as u8, &with_f32_at(&valid, 24, bad)),
                Err(DecodeError::WelcomeNotFinite),
                "{bad}"
            );

            let mut bent_dt = sample_welcome(0.9);
            bent_dt.nominal_dt_seconds = bad;
            assert_eq!(encode(&Message::Welcome(bent_dt), &mut out), Err(EncodeError::WelcomeNotFinite), "dt {bad}");
            assert_eq!(
                decode(MessageType::Welcome as u8, &with_f32_at(&valid, 8, bad)),
                Err(DecodeError::WelcomeNotFinite),
                "dt {bad}"
            );
        }
        for bad in [-f32::MIN_POSITIVE, -0.01, 1.0 + f32::EPSILON, 1.01, f32::MAX] {
            let mut out = Vec::new();
            assert_eq!(
                encode(&Message::Welcome(sample_welcome(bad)), &mut out),
                Err(EncodeError::ReflectionAttenuationOutOfRange),
                "{bad}"
            );
            assert!(out.is_empty(), "a refused encode must write nothing");
            assert_eq!(
                decode(MessageType::Welcome as u8, &with_f32_at(&valid, 24, bad)),
                Err(DecodeError::ReflectionAttenuationOutOfRange),
                "{bad}"
            );
        }

        let mut reserved = sample_welcome(0.9);
        reserved.reserved0 = [0, 0, 0, 1];
        assert_eq!(encode(&Message::Welcome(reserved), &mut Vec::new()), Err(EncodeError::ReservedNotZero));
        let mut payload = valid[FRAME_HEADER_BYTES..].to_vec();
        payload[31] = 1;
        assert_eq!(decode(MessageType::Welcome as u8, &payload), Err(DecodeError::ReservedNotZero));
    }

    #[test]
    fn an_actions_carrying_a_non_finite_float_anywhere_is_refused_both_ways() {
        let Some(Message::Actions(valid)) = everything().into_iter().find(|message| matches!(message, Message::Actions(_))) else {
            unreachable!()
        };
        let frame = frame_of(&Message::Actions(valid));
        // Six intents, seven targets and their seven resent: every float slot, offsets 12 to 92.
        for slot in 0..20 {
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                let offset = 12 + slot * 4;
                assert_eq!(
                    decode(MessageType::Actions as u8, &with_f32_at(&frame, offset, bad)),
                    Err(DecodeError::ActionsNotFinite),
                    "slot {slot}, {bad}"
                );
                let mut bent = valid;
                match slot {
                    0 => bent.desired_forward_speed = bad,
                    1 => bent.desired_turn_rate = bad,
                    2 => bent.vocalisation_strength = bad,
                    3 => bent.previous_forward_speed = bad,
                    4 => bent.previous_turn_rate = bad,
                    5 => bent.previous_vocalisation = bad,
                    6..13 => bent.joint_targets[slot - 6] = bad,
                    _ => bent.previous_joint_targets[slot - 13] = bad,
                }
                let mut out = Vec::new();
                assert_eq!(encode(&Message::Actions(bent), &mut out), Err(EncodeError::ActionsNotFinite), "slot {slot}, {bad}");
                assert!(out.is_empty(), "a refused encode must write nothing");
            }
        }
    }

    #[test]
    fn an_event_carrying_a_non_finite_float_is_refused_both_ways() {
        let Some(Message::Event(valid)) = everything().into_iter().find(|message| matches!(message, Message::Event(_))) else {
            unreachable!()
        };
        let frame = frame_of(&Message::Event(valid));
        // Three axes of the place, then the strength: offsets 8 to 24.
        for slot in 0..4 {
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                assert_eq!(
                    decode(MessageType::Event as u8, &with_f32_at(&frame, 8 + slot * 4, bad)),
                    Err(DecodeError::EventNotFinite),
                    "slot {slot}, {bad}"
                );
                let mut bent = valid;
                if slot < 3 {
                    bent.position[slot] = bad;
                } else {
                    bent.strength = bad;
                }
                let mut out = Vec::new();
                assert_eq!(encode(&Message::Event(bent), &mut out), Err(EncodeError::EventNotFinite), "slot {slot}, {bad}");
                assert!(out.is_empty(), "a refused encode must write nothing");
            }
        }
    }

    #[test]
    fn bye_carries_nothing_and_refuses_everything() {
        assert_eq!(check_length(PayloadRule::Exact(0), 0), Ok(()));
        assert_eq!(decode(MessageType::Bye as u8, &[]), Ok(Message::Bye));
        assert_eq!(decode(MessageType::Bye as u8, &[0]), Err(DecodeError::WrongLength { expected: 0, got: 1 }));
    }

    #[test]
    fn the_receive_buffer_constant_really_is_the_largest_legal_frame() {
        // The receive buffer is sized by whichever legal frame is larger. From v4 a maximal REZ
        // (45,616 bytes) outweighed a full tick; v7's chains grew the tick to 39,952, v11's
        // pitch on every pose to 48,144 and v12's full larder to 49,680, so since v11 the world
        // outweighs the body. Both sit under the framing's 65,535 ceiling, and the constant
        // follows the larger.
        let largest_rez = frame_of(&sample_rez(REZ_MAX_VERTICES, REZ_MAX_TRIANGLES, REZ_MAX_MATERIALS));
        let largest_tick = frame_of(&sample_tick_state_with_food(TICK_STATE_MAX_CREATURES, TICK_STATE_MAX_FOOD));
        assert_eq!(largest_tick.len(), FRAME_HEADER_BYTES + 49_680);
        assert_eq!(largest_rez.len().max(largest_tick.len()), max_frame_bytes());
        assert!(largest_tick.len() > largest_rez.len(), "since v11 a full tick outweighs a full body");
        assert!(max_frame_bytes() <= FRAME_HEADER_BYTES + FRAME_PAYLOAD_LIMIT);
    }

    #[test]
    fn the_rotation_sense_rides_after_the_force_and_refuses_non_finite_values() {
        // v14: angular_velocity sits at 28..40, body frame, radians per second, bit for bit.
        let message = sample_proprioception(1);
        let frame = frame_of(&message);
        let payload = &frame[FRAME_HEADER_BYTES..];
        assert_eq!(payload.len(), 168 + 52);
        for (axis, expected) in [0.75f32, -1.25, 2.5].into_iter().enumerate() {
            assert_eq!(read_f32(payload, 28 + axis * 4).to_bits(), expected.to_bits(), "axis {axis}");
        }
        assert_eq!(decode(MessageType::Proprioception as u8, payload), Ok(message));

        // Decode side: NaN and both infinities on every axis are refused by name.
        for axis in 0..3usize {
            for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                let mut poisoned = payload.to_vec();
                poisoned[28 + axis * 4..32 + axis * 4].copy_from_slice(&value.to_le_bytes());
                assert_eq!(
                    decode(MessageType::Proprioception as u8, &poisoned),
                    Err(DecodeError::ProprioceptionNotFinite),
                    "axis {axis} value {value}"
                );
            }
        }

        // Encode side: the same refusals before a byte is written.
        let Message::Proprioception { header, contacts } = sample_proprioception(1) else {
            unreachable!()
        };
        let mut out = Vec::new();
        for axis in 0..3usize {
            for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                let mut spinning = header;
                spinning.angular_velocity[axis] = value;
                assert_eq!(
                    encode(
                        &Message::Proprioception {
                            header: spinning,
                            contacts: contacts.clone()
                        },
                        &mut out
                    ),
                    Err(EncodeError::ProprioceptionNotFinite),
                    "axis {axis} value {value}"
                );
            }
        }
        assert!(out.is_empty(), "nothing is written before a refusal");
    }

    #[test]
    fn a_proprioception_is_judged_at_the_header_and_refused_by_name() {
        // Header-time: ragged, over the cap.
        assert_eq!(check_length(PayloadRule::Proprioception, 168 + 52 * CONTACTS_MAX as usize), Ok(()));
        assert!(matches!(
            check_length(PayloadRule::Proprioception, 167),
            Err(DecodeError::RaggedProprioception { .. })
        ));
        assert!(matches!(
            check_length(PayloadRule::Proprioception, 168 + 51),
            Err(DecodeError::RaggedProprioception { .. })
        ));
        assert_eq!(
            check_length(PayloadRule::Proprioception, 168 + 52 * (CONTACTS_MAX as usize + 1)),
            Err(DecodeError::ContactsOverCap { count: CONTACTS_MAX + 1 })
        );

        // Payload-time: a count disagreeing with the length, grounded neither 0 nor 1, reserved
        // bytes (the head's; since v14 there is no tail), a NaN in the force, in the rotation
        // sense, in a servo angle and in a contact.
        let frame = frame_of(&sample_proprioception(2));
        let payload = &frame[FRAME_HEADER_BYTES..];
        let mut lying = payload.to_vec();
        lying[96..100].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(
            decode(MessageType::Proprioception as u8, &lying),
            Err(DecodeError::ContactsLengthMismatch { count: 3, rows_by_length: 2 })
        );
        let mut floating = payload.to_vec();
        floating[12] = 2;
        assert_eq!(decode(MessageType::Proprioception as u8, &floating), Err(DecodeError::InvalidGrounded(2)));
        let mut reserved = payload.to_vec();
        reserved[14] = 1;
        assert_eq!(decode(MessageType::Proprioception as u8, &reserved), Err(DecodeError::ReservedNotZero));
        for offset in [16usize, 28, 28 + 4 * 2, 40 + 4 * 3, 68 + 4 * 6, 168 + 4, 168 + 52 + 44] {
            let mut poisoned = payload.to_vec();
            poisoned[offset..offset + 4].copy_from_slice(&f32::NAN.to_le_bytes());
            assert_eq!(
                decode(MessageType::Proprioception as u8, &poisoned),
                Err(DecodeError::ProprioceptionNotFinite),
                "offset {offset}"
            );
        }

        // Encode side: the same refusals before a byte is written.
        let Message::Proprioception { header, contacts } = sample_proprioception(2) else {
            unreachable!()
        };
        let mut out = Vec::new();
        let mut too_many = header;
        too_many.contact_count = CONTACTS_MAX + 1;
        let rows = vec![contacts[0]; CONTACTS_MAX as usize + 1];
        assert_eq!(
            encode(
                &Message::Proprioception {
                    header: too_many,
                    contacts: rows
                },
                &mut out
            ),
            Err(EncodeError::ContactsOverCap {
                count: CONTACTS_MAX as usize + 1
            })
        );
        assert_eq!(
            encode(
                &Message::Proprioception {
                    header,
                    contacts: contacts[..1].to_vec()
                },
                &mut out
            ),
            Err(EncodeError::ContactsRowsMismatch { count: 2, rows: 1 })
        );
        let mut floating = header;
        floating.grounded = 7;
        assert_eq!(
            encode(
                &Message::Proprioception {
                    header: floating,
                    contacts: contacts.clone()
                },
                &mut out
            ),
            Err(EncodeError::InvalidGrounded(7))
        );
        let mut nan = header;
        nan.specific_force[1] = f32::INFINITY;
        assert_eq!(
            encode(
                &Message::Proprioception {
                    header: nan,
                    contacts: contacts.clone()
                },
                &mut out
            ),
            Err(EncodeError::ProprioceptionNotFinite)
        );
        let mut bent = header;
        bent.joint_angles[6] = f32::NAN;
        assert_eq!(
            encode(
                &Message::Proprioception {
                    header: bent,
                    contacts: contacts.clone()
                },
                &mut out
            ),
            Err(EncodeError::ProprioceptionNotFinite)
        );
        let mut hot = header;
        hot.joint_torques[0] = f32::NAN;
        assert_eq!(
            encode(
                &Message::Proprioception {
                    header: hot,
                    contacts: contacts.clone()
                },
                &mut out
            ),
            Err(EncodeError::ProprioceptionNotFinite)
        );
        let mut dizzy = header;
        dizzy.angular_velocity[2] = f32::NAN;
        assert_eq!(
            encode(
                &Message::Proprioception {
                    header: dizzy,
                    contacts: contacts.clone()
                },
                &mut out
            ),
            Err(EncodeError::ProprioceptionNotFinite)
        );
        let mut spun = header;
        spun.angular_velocity[0] = f32::NEG_INFINITY;
        assert_eq!(
            encode(
                &Message::Proprioception {
                    header: spun,
                    contacts: contacts.clone()
                },
                &mut out
            ),
            Err(EncodeError::ProprioceptionNotFinite)
        );
        let mut head = header;
        head.reserved0 = [0, 1, 0];
        assert_eq!(
            encode(&Message::Proprioception { header: head, contacts }, &mut out),
            Err(EncodeError::ReservedNotZero)
        );
        assert!(out.is_empty(), "nothing is written before a refusal");
    }

    #[test]
    fn a_rez_over_any_cap_is_refused_before_a_row_is_read() {
        for (vertices, triangles, materials) in [(REZ_MAX_VERTICES + 1, 0, 0), (0, REZ_MAX_TRIANGLES + 1, 0), (0, 0, REZ_MAX_MATERIALS + 1)] {
            // Encode side: the counts are judged before the rows are even compared.
            let Message::Rez { header, .. } = sample_rez(0, 0, 0) else { unreachable!() };
            let lying = Message::Rez {
                header: Rez {
                    vertex_count: vertices,
                    triangle_count: triangles,
                    material_count: materials,
                    ..header
                },
                vertices: Vec::new(),
                triangles: Vec::new(),
                materials: Vec::new(),
            };
            let mut out = Vec::new();
            assert_eq!(encode(&lying, &mut out), Err(EncodeError::RezCountOverCap { vertices, triangles, materials }));
            assert!(out.is_empty(), "nothing is written before the refusal");

            // Decode side: a header claiming the count, with a payload of exactly header size -
            // the cap verdict comes before the length verdict, so the rows are never wanted.
            let mut payload = frame_of(&sample_rez(0, 0, 0))[FRAME_HEADER_BYTES..].to_vec();
            payload[20..24].copy_from_slice(&vertices.to_le_bytes());
            payload[24..28].copy_from_slice(&triangles.to_le_bytes());
            payload[28..32].copy_from_slice(&materials.to_le_bytes());
            assert_eq!(
                decode(MessageType::Rez as u8, &payload),
                Err(DecodeError::RezCountOverCap { vertices, triangles, materials })
            );
        }
    }

    #[test]
    fn only_a_sum_of_whole_rez_rows_passes_the_frame_header() {
        // Form every possible sum independently of the gate. First collect the distinct
        // triangle and material lengths, so equal sums need only be visited once per vertex count.
        let mut tails = std::collections::BTreeSet::new();
        for triangles in 0..=REZ_MAX_TRIANGLES as usize {
            for materials in 0..=REZ_MAX_MATERIALS as usize {
                tails.insert(triangles * size_of::<RezTriangle>() + materials * size_of::<RezMaterial>());
            }
        }
        let mut possible = vec![false; u16::MAX as usize + 1];
        for vertices in 0..=REZ_MAX_VERTICES as usize {
            for tail in &tails {
                possible[REZ_HEADER_BYTES + vertices * size_of::<RezVertex>() + tail] = true;
            }
        }
        for (length, fits) in possible.into_iter().enumerate() {
            assert_eq!(check_length(PayloadRule::Rez, length).is_ok(), fits, "REZ payload of {length} bytes");
        }
    }

    #[test]
    fn a_rez_whose_counts_and_length_disagree_is_refused() {
        let frame = frame_of(&sample_rez(4, 2, 1));
        let payload = &frame[FRAME_HEADER_BYTES..];
        // One byte short, one byte long: the exact sum is the law.
        let short = &payload[..payload.len() - 1];
        assert!(matches!(decode(MessageType::Rez as u8, short), Err(DecodeError::RaggedRez { .. })));
        let mut long = payload.to_vec();
        long.push(0);
        assert!(matches!(decode(MessageType::Rez as u8, &long), Err(DecodeError::RaggedRez { .. })));
        // A whole extra vertex passes the frame header. Only the counts rule it out.
        let mut extra = payload.to_vec();
        extra.extend_from_slice(&[0; size_of::<RezVertex>()]);
        assert_eq!(check_length(PayloadRule::Rez, extra.len()), Ok(()));
        assert_eq!(
            decode(MessageType::Rez as u8, &extra),
            Err(DecodeError::RezLengthMismatch { expected: 160, got: 172 })
        );
        // Shorter than the header itself is refused at header time, by the rule.
        assert!(matches!(check_length(PayloadRule::Rez, REZ_HEADER_BYTES - 1), Err(DecodeError::RaggedRez { .. })));
        assert!(matches!(
            check_length(PayloadRule::Rez, max_rez_payload_bytes() + 1),
            Err(DecodeError::RaggedRez { .. })
        ));
        assert_eq!(check_length(PayloadRule::Rez, REZ_HEADER_BYTES), Ok(()));
    }

    #[test]
    fn a_rez_triangle_pointing_past_its_vertices_or_materials_is_refused_both_ways() {
        for (vertex, material) in [(4u32, 0u32), (0, 1), (u32::MAX, 0)] {
            let Message::Rez {
                header,
                vertices,
                mut triangles,
                materials,
            } = sample_rez(4, 2, 1)
            else {
                unreachable!()
            };
            triangles[1] = RezTriangle {
                vertices: [0, 1, vertex],
                material,
            };
            let lying = Message::Rez {
                header,
                vertices,
                triangles,
                materials,
            };
            let mut out = Vec::new();
            assert_eq!(encode(&lying, &mut out), Err(EncodeError::RezIndexOutOfRange { triangle: 1 }));

            // The same lie on the wire: patch the second triangle's bytes of an honest frame.
            let mut frame = frame_of(&sample_rez(4, 2, 1));
            let triangle_at = FRAME_HEADER_BYTES + REZ_HEADER_BYTES + 4 * size_of::<RezVertex>() + size_of::<RezTriangle>();
            frame[triangle_at + 8..triangle_at + 12].copy_from_slice(&vertex.to_le_bytes());
            frame[triangle_at + 12..triangle_at + 16].copy_from_slice(&material.to_le_bytes());
            assert_eq!(
                decode(MessageType::Rez as u8, &frame[FRAME_HEADER_BYTES..]),
                Err(DecodeError::RezIndexOutOfRange { triangle: 1 })
            );
        }
    }

    #[test]
    fn a_rez_carrying_a_nan_anywhere_is_refused_both_ways() {
        // Offsets into the payload of every float a REZ carries, by family: a bound, a vertex
        // coordinate, a material channel.
        let vertex_at = REZ_HEADER_BYTES;
        let material_at = REZ_HEADER_BYTES + 4 * size_of::<RezVertex>() + 2 * size_of::<RezTriangle>();
        for offset in [4usize, vertex_at + 4, material_at + 12] {
            for poison in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                let mut frame = frame_of(&sample_rez(4, 2, 1));
                let at = FRAME_HEADER_BYTES + offset;
                frame[at..at + 4].copy_from_slice(&poison.to_le_bytes());
                assert_eq!(
                    decode(MessageType::Rez as u8, &frame[FRAME_HEADER_BYTES..]),
                    Err(DecodeError::RezNotFinite),
                    "offset {offset} poisoned with {poison} was accepted"
                );
            }
        }
        let Message::Rez {
            header,
            mut vertices,
            triangles,
            materials,
        } = sample_rez(4, 2, 1)
        else {
            unreachable!()
        };
        vertices[3].position[2] = f32::NAN;
        let mut out = Vec::new();
        assert_eq!(
            encode(
                &Message::Rez {
                    header,
                    vertices,
                    triangles,
                    materials
                },
                &mut out
            ),
            Err(EncodeError::RezNotFinite)
        );
    }

    #[test]
    fn a_chain_is_refused_by_name_both_ways() {
        // A REZ: no segments, too many, a spacing that is not a number, a chain with no spacing,
        // a single body with a spacing.
        let Message::Rez { header, .. } = sample_rez(4, 2, 1) else { unreachable!() };
        for (count, spacing, refusal) in [
            (0u32, 0.0f32, EncodeError::RezSegmentCountOutOfRange { count: 0 }),
            (SEGMENTS_MAX + 1, 0.5, EncodeError::RezSegmentCountOutOfRange { count: SEGMENTS_MAX + 1 }),
            (3, f32::NAN, EncodeError::RezSpacingInvalid),
            (3, 0.0, EncodeError::RezSpacingInvalid),
            (3, -0.5, EncodeError::RezSpacingInvalid),
            (1, 0.5, EncodeError::RezSpacingInvalid),
        ] {
            let lying = Message::Rez {
                header: Rez {
                    segment_count: count,
                    segment_spacing: spacing,
                    max_joint_angle: 0.0,
                    max_joint_torque: 0.0,
                    vertex_count: 0,
                    triangle_count: 0,
                    material_count: 0,
                    ..header
                },
                vertices: Vec::new(),
                triangles: Vec::new(),
                materials: Vec::new(),
            };
            let mut out = Vec::new();
            assert_eq!(encode(&lying, &mut out), Err(refusal), "count {count} spacing {spacing}");
            assert!(out.is_empty());
            // The same lie on the wire, patched into an honest bodiless frame.
            let mut payload = frame_of(&sample_rez(0, 0, 0))[FRAME_HEADER_BYTES..].to_vec();
            payload[32..36].copy_from_slice(&count.to_le_bytes());
            payload[36..40].copy_from_slice(&spacing.to_le_bytes());
            let decoded = decode(MessageType::Rez as u8, &payload);
            match refusal {
                EncodeError::RezSegmentCountOutOfRange { count } => {
                    assert_eq!(decoded, Err(DecodeError::RezSegmentCountOutOfRange { count }));
                }
                _ => assert_eq!(decoded, Err(DecodeError::RezSpacingInvalid)),
            }
        }

        // A TICK_STATE row: no segments, too many, a NaN in a trailing pose, a slot beyond the
        // chain that is not zero.
        let Message::TickState { header, states, .. } = sample_tick_state(1) else {
            unreachable!()
        };
        let honest = states[0];
        let poisoned = {
            let mut row = CreatureState {
                segment_count: 3,
                segments: chain(3),
                ..honest
            };
            row.segments[1].yaw = f32::NAN;
            row
        };
        let dirty = {
            let mut row = CreatureState {
                segment_count: 2,
                segments: chain(2),
                ..honest
            };
            row.segments[5].position[0] = 1.0e-45; // one bit, in a slot the chain does not reach
            row
        };
        for (row, refusal) in [
            (
                CreatureState {
                    segment_count: 0,
                    segments: chain(1),
                    ..honest
                },
                EncodeError::SegmentCountOutOfRange { creature_id: 0, count: 0 },
            ),
            (
                CreatureState {
                    segment_count: SEGMENTS_MAX + 1,
                    segments: chain(SEGMENTS_MAX),
                    ..honest
                },
                EncodeError::SegmentCountOutOfRange {
                    creature_id: 0,
                    count: SEGMENTS_MAX + 1,
                },
            ),
            (poisoned, EncodeError::TickStateNotFinite { creature_id: 0 }),
            (dirty, EncodeError::SegmentSlotNotZero { creature_id: 0 }),
        ] {
            let lying = Message::TickState {
                header,
                states: vec![row],
                foods: Vec::new(),
            };
            let mut out = Vec::new();
            assert_eq!(encode(&lying, &mut out), Err(refusal));
            assert!(out.is_empty(), "nothing is written before a refusal");
        }
        // On the wire: an honest frame patched at the count, at a trailing yaw, at a dead slot.
        let honest_frame = frame_of(&Message::TickState {
            header,
            states: vec![CreatureState {
                segment_count: 2,
                segments: chain(2),
                ..honest
            }],
            foods: Vec::new(),
        });
        let row_at = FRAME_HEADER_BYTES + TICK_HEADER_BYTES;
        let mut over = honest_frame.clone();
        over[row_at + 44..row_at + 48].copy_from_slice(&(SEGMENTS_MAX + 1).to_le_bytes());
        assert_eq!(
            decode(MessageType::TickState as u8, &over[FRAME_HEADER_BYTES..]),
            Err(DecodeError::SegmentCountOutOfRange {
                creature_id: 0,
                count: SEGMENTS_MAX + 1
            })
        );
        let mut nan = honest_frame.clone();
        nan[row_at + 48 + 12..row_at + 48 + 16].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(
            decode(MessageType::TickState as u8, &nan[FRAME_HEADER_BYTES..]),
            Err(DecodeError::TickStateNotFinite { creature_id: 0 })
        );
        let mut dead = honest_frame.clone();
        dead[row_at + 48 + 20 * 4] = 1; // the fifth slot's first byte
        assert_eq!(
            decode(MessageType::TickState as u8, &dead[FRAME_HEADER_BYTES..]),
            Err(DecodeError::SegmentSlotNotZero { creature_id: 0 })
        );
        // And the honest one, with a head whose position is a NaN: the head is judged too.
        let mut head = honest_frame;
        head[row_at + 4..row_at + 8].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert_eq!(
            decode(MessageType::TickState as u8, &head[FRAME_HEADER_BYTES..]),
            Err(DecodeError::TickStateNotFinite { creature_id: 0 })
        );
    }

    /// Bombardment: deterministic junk, every length up to a whole tick-state, every type byte
    /// over a sample of them. The assertion is the doctrine itself: the codec returns, it never
    /// panics. The generator is a fixed linear congruence so a failure reproduces exactly.
    #[test]
    fn no_input_panics_the_decoder() {
        let mut seed: u64 = 0x1DA7_2026;
        let mut junk = Vec::with_capacity(max_frame_bytes());
        for length in 0..=(max_frame_bytes() - FRAME_HEADER_BYTES) {
            junk.clear();
            for _ in 0..length {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                junk.push((seed >> 56) as u8);
            }
            for type_byte in 0..=12u8 {
                let _ = decode(type_byte, &junk);
            }
            let _ = decode((seed >> 40) as u8, &junk);
        }
    }
}

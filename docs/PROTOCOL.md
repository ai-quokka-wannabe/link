# The Wire, Drawn

A picture book of the Link protocol, version 14. The contract of record is the C header
[`include/lnk/lnk_protocol.h`](../include/lnk/lnk_protocol.h): it pins every byte, and when this page
and the header disagree, the header is right. What the messages *mean* - the tick lifecycle, the trust
stance, the deferred list - is ruled in the flagship's
[docs/TOPOLOGY.md](https://github.com/ai-quokka-wannabe/tron-grid-lite/blob/main/docs/TOPOLOGY.md).
This page only draws what both of them already say.

---

## Who Talks to Whom

Master Control is the server and holds the world; everything else is a client. A client says in its
HELLO which of the two roles it plays: a **spectator** (the Grid window a human watches and listens
through) or a **creature host** (the Grid hosting a Program, such as rc-worm, and its senses). Every
one of them loads the same `link` library, so both ends of every arrow in the
[README's picture](../README.md) run one implementation.

A spectator owns no body. The C table refuses to stage ACTIONS, REZ or DEREZ from a spectator,
or PROPRIOCEPTION or REFUSED to one. Rust callers using the lower-level `Connection::queue`
must check the role themselves. Every live connection checks the role on receipt.
A host may request a leave for a creature it owns. Master Control checks ownership and
broadcasts the accepted DEREZ. HELLO and WELCOME belong to the handshake alone.
Repeating either ends that connection.

---

## A Frame on the Wire

Every message after the handshake travels in one frame: three bytes of header, little-endian, then
exactly as many payload bytes as the header says. There is no struct for the header - a C struct of a
`uint16_t` and a `uint8_t` would be padded to four bytes - so it is read and written as bytes.

```mermaid
flowchart LR
    L["length<br/>uint16, little-endian<br/>bytes 0 and 1"] --> T["type<br/>uint8<br/>byte 2"] --> P["payload<br/>exactly length bytes<br/>at most 65,535"]
```

The receiver checks the length against the type *before* copying anything: a fixed-size message must
be exactly its struct's size, and the three variable-size ones (REZ, TICK_STATE, PROPRIOCEPTION) must
allow a whole number of rows under the caps. After reading the payload, the receiver checks its
counts against that same length before copying any row.

---

## The Twelve Messages

| Type | Message | Direction | Payload bytes |
|-----:|---------|-----------|---------------|
| 1 | HELLO | client to server, first frame after the magic | 48 |
| 2 | WELCOME | server to client, accepting a HELLO | 32 |
| 3 | REZ | creature host to server; server to every client | 48 + 12 per vertex + 16 per triangle + 32 per material |
| 4 | TICK_STATE | server to every client, every tick | 16 + 188 per creature + 24 per orb of food |
| 5 | ACTIONS | creature host to server | 96 |
| 6 | EVENT | server to every client | 32 |
| 7 | DEREZ | server to every client; a creature host may send one for a creature it owns | 16 |
| 8 | PING | either direction | 8 |
| 9 | PONG | either direction, answering a PING | 8 |
| 10 | BYE | either direction | 0 |
| 11 | PROPRIOCEPTION | server to the one host that owns the creature | 168 + 52 per contact |
| 12 | REFUSED | server to the one host whose REZ it did not honour | 16 |

Type 0 is invalid, deliberately, so a zeroed buffer read as a message refuses loudly. An EVENT is one
of three kinds - VOCALISATION, SCRATCH or FOOD_GONE - and a REFUSED names one of four reasons -
OWNED, FULL, CROWDED or BOUNDS.

---

## A Session's Life

One creature host and one spectator in a world Master Control runs. The handshake is the same for
both roles; only the host rezzes a creature and stages ACTIONS.

```mermaid
sequenceDiagram
    participant H as Creature host
    participant MC as Master Control
    participant S as Spectator

    Note over H,MC: Handshake
    H->>MC: magic LNK1, then HELLO (version, fingerprints, role)
    alt the protocol version and both fingerprints match
        MC->>H: WELCOME (current tick, tick length, client id, reflection attenuation)
        MC->>H: REZ of every creature already living
    else they do not
        MC-->>H: one line of plain text saying why, then close
    end
    S->>MC: magic LNK1, then HELLO (role spectator)
    MC->>S: WELCOME, then REZ of every creature already living

    Note over H,MC: Embodiment
    H->>MC: REZ (creature id, bounds, chain, body mesh)
    alt honoured
        MC->>H: REZ, relayed
        MC->>S: REZ, relayed
    else not honoured
        MC->>H: REFUSED (OWNED, FULL, CROWDED or BOUNDS)
    end

    loop every tick
        H->>MC: ACTIONS (intent for a tick, the previous tick's piggybacked)
        MC->>H: TICK_STATE (every creature, every orb of food)
        MC->>S: TICK_STATE
        opt something sounded
            MC->>H: EVENT (VOCALISATION, SCRATCH or FOOD_GONE)
            MC->>S: EVENT
        end
        MC->>H: PROPRIOCEPTION (the owner's letter, after its tick)
    end

    opt an end heard nothing for a second
        MC->>H: PING
        H->>MC: PONG
    end

    H->>MC: BYE
    MC->>S: DEREZ (the host's creatures leave with it)
```

What the picture cannot show:

- **Late join is not a special case.** WELCOME is followed by the REZ of every live creature and then
  the next TICK_STATE, whether the client arrived first or an hour late.
- **WELCOME carries the world's reflection attenuation** (since v13): the fraction of light and of
  sound a surface returns at each mirror bounce, in [0, 1], the same for the Grid and every body.
  Master Control chooses it at launch, so it is not in the world fingerprint HELLO carries; every
  client adopts the server's, and a replay takes it from the Disk's header.
- **A non-finite float is a malformed frame, in every message** (since v13 in ACTIONS, EVENT and
  WELCOME too): a NaN or an infinity is refused on both ends, and a peer that sends one is hung up on.
- **TICK_STATE is the whole settled world, every tick** - no deltas, no acknowledgements.
- **ACTIONS carry the previous tick's intent beside the new one**, so one lost or late message loses
  nothing. A silent network gets the last accepted intent repeated for one tick, then a zeroed coast.
- **An EVENT is never load-bearing state.** A client that misses one has missed a sound, not the world.
- **PROPRIOCEPTION is a letter, not a broadcast:** only the host that owns the creature receives it,
  and a spectator never does.
- **The body's rotation sense is the world's to compose** (since v14): `angular_velocity` rides in the
  letter beside the specific force, so the host derives nothing from TICK_STATE.
- **BYE is a courtesy, not a contract.** A power cut sends no BYE; an end that hears nothing for ten
  seconds declares the other dead, and a dead host's creatures stay in the world on the neutral reflex.
- **Refusals before WELCOME are text, not frames** - bad magic, a wrong version or fingerprint, an invalid role, a
  different world - because they happen before the two ends have agreed they speak the same frames.

---

## Picture and Sound from One Tick

Link preserves frame order. It does not mark the end of a tick. The rules below rely on
Master Control sending TICK_STATE for N, then every EVENT for N, then the owners' letters
for N, before the next snapshot. A DEREZ can come between the state and the sounds.
An empty poll means only that no whole frame is ready.

**Both roles borrow data until the next poll or close.** Consume or copy each REZ model and
each snapshot's creature and food rows before polling again. Keep the models and velocities
for that snapshot with it. Collect events with the same tick in order.

- **A hosted learner** takes the eyes and ears from one Program callback. For every
  body it owns, the host must also consume or copy each letter's contacts before polling
  again. Keep the letter and contacts together by tick and creature ID. Once all the
  matching letters arrive, every sound for that tick has already arrived.
- **A spectator** owns no body. The next TICK_STATE closes the previous set, even if it
  held no sounds. A host without a body follows this rule too, for example while waiting
  for its first REZ or after a refusal. A complete set costs one tick of delay.

A PONG answers a PING. It says nothing about movement. An observing host can refrain from
sending ACTIONS from the outset. To request a stop when an ordinary Program goes silent,
send explicit zero actions. With missing ACTIONS the world can repeat the last accepted
intent for one tick before coasting.

A BYE closes the final set only if the sender guarantees a complete tick before saying
goodbye. Link can append BYE to whatever has been staged, including part of a tick.
Without that guarantee, or on a broken connection, discard the unfinished set and start
afresh at WELCOME.

## Inside a TICK_STATE

The one message that grows with the world. Its length must equal the header plus every row, checked
before any copy; the largest legal TICK_STATE (256 creatures, 64 orbs) is 49,680 bytes of payload,
under the framing's 65,535.

```mermaid
flowchart LR
    F["frame header<br/>3 bytes"] --> H["LnkTickStateHeader<br/>16 bytes<br/>tick, creature_count, food_count"]
    H --> C["creature_count rows<br/>LnkCreatureState<br/>188 bytes each"]
    C --> D["food_count rows<br/>LnkFoodState<br/>24 bytes each"]
```

A creature's row carries its head's pose, velocity and voice, then its chain: how many segments it has
and the poses of up to seven trailing ones, in a fixed array so every row is the same size. REZ and
PROPRIOCEPTION follow the same pattern - a fixed header, then counted rows - and their exact rules sit
beside their structs in the header.

## Inside a PROPRIOCEPTION

The owner's letter: a 168-byte header with no padding and no reserved tail, then `contact_count`
rows of `LnkContact`, 52 bytes each, at most `LNK_CONTACTS_MAX`. Every float in it is finite or the
frame is refused.

| Field | Offset | Bytes | Meaning |
| --- | ---: | ---: | --- |
| `tick` | 0 | 8 | The tick this body felt |
| `creature_id` | 8 | 4 | Whose body |
| `grounded` | 12 | 1 | 1 when the feet touch the ground, else 0 |
| `reserved0` | 13 | 3 | Always zero |
| `specific_force` | 16 | 12 | Metres per second squared, body frame - what an otolith reads |
| `angular_velocity` | 28 | 12 | Radians per second, body frame, right-handed - what semicircular canals read (since v14) |
| `joint_angles` | 40 | 28 | Seven servo angles, radians |
| `joint_torques` | 68 | 28 | Seven servo torques, newton-metres |
| `contact_count` | 96 | 4 | Rows that follow |
| `intake` | 100 | 4 | What the body swallowed this tick |
| `odour` | 104 | 64 | Sixteen bound fractions, left amphid then right |

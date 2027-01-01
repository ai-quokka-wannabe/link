# link

**Link is the wire of the Grid: the one protocol library that the world server and every window and
creature on the Grid load to talk to each other.**

```mermaid
flowchart LR
    HOST["Creature host<br/>the Grid hosting a Program,<br/>such as rc-worm"]
    MC["Master Control<br/>the world server, Rust"]
    SPEC["Spectator<br/>the Grid window you watch"]
    HOST -- "REZ, ACTIONS" --> MC
    MC -- "TICK_STATE, EVENT, PROPRIOCEPTION" --> HOST
    MC -- "TICK_STATE, EVENT" --> SPEC
```

Every box loads the same built `link` library and every arrow is a Link connection over TCP. A creature
host embodies a creature (REZ) and sends what its Program wants to do (ACTIONS); Master Control steps
the world and sends back the whole settled world every tick (TICK_STATE), the sounds in it (EVENT), and
to each creature's own host what its body felt (PROPRIOCEPTION). [docs/PROTOCOL.md](docs/PROTOCOL.md)
draws a session's whole life, message by message, including how to keep
[picture and sound on the same tick](docs/PROTOCOL.md#picture-and-sound-from-one-tick).

## Start Here

```bash
cargo build --release
cargo test
```

Rust 1.99.1, pinned by `rust-toolchain.toml` and installed by [rustup](https://rustup.rs/) on first
use; a C toolchain for the linker, and nothing else.

- **Looking for something to do?** The
  [good first issues](https://github.com/ai-quokka-wannabe/link/issues?q=is%3Aopen+label%3A%22good+first+issue%22)
  are picked to be small and self-contained.
- **Ready to send a change?** [CONTRIBUTING.md](CONTRIBUTING.md) says how, and how you are credited.
- **Setting up from nothing?** [docs/DEV_ENV_SETUP.md](docs/DEV_ENV_SETUP.md) builds and tests the
  wire on Windows or Linux exactly as CI does, and says how a change to the wire reaches the other
  three repositories. The flagship's
  [RUNNING_THE_GRID.md](https://github.com/ai-quokka-wannabe/tron-grid-lite/blob/main/docs/RUNNING_THE_GRID.md)
  stands the whole ecosystem up.

## What Link Is

**Link** is the library's official name, capitalised the way Master Control is; `link`, lowercase,
names only this repository. Master Control and every TronGrid Lite instance load it as the same
shared binary — Rust behind a plain C ABI — so the two ends of the wire cannot drift apart: there is
no second implementation to disagree with the first.

## The Four Repositories

link is one of four repositories in the [ai-quokka-wannabe](https://github.com/ai-quokka-wannabe)
organisation, and it is the contract between two of them.
[tron-grid-lite](https://github.com/ai-quokka-wannabe/tron-grid-lite) is the Grid — the renderer,
the senses and both of today's client roles;
[master-control](https://github.com/ai-quokka-wannabe/master-control) is the world server the
clients answer to; [rc-worm](https://github.com/ai-quokka-wannabe/rc-worm) is the first
Program. Who owns what, and why every delegation is the way it is, lives in the
flagship's [docs/TOPOLOGY.md](https://github.com/ai-quokka-wannabe/tron-grid-lite/blob/main/docs/TOPOLOGY.md)
— one table, kept in one place, pointed at from everywhere. That document is also the wire's
design authority: design changes land there before code lands here.

Where the four are headed together — one persistent Grid where AI creatures live and human Users
enter with avatars to meet them, an aim of years taken in baby steps — is set down in
[docs/VISION.md](docs/VISION.md): the organisation's long arc, mirrored word for word on its
[landing page](https://github.com/ai-quokka-wannabe), and the wire's part in it.

## The Doctrine

- **Rust, and `std` only — zero third-party crates.** The parser is the attack surface: the
  named disasters in the audit behind TOPOLOGY.md were memory-safety bugs in C++ packet parsers,
  so the one component that eats hostile bytes is the organisation's one memory-safe-language
  component. `std::net` carries TCP, and the framing is hand-written plain old data.
  Rust-the-language, not Rust-the-ecosystem.
- **A narrow C ABI.** The Grid is C++ and Master Control loads the built library, never the
  crate, so the boundary is `#[repr(C)]` structs published as a C header, layout-asserted on both
  sides and fingerprinted in the flagship's `program-abi` manner.
- **No panic crosses the boundary.** Every exported function catches unwinding at the edge and
  returns an error code — the flagship's noexcept doctrine in Rust clothing.
- **One binary rather than one source.** Master Control, the creature host and the spectator all
  load the same `link` library, so a protocol drift between them is unrepresentable.

## Consuming From CMake

A CMake consumer never learns cargo exists: `add_subdirectory()` this repository and it offers
exactly three things — the header target `lnk` (link against it like any other library; headers
only, because nothing links Link at build time), the residence-rule function
`lnk_copy_beside(<target>)` (copies the built library beside the executable that loads it), and
the `LNK_LIBRARY_FILE`/`LNK_FINGERPRINT_FILE` paths for tests that pin against them.
`LANGUAGES NONE`, so consuming Link enables no compiler in the consumer's build. The flagship is
the living example — and Link's own CI and release pipeline build through this same face on both
platforms, so it cannot rot: it is the build, not a side check.
`cmake --workflow --preset default` is the whole ceremony, presets in the flagship's manner.

## Where It Stands

The contract is pinned at protocol version 14: `include/lnk/lnk_protocol.h` carries the framing,
all twelve messages as no-padding PODs, and the version and fingerprint checked on connection and replay —
mirrored field for field and size-asserted again in `src/protocol.rs`, guarded in CI by
`tools/check_protocol_version.py`, and drawn in [docs/PROTOCOL.md](docs/PROTOCOL.md). Link refuses an impossible REZ length
as soon as the three frame header bytes arrive. The payload must fit whole vertex, triangle and material
rows within their caps. A refused frame header closes the connection immediately, even while the
caller still holds its handle. The transport carries frames over TCP — a mismatched contract is refused at the handshake in words a
human can read. The built library exports one symbol, `lnkGetClientVTable`
(`include/lnk/lnk_client.h`), behind which both ends of the wire live — the connecting client
and the listening server, localhost-only while the trust stance holds; no panic ever crosses
it, and the default port is 30702, Tron's own designation guarding the doorway. Every message
has a direction and a place in the session. A spectator cannot claim, drive or remove a body,
and the owner's letters go only to a creature host. Beside the wire, the
Disk: a recorder whose socket is a file and a replayer that reads it back through the same
table, so a world's life is replayed by the very code that heard it. A Disk and a live WELCOME
require the same finite tick length and reflection attenuation in [0, 1]. The consumers are
Master Control (the server half) and TronGrid Lite (both client roles). The etapes and what is
open live in [TODO.md](TODO.md), the history in [CHANGELOG.md](CHANGELOG.md).

## Contributors

Everyone who helps is credited here, for any kind of contribution: code, documentation, bug reports,
reviews, ideas, answers in Discussions. The list follows the
[All Contributors](https://allcontributors.org/en/reference/specification/) specification and is kept by hand;
[CONTRIBUTING.md](CONTRIBUTING.md#credit-and-copyright) says how to add yourself. Contributors keep the
copyright of what they write.

| Contributor | Contributions |
|-------------|---------------|
| [Matej Gomboc](https://github.com/MatejGomboc) | 💻 📖 🎨 🤔 🔬 🚇 🚧 ⚠️ |

The emoji follow the [All Contributors emoji key](https://allcontributors.org/en/reference/emoji-key/).

## Licence

Copyright © 2026 The AiQuokkaWannabe Authors <https://github.com/ai-quokka-wannabe/link>, listed under [Contributors](#contributors).

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 3 of the License, or
(at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
GNU General Public License for more details.

See the attached [LICENCE](LICENCE) file for more info.

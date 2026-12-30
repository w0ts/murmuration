# Parts by others, and their licences

Our own files are AGPL-3.0-or-later, also those without a licence line. This is a reading of the licence texts, not legal advice.

| Part | Licence | Text |
|---|---|---|
| tinkerglass, `forks/tinkerglass` | AGPL-3.0-or-later with a term under section 7(b): keep "toolya — https://toolya.dev" and the NOTICE; `contract/` also MIT | `LICENSE`, `NOTICE`, `contract/LICENSE-MIT` there |
| its npm packages (loaded when building) | MIT and others | `forks/tinkerglass/THIRD-PARTY-NOTICES` |
| nanopb, `forks/tinkerglass/device/lib/nanopb` | zlib | `LICENSE.txt` there |
| Analog, `forks/analog` | AGPL-3.0-or-later | `LICENSE`, `NOTICE` there |
| — OpenDJI by LAP87 | MIT | `forks/analog/view/LICENSE.OpenDJI` |
| — OpenN3Display, analog-n3 | GPL-3.0-or-later | `forks/analog/LICENSE.analog-n3` |
| fpvOS, `forks/fpvos` | AGPL-3.0-or-later | `LICENSE`, `NOTICE` there |
| — from fpvDROID (`ar8030_*`) | GPL-2.0-or-later | in the files |
| — Open8030; gehee/fpvOS; CEVA-X reference | MIT; GPL-3.0; AGPL-3.0 | `THIRD-PARTY-NOTICES` there |
| ELRS Backpack, Aircraft List, Real View Wide, `mods/` | AGPL-3.0-or-later | `LICENSE`, `NOTICE` there |
| Network, AirDrop, Screencast, converted to Rust, `os/plugins` | AGPL-3.0-or-later | `NOTICE` in each |
| Betaflight setup, `os/plugins/betaflight`: new code after [BF Configurator](https://github.com/kalabayevaltair/tinkerglass-mod-bfconfig) by kalabayevaltair; messages, limits and the commands of a backup read in Betaflight's source (GPL-3.0) | AGPL-3.0-or-later | `NOTICE` there |
| Backgrounds `mods/home/assets/{aurora,stars}.jpg` | AGPL-3.0-or-later, made by tinkerglass's own code | `forks/tinkerglass/mods/background` |
| OSD letters `*.dpf`, `goggles-inav.ofa` of INAV and Betaflight | GPL-3.0 | `mods/home/assets/LICENSE-GPL3.txt`, `FONTS.md` |
| Atkinson Hyperlegible: `*.ttf`, `*.tgf`, `*.woff2`, `*-atkinson.*` | SIL OFL 1.1 | `mods/home/assets/OFL.txt`, `forks/tinkerglass/device/lib/ui/font/OFL.txt` |
| Test values in `os/plugins/airplay/src/video.rs`, from doubletake | LGPL-3.0 | `os/plugins/airplay/NOTICE` |

**Rust crates** (loaded when building, not in here; versions in the `Cargo.lock` files): MIT or Apache-2.0, except
nix, memoffset, generic-array, cfg_aliases, zmij (MIT); curve25519-dalek, ed25519-dalek, x25519-dalek, subtle (BSD-3-Clause);
rustix, linux-raw-sys (Apache-2.0 with LLVM exception, Apache-2.0 or MIT); memchr (Unlicense or MIT);
unicode-ident (MIT or Apache-2.0, and Unicode-3.0); fiat-crypto (MIT, Apache-2.0 or BSD-1-Clause).
A built package brings their texts: `tools/onepackage/texts.py`.
The demo also has parts of Emscripten (MIT) and musl (MIT) in it.

**Names.** DJI, Goggles 3, HDZero, Betaflight, INAV, ExpressLRS, AirPlay, AirDrop, tinkerglass and others belong to their owners.
They only say what this works with or comes from.

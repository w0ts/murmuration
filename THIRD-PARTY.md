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
| [fpvOS](https://github.com/OpenOFDM/tinkerglass-mod-fpvos), `forks/fpvos` | AGPL-3.0-or-later | `LICENSE`, `NOTICE` there |
| — from fpvDROID (`ar8030_*` and others) | GPL-2.0-or-later, used under version 3 | `NOTICE` there names the files |
| — HUD, menu, Stats and others from gehee's fpvOS, kestrel-gnd, kestrel-air | GPL-3.0-only | `NOTICE`, `LICENSES` there |
| — Open8030; CEVA-X reference | MIT; AGPL-3.0 | `THIRD-PARTY-NOTICES`, `LICENSES` there |
| — from [OpenOFDM](https://github.com/OpenOFDM/openofdm): Goggles N3 radio parts (`dsp/m7/l1c/rfic.c`, `test/fpvos_l1c_n3_test.c`) | `rfic.c`: MIT. The test: AGPL-3.0-or-later, modelled on OpenOFDM's test (AGPL-3.0-or-later) | `rfic.c`: `forks/fpvos/LICENSES/MIT-OpenOFDM.txt`. The test: in the file |
| — CEVA-XC toolchain `dsp/ceva/sdk`, by 0x796935 (yi5), from [tinkerglass-mod-open-ofdm](https://github.com/earlynerd/tinkerglass-mod-open-ofdm) | MIT | `README.md` there |
| — from OpenOFDM: change from Analog (`include/fpvos_analog.h`), record times (`preload/rec_times.c`, `movtime.c`) | AGPL-3.0-or-later | in the files |
| — OSD font `include/osd_font_bf.h`, of Betaflight | GPL-3.0-only | `NOTICE`, `LICENSES` there |
| HUD in fpvOS's look, `mods/home/hud/authors`: from fpvOS, with parts of kestrel-gnd | AGPL-3.0-or-later, GPL-3.0-only | `NOTICE` there, `mods/home/assets/LICENSE-GPL3.txt` |
| All four antennas on the Goggles N3, in `forks/analog` (`view/load.c`, `contract.json`): by LAP87, from [Raven](https://github.com/raven-analog/raven) | AGPL-3.0-or-later | `forks/analog/THIRD-PARTY-NOTICES` |
| DJI's camera view beside a receiver, in `forks/analog`, `forks/fpvos`: from [OpenOFDM](https://github.com/OpenOFDM/openofdm) by fpvdangy | AGPL-3.0-or-later | `NOTICE` in each |
| Home's recorder, `mods/home/preload`: built on Analog's recorder, with the record times of OpenOFDM by fpvdangy and Raven's way to check that a frame rate was taken | AGPL-3.0-or-later | `mods/home/NOTICE` |
| ELRS Backpack, Aircraft List, Real View Wide, Update Blocker, `mods/` | AGPL-3.0-or-later | `LICENSE`, `NOTICE` there |
| Network, AirDrop, Screencast, converted to Rust, `os/plugins` | AGPL-3.0-or-later | `NOTICE` in each |
| Betaflight setup, `os/plugins/betaflight`: new code after [BF Configurator](https://github.com/kalabayevaltair/tinkerglass-mod-bfconfig) by kalabayevaltair; messages, limits and the commands of a backup read in Betaflight's source (GPL-3.0) | AGPL-3.0-or-later | `NOTICE` there |
| USB network adapter, `os/plugins/usbnet/kernel`: files of Linux 5.4.123, and `tg_ecm.ko` built from them. Not available in this version. Its test, `os/plugins/usbnet/lab`, is ours; it loads Linux, busybox and mksh, which are not in here | GPL-2.0-or-later and GPL-2.0 | `os/package/NOTICE`, in the files |
| Backgrounds `mods/home/assets/{aurora,stars}.jpg` | AGPL-3.0-or-later, made by tinkerglass's own code | `forks/tinkerglass/mods/background` |
| Backgrounds `dusk`, `last-light`, `long-exposure`, `plain`, `plain-wide` there: ours, computed | AGPL-3.0-or-later | `LICENSE` |
| Logo `mods/home/assets/logo-fpvos.tgl`, from [gehee/fpvOS](https://github.com/gehee/fpvOS) | GPL-3.0 | `mods/home/NOTICE`, `mods/home/assets/LICENSE-GPL3.txt` |
| OSD letters `*.dpf`, `goggles-inav.ofa` of INAV and Betaflight | GPL-3.0 | `mods/home/assets/LICENSE-GPL3.txt`, `FONTS.md` |
| Chakra Petch: `hud_*.tgf`, `ChakraPetch-SemiBold.ttf` | SIL OFL 1.1 | `mods/home/assets/hud_font_OFL.txt`, `forks/fpvos/service/hud_font/OFL.txt` |
| Atkinson Hyperlegible: the other `*.ttf` and `*.tgf`, `*.woff2`, `*-atkinson.*` | SIL OFL 1.1 | `mods/home/assets/OFL.txt`, `forks/tinkerglass/device/lib/ui/font/OFL.txt` |
| Test values in `os/plugins/airplay/src/video.rs`, from doubletake | LGPL-3.0 | `os/plugins/airplay/NOTICE` |

**Rust crates** (loaded when building, not in here; versions in the `Cargo.lock` files): MIT or Apache-2.0, except
nix, memoffset, generic-array, cfg_aliases, zmij (MIT); curve25519-dalek, ed25519-dalek, x25519-dalek, subtle (BSD-3-Clause);
rustix, linux-raw-sys (Apache-2.0 with LLVM exception, Apache-2.0 or MIT); memchr (Unlicense or MIT);
unicode-ident (MIT or Apache-2.0, and Unicode-3.0); fiat-crypto (MIT, Apache-2.0 or BSD-1-Clause).
A built package brings their texts: `tools/onepackage/texts.py`.
The demo also has parts of Emscripten (MIT) and musl (MIT) in it.

**Names.** DJI, Goggles 3, HDZero, Betaflight, INAV, ExpressLRS, AirPlay, AirDrop, tinkerglass and others belong to their owners.
They only say what this works with or comes from.

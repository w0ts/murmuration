# Murmuration

A home screen for [tinkerglass](https://github.com/tinkerglass-org/tinkerglass) on the DJI Goggles 3 (`zv902`, firmware `01.00.1600`). DJI's own system stays underneath.
One screen for DJI's own link, Analog and fpvOS (locked in this version); network, web page, recordings and settings are in the same place.

Murmuration builds on the work of the tinkerglass authors and of the people behind Analog and fpvOS. Without them it would not exist.
It is a separate experiment and not an official tinkerglass project. If you want the original, go to
[tinkerglass](https://github.com/tinkerglass-org/tinkerglass).

**Experimental, not for flying.** Most of it was tested on a computer only. It takes the radio from DJI's software.
Use it on the bench, propellers off, at your own risk. No warranty (LICENSE, sections 15 and 16).

**fpvOS is a receiver under test.** It is locked as delivered: it does not transmit, and no session starts, so there is no fpvOS picture.
The earlier versions published here (up to load-nineteen) have no such lock and can transmit. Do not use fpvOS with them: their heat protection is not proven, and up to load-eighteen it read old temperature values.

**Page:** https://w0ts.github.io/murmuration/
**Demo in the browser:** https://w0ts.github.io/murmuration/demo/ (everything in it is made up).
This is its source: the version of both is in `os/package/VERSION`. The demo also shows HDZero, which is not in this source.
In the demo fpvOS starts and shows a test picture. On the goggles it is locked.

Not affiliated with, authorized or endorsed by DJI or any other maker named here.

Betaflight setup (off as delivered) is for the bench only. It was tried with Betaflight's simulator, never with a real flight controller.
The same is true for its new full backup and restore.

DJI's firmware updates are blocked as delivered, and the goggles tell DJI's apps the installed firmware version in the updater's place; another version can be chosen. Both can be switched off.

**Tried on the goggles** on 1 January 2027, from memory only: version 30 started, passed its own health check and opened Home. That build also had parts that are not in this source, and still the old colours.

New in this version, tested on a computer only and not yet confirmed on the goggles:

- **Armed drone:** before another receiver, DJI, pairing or a recording ends its picture, Home asks.
- **Update from a computer:** refused while a drone is known to be armed.
- **Web page over Wi-Fi:** a change needs only the password, no login first, also while a receiver runs.
- **Analog:** goggles switched off while it runs: it does not start by itself at the next power-on, unless Auto-start last receiver is on. The last channel stays chosen.
- **fpvOS:** power and bandwidth of the air unit are one setting for Home, channel list and web page. No effect while fpvOS is locked.

Not available, or not confirmed on the goggles yet:

- **The web page over the USB cable** is not available in this version.
- **The left panel over DJI's picture** is new and on as delivered. The other panels there are DJI's.
- **Sharing with the front camera on** is new and has not been tried. The program that makes this video is not in this source.
- **Video sharing beside a receiver** is locked. The program that would send the receiver's picture alone is not in this source.
- **The search for all drones** is off. Its radio part is not in this source, so switching it on does nothing.
- **"Start on: Scan"** for Analog. As delivered it starts on its last channel.
- **Analog's Noise reduction and Sharpness** (on as delivered), **Grain filter and Cross-colour filter** (off).

## Motivation

The DJI Goggles 3 can receive more than DJI's own link: the tinkerglass community has written receivers for Analog and fpvOS.
Murmuration began in December 2026 with one pair of goggles that was to be used with all three.

The aim is a home screen from which all three can be started, one receiver at a time. Safety is a condition: test from memory
first, a rescue mode, a way back. If parts of it turn out to be useful, they may be offered to tinkerglass.

## What is where

| Folder | What |
|---|---|
| `rust/` | Home, the screen on the goggles; the player for recordings; what tells drones apart in the search |
| `mods/home/` | Home's C parts: inside DJI's UI, switch between receivers, simulator, OSD letters |
| `os/` | core and services: network, web page, network folder, video and screen sharing, AirPlay, Betaflight setup, network filter |
| `mods/` (others) | ELRS Backpack, Aircraft List, Real View Wide (Camera view), Update Blocker, changed |
| `forks/` | tinkerglass, Analog, fpvOS, changed. `CHANGED.txt` in each: from which commit, and which files |
| `base/` | builds the small base, and makes a module of each plugin in a finished package, with its licence texts. From memory only, at your own risk, firmware `01.00.1600`; never update the goggles. `base.zip` is not to be installed by itself: it has no menu and no Home. What installs it with its modules, and the way back, is not in this source |
| `demo/` | what makes the browser demo out of the same source. On GitHub `.github/workflows/demo.yml` does it whenever one of them changes |
| `site/`, `site.json` | the page on GitHub Pages, put together with the newest demo by the [w0ts site builder](https://github.com/w0ts/w0ts.github.io) |

`rust/app/examples/fpvos_side.rs` is a test program for the receivers' rig, added after the package was built; it is in no package.
The Mac app is not in this source; its page on the goggles then says "Not in this version".
`home` and `tg` are links that the build uses. Pictures that the authors' READMEs show are not here; they are in the authors' repositories.

## Build

macOS on Apple silicon; that is where it was tried. Versions are those that were used, others may do.

| Needed | For |
|---|---|
| Rust 1.101 by [rustup](https://rustup.rs), toolchain `stable` | all |
| `rustup component add rust-src --toolchain stable`, `rustup target add aarch64-linux-android --toolchain stable` | the goggles |
| Android NDK r30 (`ANDROID_NDK_HOME`, or Homebrew's `android-ndk`) | the goggles |
| Node.js 26, pnpm 12, Python 3 | package, demo |
| Emscripten 7.0.5 (Homebrew's `emscripten`), Google Chrome for the checks | demo |

```sh
sh tools/home.sh mac          # Home and its player for this computer: out/home/mac
sh tools/home.sh goggles      # Home and its player for the goggles:   out/home/goggles
sh tools/package.sh           # the whole package:      forks/tinkerglass/out/whole/*.zip   (FPVOS=0: without fpvOS)
# the base and its modules, out of a package with fpvOS: base/out
sh tools/package.sh && sh base/build.sh "$(ls "$PWD"/forks/tinkerglass/out/whole/*.zip)"
bash demo/build.sh            # the demo:               demo/out/index.html      (--check: and test it in Chrome)
```

`JOBS=4` sets how many compilers run at a time. The first run loads the crates, npm packages and Rust's library for Emscripten from the internet.

Simulator: `RUST=$PWD/out/home/mac/home sh mods/home/sim/run.sh` (needs SDL2). Home's tests: `sh tools/test.sh`.

No file of DJI is in here, and none is needed to build. The programs for the radio chip (`forks/fpvos/assets/*.bin`)
are the authors' own and are built from `forks/fpvos/dsp`.

## Authors

- tinkerglass: [Zuim](https://github.com/zuim), [grom-labs](https://toolya.dev) (toolya, natartos) and [contributors](https://github.com/tinkerglass-org/tinkerglass/graphs/contributors)
- [Analog](https://github.com/tinkerglass-org/tinkerglass-mod-analog): MacieGx, yi5 (0x796935), LAP87 ([OpenDJI](https://github.com/LAP87/OpenDJI)), dmitrii-galantsev, IIIEBA, FLORIANSV35, Zuim, stv0g, TamairNV, wrexik and [others](forks/analog/README.md#credits); [OpenN3Display](https://github.com/nitinbngowda/OpenN3Display) by nitinbngowda
- [Raven](https://github.com/raven-analog/raven): the DJIGoggles3Analog contributors: how Home's recorder checks that a frame rate was taken (`mods/home/preload/rec_dji.c`), and, by LAP87, all four antennas on the Goggles N3 (`forks/analog/view/load.c`, `contract.json`)
- [fpvOS](https://github.com/OpenOFDM/tinkerglass-mod-fpvos): Benedikt Kleiner, apoorv1in (DoTheDIY), earlynerd and [contributors](https://github.com/OpenOFDM/tinkerglass-mod-fpvos/graphs/contributors). HUD, menu and Stats from [fpvOS](https://github.com/gehee/fpvOS), [kestrel-gnd](https://github.com/gehee/kestrel-gnd) and [kestrel-air](https://github.com/gehee/kestrel-air) by gehee; radio from [fpvDROID](https://github.com/apoorv1in/fpvDROID) by apoorv1in, [Open8030](https://github.com/gehee/Open8030) by mh1412, [CEVA-X tools](https://github.com/E420Z/Dji-N3-G3-ceva-x-dsp-sdk-asm-dsm) by E420Z and the CEVA-XC toolchain by yi5 (0x796935); Goggles N3, change from Analog and record times from [OpenOFDM](https://github.com/OpenOFDM/openofdm) by fpvdangy, j4sper and others, and [its tinkerglass mod](https://github.com/earlynerd/tinkerglass-mod-open-ofdm) by earlynerd
- [Network](https://github.com/tinkerglass-org/tinkerglass-mod-network): dmitrii-galantsev. [AirDrop](https://github.com/Quintin-Online/tinkerglass-mod-airdrop): Quintin. [Screencast](https://github.com/tinkerglass-org/tinkerglass-mod-screencast): rodrigoniebla-cyber
- DJI's camera view beside a receiver: from [OpenOFDM](https://github.com/OpenOFDM/openofdm) by fpvdangy
- Betaflight setup: what it does and in which order comes from [BF Configurator](https://github.com/kalabayevaltair/tinkerglass-mod-bfconfig) by kalabayevaltair; written anew
- [ELRS Backpack](https://github.com/FLORIANSV35/tinkerglass-mod-backpack): FLORIANSV35, LeoArs06. [Aircraft List](https://github.com/tinkerglass-org/tinkerglass-mod-aircraft-list), [Real View Wide](https://github.com/tinkerglass-org/tinkerglass-mod-realview-wide), [OSD fonts](https://github.com/tinkerglass-org/tinkerglass-mod-osd-fonts): Zuim. [Update Blocker](https://github.com/tfourj/tinkerglass-mod-update-blocker): tfourj
- OSD letters: [INAV](https://github.com/iNavFlight/inav-configurator), [Betaflight](https://github.com/betaflight/betaflight-configurator). Fonts: [Atkinson Hyperlegible](https://www.brailleinstitute.org/freefont/), Braille Institute of America; [Chakra Petch](https://github.com/m4rc1e/Chakra-Petch) (HUD)
- Home, core, services, the changes and the demo: w0ts

This list may lack somebody: tell us, it will be mended. The authors named here did not make, check or approve this version.

## Licence

AGPL-3.0-or-later (`LICENSE`), with the additional term of toolya in `NOTICE`. Some files have other licences: `THIRD-PARTY.md`.

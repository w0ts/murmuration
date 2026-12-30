# Murmuration

A home screen for [tinkerglass](https://github.com/tinkerglass-org/tinkerglass) on the DJI Goggles 3 (`zv902`, firmware `01.00.1600`). DJI's own system stays underneath.
One screen starts DJI's own link, Analog, and fpvOS; network, web page, recordings and settings are in the same place.

Murmuration builds on the work of the tinkerglass authors and of the people behind Analog and fpvOS. Without them it would not exist.
It is a separate experiment and not an official tinkerglass project. If you want the original, go to
[tinkerglass](https://github.com/tinkerglass-org/tinkerglass).

**Experimental, not for flying.** Most of it was tested on a computer only. It takes the radio from DJI's software; fpvOS transmits on
5.8 GHz. Use it on the bench, propellers off, at your own risk. No warranty (LICENSE, sections 15 and 16).

**Do not transmit with fpvOS yet.** Its heat protection read old temperature values in all versions up to load-eighteen, so it could not see
the goggles get hot. This is fixed in this version, load-nineteen, and tested on a computer, but not yet proven on the goggles. Until that
is done, do not transmit with fpvOS, with any version.

Mended on 2026-12-29: with the front camera behind Home, the goggles could crash and restart (seen twice, each time after more than an hour).

**Page:** https://w0ts.github.io/murmuration/
**Demo in the browser:** https://w0ts.github.io/murmuration/demo/ (everything in it is made up).
This is its source: the version of both is in `os/package/VERSION`. The demo also shows HDZero, which is not in this source.

Not affiliated with, authorized or endorsed by DJI or any other maker named here.

Betaflight setup (off as delivered) is for the bench only. It was tried with Betaflight's simulator, never with a real flight controller.
The same is true for its new full backup and restore.

In the source, but not to be used yet, because nobody has tried them on the goggles:

- **Video sharing** is locked while a receiver runs (Analog, Raven, fpvOS). The program that would send the receiver's picture alone is not in this source.
- **The search for all drones** is off. Its radio part is not in this source, so switching it on does nothing.
- **Analog's scanner** is off.

The recordings' player is written anew in Rust. It has not played on the goggles yet.

## Motivation

The DJI Goggles 3 can receive more than DJI's own link: the tinkerglass community has written mods for Analog and fpvOS.
Murmuration began in December 2026 with one pair of goggles that was to be used with all three.

The aim is a home screen from which all three can be started, one receiver at a time. Safety is a condition: test from memory
first, a rescue mode, a way back. If parts of it turn out to be useful, they may be offered to tinkerglass.

## What is where

| Folder | What |
|---|---|
| `rust/` | Home, the screen on the goggles; the player for recordings; what tells drones apart in the search |
| `mods/home/` | Home's C parts: inside DJI's UI, switch between receivers, simulator, OSD letters |
| `os/` | core and services: network, web page, network folder, video and screen sharing, AirPlay, Betaflight setup, network filter |
| `mods/` (others) | ELRS Backpack, Aircraft List, Real View Wide, changed |
| `forks/` | tinkerglass, Analog, fpvOS, changed. `CHANGED.txt` in each: from which commit, and which files |
| `demo/` | what makes the browser demo out of the same source. On GitHub `.github/workflows/demo.yml` does it whenever one of them changes |
| `site/`, `site.json` | the page on GitHub Pages, put together with the newest demo by the [w0ts site builder](https://github.com/w0ts/w0ts.github.io) |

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
sh tools/package.sh           # the whole package:      forks/tinkerglass/out/whole/*.zip
bash demo/build.sh            # the demo:               demo/out/index.html      (--check: and test it in Chrome)
```

`JOBS=4` sets how many compilers run at a time. The first run loads the crates, npm packages and Rust's library for Emscripten from the internet.

Simulator: `RUST=$PWD/out/home/mac/home sh mods/home/sim/run.sh` (needs SDL2). Home's tests: `sh tools/test.sh`.

No file of DJI is in here, and none is needed to build. The programs for the radio chip (`forks/fpvos/assets/*.bin`)
are the authors' own and are built from `forks/fpvos/dsp`.

## Authors

- tinkerglass: [Zuim](https://github.com/zuim), [grom-labs](https://toolya.dev) (toolya, natartos) and [contributors](https://github.com/tinkerglass-org/tinkerglass/graphs/contributors)
- [Analog](https://github.com/tinkerglass-org/tinkerglass-mod-analog): MacieGx, yi5 (0x796935), LAP87 ([OpenDJI](https://github.com/LAP87/OpenDJI)), dmitrii-galantsev, IIIEBA, FLORIANSV35, Zuim, stv0g, TamairNV, wrexik and [others](forks/analog/README.md#credits); [OpenN3Display](https://github.com/nitinbngowda/OpenN3Display) by nitinbngowda
- [fpvOS](https://github.com/bkleiner/tinkerglass-mod-fpvos): Benedikt Kleiner; from [fpvDROID](https://github.com/apoorv1in/fpvDROID), [Open8030](https://github.com/gehee/Open8030), [fpvOS](https://github.com/gehee/fpvOS), [CEVA-X tools](https://github.com/E420Z/Dji-N3-G3-ceva-x-dsp-sdk-asm-dsm)
- [Network](https://github.com/tinkerglass-org/tinkerglass-mod-network): dmitrii-galantsev. [AirDrop](https://github.com/Quintin-Online/tinkerglass-mod-airdrop): Quintin. [Screencast](https://github.com/tinkerglass-org/tinkerglass-mod-screencast): rodrigoniebla-cyber
- Betaflight setup: what it does and in which order comes from [BF Configurator](https://github.com/kalabayevaltair/tinkerglass-mod-bfconfig) by kalabayevaltair; written anew
- [ELRS Backpack](https://github.com/FLORIANSV35/tinkerglass-mod-backpack): FLORIANSV35, LeoArs06. [Aircraft List](https://github.com/tinkerglass-org/tinkerglass-mod-aircraft-list), [Real View Wide](https://github.com/tinkerglass-org/tinkerglass-mod-realview-wide), [OSD fonts](https://github.com/tinkerglass-org/tinkerglass-mod-osd-fonts): Zuim
- OSD letters: [INAV](https://github.com/iNavFlight/inav-configurator), [Betaflight](https://github.com/betaflight/betaflight-configurator). Font: [Atkinson Hyperlegible](https://www.brailleinstitute.org/freefont/), Braille Institute of America
- Home, core, services, the changes and the demo: w0ts

This list may lack somebody: tell us, it will be mended. The authors named here did not make, check or approve this version.

## Licence

AGPL-3.0-or-later (`LICENSE`), with the additional term of toolya in `NOTICE`. Some files have other licences: `THIRD-PARTY.md`.

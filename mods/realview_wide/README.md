# realview_wide — the blur over the front cameras

> Based on Zuim's Real View Wide 0.7.0 (NOTICE). Its wide view ("Front camera FOV: Normal / Wide" in our package up to 0.7.2) is
> not part of this version: the sensor's full-width readout has the shape 1.29:1 and the display cannot enlarge a plane, so the
> picture covered 72 % of the width. A stored `wide` has no effect. `camera.c`, which changed DJI's camera service, is gone.

It has no setting. When Home wants the room behind it soft (`data/realview_wide/soft_room`), it loads its part into DJI's media
server, in memory only:

- the blurred ground of Home's buttons, laid into a copy of the cameras' picture that is shown in its place, so that both are always the same picture (`soft.c`, `ground.h`). Where that cannot be: a small picture of the cameras, which Home blurs itself. Or a soft picture of the whole room;
- DJI's small picture in the corner is clear while Home lies over the camera view (`display.c`).

It waits while an aircraft is linked or may be flying, a receiver runs or the camera view is open (`gate.h`); the log says for what.

Alpha. The mod loads code into a DJI process with `ptrace`, which the goggles' policy
allows only because tinkerglass sessions run SELinux permissive.

## How it works

```
Home's wish changes / UI starts      rvw.c (in dji_glasses) starts bin/realview_wide
bin/realview_wide (main.c)
  ├─ dji_media_server: inject realview_wide.so,
  │    rvw_display_arm(display.conf) display.c, soft.c
  └─ stays: goes in again when DJI restarts the media server, ends on SIGTERM
     or when the UI runs without the mod
```

- **Leaving everything else alone.** The drone's picture and other mods use the same display
  plane, and the drone's picture the same sink class. The hooks therefore act on one object only:
  a sink that took the video plane and has no render smoother, which is Real View's.
- **What an earlier version left.** Another version can be loaded without a restart of the goggles. A camera that still runs the wide
  mode is started anew (`main.c`, back_to_stock), and a crop on the video plane is taken off: when a sink takes the plane
  (`display.c`), and after a crash of DJI's media server (`plane.c`). The crop itself is still in `display.c`; nobody asks for one.
- **The swap (display.c).** The camera picture is scaled down by DJI's own scaler (GDC), whose
  output size is set when the view opens, and its plane goes above the one with the drone's
  picture. DJI's projector draws that picture small into an RGB frame; the swap copies it whole
  with the 2D engine instead, as the NV12 video it is. DJI's RGB is video range (16–235) shown as
  full range: black turns grey and white dull, which shows at full size. The display converts an
  NV12 plane correctly.
- **Waiting, not polling (main.c, display.c).** The program has one thread per init state property (`init.svc.dji_media_server`,
  `init.svc.dji_glasses`, from `contract.json`) asleep until init changes it. Timed wakes remain only while something is pending.
  The display half waits on `display.conf` with inotify. tgd stops the program at every session end, and a new UI starts a new instance.
- **Frame sizes (display.c).** Real View has 1920 × 1080 frames with PiP on, 1280 × 720 per eye
  with PiP off, and 640 × 360 when swapped.

Nothing is written outside the mod's run folder. A power cycle undoes everything; nothing here touches a partition.

## Files

| file | what |
|---|---|
| `rvw.c` | preload in `dji_glasses`: starts the program at UI start and when Home's wish changes |
| `display.c` | injected into `dji_media_server`: the Real View picture's position, the swap, DJI's small picture |
| `ground.h` | the blur of that ground, and where it is laid |
| `soft.c` | the same process: the room behind Home, softened by the 2D unit into pictures of our own, or only a small picture (`run/display/room_small`) for what lies behind the buttons of Home, which blurs it itself |
| `main.c` | the program: injection, watching, taking back what an earlier version left |
| `plane.c` | takes a crop off the video plane that a dead media server left |
| `inject.c` | minimal aarch64 ptrace injector: remote `dlopen` + one call. Stops the main thread only: DJI's video encoder breaks when its thread is stopped |
| `armed.h` | whether this version already works in this process: it is loaded once, settings go through `display.conf` |
| `contract.json` | the program's run-dir file names, the processes it watches, the tested build |

## Display regression test

On Linux, set `TINKERGLASS_DIR` to a Tinkerglass checkout, then run:

```sh
cc -Wall -Wextra -Werror -I"$TINKERGLASS_DIR/device/sdk" -I gen \
  test/display_gate.c soft.c -ldl -pthread -o /tmp/realview-display-gate
/tmp/realview-display-gate
cc -Wall -Wextra -Werror test/soft_test.c -pthread -o /tmp/realview-soft && /tmp/realview-soft
cc -Wall -Wextra -Werror -D_GNU_SOURCE -I"$TINKERGLASS_DIR/device/sdk" -I. -I gen test/stored_test.c -ldl -pthread -o /tmp/realview-stored
mkdir /tmp/realview-d && /tmp/realview-stored /tmp/realview-d
cc -Wall -Wextra -Werror -D_GNU_SOURCE -I"$TINKERGLASS_DIR/device/sdk" -I. -I gen -I test/host test/load_test.c -lpthread -o /tmp/realview-load
mkdir /tmp/realview-l && /tmp/realview-load /tmp/realview-l
sh test/inject_vm.sh <arm64 kernel image>   # the injector, in a virtual machine
```

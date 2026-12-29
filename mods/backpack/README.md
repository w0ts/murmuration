# ELRS Backpack

The program behind the service "ELRS Backpack" (`os/plugins/backpack`, which starts it with `backpack serve`). It is ELRS Backpack 0.3.3 by
[FLORIANSV35 and LeoArs06](https://github.com/FLORIANSV35/tinkerglass-mod-backpack) (LICENSE, NOTICE) with six changes:

1. Beside another Wi-Fi: a second interface has the radio's address, `wlan0` keeps its own.
2. A still head does not switch head tracking off.
3. Calls for Home: "drone on" from a radio's module bay (signed, checked by Home), "drone linked" from the radio's Backpack.
4. Nothing is loaded, unloaded or sent with a DJI drone connected, armed, lost or not known, and no start while a receiver runs or a drone is armed.
   A thread looks every 0.1 s and takes the sending interface away.
6. `serve`: runs in the foreground for the service, tells what it knows line by line (`src/tell.h`), and changes no channel itself.
   (5 is Network's side, in `os/plugins/network`.)

Not taken along: its menu entries, its card on the home screen, its start at power-on (`preload`), its settings page. The service has those.

**Never run on the goggles so far.** How it works with Network, and what to compare: `os/plugins/BACKPACK.md`.

Tests, on Linux: `gcc -I gen -I <tinkerglass>/device/sdk test/run_test.c -o run_test -lm -lpthread && ./run_test <empty folder>`; the same for
`radio_test`, `backpack_test`.

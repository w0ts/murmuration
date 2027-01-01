# Writing a plugin

A plugin is a Rust type with a few functions. The core calls them; the plugin calls the core back. Each plugin runs in a
process of its own: when it crashes or hangs, only it ends. The interface has the number 0 and may still change until our own three (`plugins/`) have
run on the goggles.

```rust
struct Hello;

impl Plugin for Hello {
    fn info() -> Info {
        Info::new("Hello", "Says hello").setting(Setting::text("who", "Name", "you"))
    }
    fn start(core: &mut Core) -> Result<Self> {
        let who = core.setting("who").to_string();
        core.status(Tone::Good, "Hello", &who);
        Ok(Hello)
    }
}
```

## What the core calls

| Function | When |
|---|---|
| `info` | when it is packed: name, help, what it needs and gives, settings. The core reads the result from a file, without running the plugin |
| `start` | switched on, and what it needs is there. An error ends it, and its text is shown to the user |
| `tick` | while it is on, every second (`Info::tick` for another time) |
| `setting` | the user changed one, or the plugin did with `change`; the new value is already in `core.setting` |
| `network` | the network came, changed or went, or the goggles got another name |
| `pressed` | a row of its page was pressed |
| `clear` | in a process of its own, after the plugin crashed, hung or was ended by force. Only with `.clears()`, see below |
| `stop` | switched off, or the core is gone: give everything back. 20 s at most (the video feed 30, for DJI's encoder), 4 s when the goggles go off |
| `end` | instead of `stop`, for a plugin that may not manage to give everything back: the user sees its error, and the state is `failed` |

Only `info` and `start` are required. None may block for long: work that waits goes into a thread.

## What it calls

`status` (tone, a word, a line), `page` (a note and rows), `setting` and `is_on`, `change` (its own settings, all of
these or none), `network`, `give_network` (only the plugin
that makes it), `folder` (its own, for the time it runs), `log`, `close` (done),
`rest` (nothing to do until it is pressed), `fail` (cannot go on, with the reason for the user).

## States

`off` → `waiting` (for what it needs) → `starting` → `on` → `stopping` → `off`, or `failed` with a reason. Nothing starts again by itself
after `failed`; the user switches it on again.

**At rest:** a plugin that only waits for a press of its page says `rest`. Its process ends with `stop`, it stays `on` with its last status and
page, and the next press starts it and is handed to it after `start`. Say it only when the status stays true without the plugin and nothing
it remembers is lost (PC display does not while a DJI aircraft is there or the user has answered for one). A port or a file that others look
for is gone too. One that gives the network, or comes before it, never rests.

**Network first:** with `.needs(Need::Network)` the core first switches on the plugin that gives the network, and `start` runs once
there is an address. When the network goes, the plugin stops; it waits and starts again if the network is coming back.
With `.uses_network()` it brings the network up, too, but neither waits for it nor ends with it: the web page, which also serves the USB cable.
It hears of the network coming and going by `network`.
**At power-on the network's own Auto-start decides alone:** nobody else brings it up then. What needs it is off, says "Wi-Fi off" and starts when
the user switches the network on (one that sends the screen does not). Switched off by hand it stays off until it is switched on or until the
next power-on: `.uses_network()` does not bring it back, what needs it does when it is switched on by hand. `core.is_network_off()` tells
those with `.uses_network()` that it is off, not only out of reach.

**What watches over the network** (the network filter) says `.guards_network()`. Whoever starts the network, and whenever, the core first starts
this one when the user wants it: it is on, or has Auto-start and was not switched off by hand since. The network waits until its `start` is done. One that
fails or does not come holds it up for a while only: the network then starts without it, the log says so, it is `failed`, and Home shows that at the
Wi-Fi icon. Each start of the network tries it once more.

**The goggles' name:** the user sets it once, as `name` of the Network plugin. Others read `core.network()`: `name` for lists (1 to 20 letters,
32 bytes at most, never empty), `host` for what they want to be called (at most 15 small letters, digits, hyphens), `names` for
each `<name>.local` that is theirs in the network now (`mia`, or `mia-2` when others have it already; a name in doubt is not among them),
`device` for `<device>.local`, which never changes. Show and accept only `names`, announce a service at `device`. When one changes, `network` is
called with the same address. The rules are in `tg_plugin::name`.

`goggles.local` is only the web page over the USB cable: there the goggles are a network adapter and say that name themselves
(`plugins/usbnet`), without any program on the computer. No goggles have it in a network: a user who types "Goggles" gets `goggles-<mark>.local`, as without a name.

**One for the names:** only the Network plugin answers to these names (`tg_nearby::hosts`), while there is a network. When `names`
change, no service has to start again. A plugin with a service announces that service (`tg_nearby::announce`) and says nothing about the host when it goes.

**Login:** one user name and password for everything that lets others in. The user sets them once, in Home's System page; the core keeps
them. With `.wants_login()` a plugin gets them from `core.login()`, and `setting` hears of a change (`login.user`, `login.password`): then it
ends open connections. `None` means that no password is set: let nobody in, and say `login::MISSING`. Never show or log the password.

**Card without need:** `.reads_card()` for a plugin that also runs without a card. When the card goes and the system ends the plugin
because it had a file open there, it starts again instead of `failed`.

**Card, USB, screen:** the core looks once a second, only for plugins that are on. What is missing is the plugin's status while it is
`waiting`, with what the user can do; it starts by itself when that is there, and goes back to `waiting` when it goes.

| Need | There when | Else it says |
|---|---|---|
| `Card` | the card is mounted | what Home says (`tg_sys::card`): "No SD card", "SD card in use by computer", "Mounting SD card", "SD card error", "SD card is FAT32", "SD card not available". One that the computer has ejected is asked for, once |
| `Usb` | a computer has set up the USB connection | "Connect the USB cable" |
| `Screen` | nobody has the screen, and no aircraft needs it | "Not now", with the reason. Only looked at before the start: then the plugin has the screen, and looks itself (`tg-screen`). When only the user can tell whether an aircraft is there, the plugin starts and has to ask on its own page (`Guard`, `Blocked`) before any picture |

What the core cannot tell counts as there.

**`Need::Screen` is no permission.** The plugin can be started while an aircraft may still be in the air. It must have a `Guard` of its own, ask
`may_start()` before it takes the screen, and `may_go_on()` as long as it has it. The core never answers for the user.

The system may end a program that has a file on the card open when the card goes: a plugin
with `Need::Card` that crashed less than 15 s before that waits for the card, instead of `failed`.

## Settings

`switch`, `choice`, `number`, `text`, `secret`, each with `.help(...)` and `.only_with(key, value)`. The core shows, checks and keeps them. A
secret never reaches the screen; never put one into a status, a log line or an error. The password of a name gets `.goes_with(key)`: when
the user empties the name, the core forgets the password too. For a list, as Network's known networks: a `choice` for which one is shown, and
the settings of each with `.only_with` that choice. Home needs nothing new for it.

A plugin that only works for others says `.follows(&["airdrop", ...])`: it has no switch, starts with the first of them and ends with the
last. When it crashed it is tried again after 10 s. `plugins/share` is one.

## When it goes wrong

- **Crash:** it is `failed`, "It crashed". Every program it started is ended, also those in the background.
- **Hang:** a function that does not come back for 10 s: ended in the same way, "It hung".
- **What stays in the system** after such an end (an address, a firewall rule, a file with a password): say `.clears()` in `info` and
  give it back in `clear`. The core runs that once, 5 s at most, when the plugin and its programs are gone, and before it starts again.
  When the core was ended too, the next core does it, unless the goggles were restarted since. When `clear` fails (it may have to refuse while an aircraft may be on), only the plugin's
  next start or the next core tries again: say in the error what stays until then. It has only the folder: find out there or in the
  system what is left, and be content with nothing.
- **`start` clears up first** all the same: an earlier run may have been ended at any point.
- **The core crashes:** the plugin sees that and stops. tinkerglass starts the core again after a second, see "Another start of the core".
- **Off is nothing:** no process, port, mount, rule, address or file that says it is on, however it went off. `plugins/pack/tests/off.sh`
  checks that for every service, in containers. A new service gets a line there.
- **Start at power-on:** once per power-on. If the goggles went off hard within a minute of the last one, nothing starts by itself
  this time, and the services say so.
- **Another start of the core in the same power-on** (a load, Restart screen, an update, plugins switched on or off): what was on comes back,
  also what waited or had failed, and nothing else. What the user switched off stays off. `data/core/now.json` has it, written at each change.
  After a crash of the core or of the screen program that happens once in a power-on, and only when the core had run for a minute. Else all
  that was on is `failed`, "Not started: crash", and one press starts it. The crash is counted before anything starts, so there is no loop.
  The log says at each start of the core what starts, what does not, and why.
- What it prints as an error goes into tinkerglass' log.

## Into a build

Add it to `plugins/pack/src/main.rs`, and its id to `package/build.sh`. That script builds for the goggles; `package/mod.json` says how tinkerglass packs it.
A plugin with a file of its own (a folder with `info.json` and `program`) works in the core, but our package does not carry one yet.

Try it without the goggles as `plugins/pack/tests/` does: a real core, and the plugin with made-up surroundings.

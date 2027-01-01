# The channel between Home and the core

Home shows, the core decides. Home connects to one unix socket, is sent everything there is to show, and sends what the
user wants. Version 1.

- **Socket:** `core/core.sock` in the run folder: `/data/tinkerglass/run/core/core.sock` on the goggles, `<root>/run/core/core.sock`
  in the simulator. Mode 0600, and the core only talks to its own user (root). Several programs may be connected at once.
- **No state in files:** a socket file costs one write per start, everything else is in memory. A closed connection says at once
  that the other side is gone, which a file cannot.

## The form

Lines of UTF-8 that end with `\n`, at most 4096 bytes, fields separated by one tab. No field has a tab or a line break in it (the
core turns them into spaces), except the last field of `set`, where a tab is part of the value. A field may be empty. **Skip lines
you do not know, and fields after the ones you know**: that is how the channel grows without a new version.

## Core to Home

First `tg-core<TAB>1`. With another number Home closes, and shows the services as "not available". Next, once,
`product<TAB>name<TAB>version`: what the whole is called and which version runs, for About. The version is empty in the simulator, and
an older core does not send the line. Then the state, and again whenever something
changed, **always whole** (at most 5 times a second, about 5 KB; at most 64 KB). Home builds a new copy and shows it at `end`.

| Line | Fields | |
|---|---|---|
| `state` | | a new state begins |
| `login` | `user` or `password`, value | the login of the whole device, before the services. Of the password only `set` or empty |
| `service` | id, name | the lines below belong to it, until the next `service` |
| `phase` | `off` `waiting` `starting` `on` `stopping` `failed` | `waiting`: for what it needs. `status` says for what and what the user can do; when it is empty, for the network. Switch shown as on: `waiting`, `starting`, `on` |
| `why` | text | only with `failed`: the reason, for the user |
| `status` | tone, text, detail | tone: `quiet` `good` `warning` `bad`. Text is short; both may be empty. With `off` the text says why one that the user has on does not run (`Wi-Fi off`); without a text it is off because the user wants it so |
| `power_on` | `0` `1` | starts at power-on |
| `follows` | | in place of `power_on`: it has no switch, and is on while a service is on that it works for |
| `setting` | key, kind, label | kind: `switch` `choice` `number` `text` `secret` |
| `value` | text | of the setting or row above. Switch: `on`, `off`. Secret: never the secret, only `set` or empty |
| `choice` | text | one line for each choice, in order |
| `range` | min, max, step | of a number |
| `only_with` | key, value | show the setting only while that one has this value; with several lines, all of them |
| `row` | id, label | a row of the service's own page, below its settings. Pressing it is a `press` |
| `note` | text | a text on that page |
| `help` | text | about the service, setting or row above it: what it does or costs. Home has it at the foot of the page |
| `says` | text | about the row above it: how it is now, or why it cannot be used. Home has it in the row |
| `end` | | the state is complete |

## Home to core

Each line begins with a number that Home chooses. The answer has the same one: `ok<TAB>number`, or `no<TAB>number<TAB>why` with a text for the user.
`ok` means accepted: what comes of it is in the next states.

| Request | Fields | |
|---|---|---|
| `on` `off` | id | switch it. Again `on` after `failed` tries again; `off` then ends that: it is `off`, and does not come back at the next start |
| `power_on` | id, `0` or `1` | start at power-on |
| `set` | id, key, value | checked and kept; a running service gets it at once. An empty secret deletes it. Emptying a name also deletes the secret that goes with it |
| `set` | `goggles`, `user` or `password`, value | the login of the whole device. Services that let others in with it start again, which ends open connections. Empty: `goggles`, and no password: then they let nobody in |
| `press` | id, row | a row was pressed |

## When a side is missing

- **No core** (`ENOENT`, `ECONNREFUSED`, or the connection closed): Home forgets its copy, shows the services as "not available", and
  tries again every second. Everything else in Home goes on. A request without an answer counts as not done; it is not repeated.
- **The core restarted:** what was on comes back, also after the first crash in a power-on. After another one it is `failed`, "Not started: crash", see "Another start of the core" in PLUGIN.md.
- **No Home:** the core does not care. Services go on.
- **Home does not read:** the core never waits. Only the newest state is kept for it; when nothing gets through for 5 s, it closes.
- Home connects and reads without waiting too (`O_NONBLOCK`), once per turn of its loop: a line may arrive in two parts.

## An example

`→` is Home, `←` is the core; `⇥` is one tab byte (0x09). Each line ends with 0x0a. Home connects:

    ← tg-core⇥1
    ← product⇥Goggles system⇥0.6.0-dev
    ← state
    ← service⇥network⇥Network
    ← help⇥Wi-Fi for sharing recordings and the screen
    ← phase⇥off
    ← status⇥quiet⇥⇥
    ← power_on⇥0
    ← setting⇥mode⇥choice⇥Mode
    ← help⇥Make a network, or join one.
    ← value⇥hotspot
    ← choice⇥hotspot
    ← choice⇥join
    ← setting⇥channel⇥number⇥2.4 GHz channel
    ← value⇥6
    ← range⇥1⇥13⇥1
    ← only_with⇥mode⇥hotspot
    ← only_with⇥hotspot_5g⇥off
    ← setting⇥psk⇥secret⇥Network password
    ← help⇥Empty for an open network.
    ← value⇥
    ← only_with⇥mode⇥join
    ← end
    → 1⇥set⇥network⇥channel⇥99
    ← no⇥1⇥This value is not possible
    → 2⇥on⇥network
    ← ok⇥2
    ← state
    ← service⇥network⇥Network
    ← phase⇥starting
      … the rest as above …
    ← end

The bytes of request 2: `32 09 6f 6e 09 6e 65 74 77 6f 72 6b 0a`. By hand, on the Mac or the goggles' shell: `nc -U core.sock`.

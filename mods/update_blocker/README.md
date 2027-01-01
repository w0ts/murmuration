# Update Blocker (`tfourj_update_blocker`)

> By [tfourj](https://github.com/tfourj/tinkerglass-mod-update-blocker), 0.2.1, changed for Murmuration. This text is the author's, changed
> to what is true here. What changed: `NOTICE`.

A plugin that stops DJI's updater, so no app can install firmware on the goggles. For the Goggles 3 (`01.00.1600`); the author
tested the original on it and on the Goggles N3 (`01.00.1500`).

## Use

**Block firmware updates** is on by default. The status changes to **Updates blocked** once the updater has been idle for 15 seconds
and checks no chip. A running update is never stopped.

To update the goggles, turn the setting off and restart them first. After an update, start them once without our session: DJI's updater
may still have to update other chips, and that was never seen in a log.

**Spoof reported firmware** is on by default and is shown only while **Block firmware updates** is on. Reconnect the app after changing it.

**Reported version** picks what apps see, and the status shows it:

| Choice | Goggles 3 |
|---|---|
| Stock (default, installed) | `01.00.1600` |
| Latest | `01.00.1700` |

With Stock, apps may offer an update, which is refused. With Latest they should not offer any.

## How it works

DJI Fly and DJI Assistant 2 send firmware to the service `dji_upgrade`. The plugin stops it by setting DJI's own property
`dji.upgrade_service` to `0`. No DJI file is changed.

- DJI starts the updater at every power-on, so updates are possible until the plugin has stopped it.
- Without tinkerglass running after a restart, updates are not blocked.
- While its status is idle, the updater checks the other chips about every 12 s. Only its log says so
  (`/blackbox/system/upgrade.log`, `src/chips.h`): the plugin waits until that is over. Without the log only the status counts.
- With **Spoof reported firmware** on, the plugin answers version requests in the updater's place and refuses everything else.
  With it off, apps may not be able to read the firmware version. The installed firmware is not changed.

### What the apps need

DJI Fly and Assistant only finish their check once the updater has registered with them. While it is stopped, the plugin
does what it would do:

| Step | Answer |
|---|---|
| Registration, every second | The plugin sends it to both apps |
| Release and module version | The reported ones |
| Signed firmware config | The one on the goggles |
| List of the installed modules | The one on the goggles, with the reported version in it |
| Start of an update | Refused |

Assistant checks DJI's signature on the config. With Latest the config is an edited one, as DJI's files are not part of this plugin.

## Test

```sh
sh test/run.sh
```

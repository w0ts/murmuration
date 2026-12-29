# Bench settings

The authors of fpvOS tested these on the bench and never in flight. In this fork they are off and not on the settings page. Without
`air_control=1` the air unit is told its power and low power only, and the link stays on the channel it was started on.

For a bench test: a file `bench` in the mod's data directory, one `key=value` a line. No file: as delivered. Under a home screen the channel is
the home screen's, with `air_control=1` too.

`bench-settings.json` has them as `mod.json` would: after a good test they go back from there onto the settings page. The tests read it.

| Key | Name | Values |
|---|---|---|
| `air_control` | VTX control | `0`, `1` |
| `max_bitrate` | Max bit rate | No limit, 6 Mbps, 8 Mbps, 10 Mbps, 12 Mbps, 15 Mbps, 18 Mbps, 20 Mbps, 22 Mbps, 25 Mbps, 30 Mbps, 35 Mbps, 40 Mbps |
| `strips` | Strips | Off, 2, 3, 4 |
| `refresh_sync` | Refresh sync | `0`, `1` |
| `video_strategy` | Video strategy | Race, Wing |
| `max_exposure` | Max exposure | No limit, 1 ms, 2 ms, 3 ms, 4 ms, 5 ms, 6 ms, 8 ms, 10 ms |
| `anti_flicker` | Anti-flicker | Off, 50 Hz, 60 Hz |
| `ev` | Exposure (EV) | -1.0, -0.7, -0.3, 0, +0.3, +0.7, +1.0 |
| `white_balance` | White balance | Auto, Temperature, Lock current |
| `wb_kelvin` | White balance temperature | a number |
| `saturation` | Saturation | Auto, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 |
| `contrast` | Contrast | Auto, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 |
| `sharpness` | Sharpness | Auto, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 |
| `noise_reduction` | Noise reduction (3D) | Off, Low, Medium, High, Auto |
| `rotate` | Rotate | Off, 180 degrees |
| `scene` | Scene | Race, Standard |
| `focus` | Focus mode | Auto, On, Off |

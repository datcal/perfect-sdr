# Themes

A theme changes how the whole app looks: colors, letters, corners, and how signals, meters and digits are drawn. It is one
small text file. These four come with the app; [`graphite.toml`](graphite.toml) is the default and explains every value.

## Make your own

1. In the app choose Receive > View > Theme > Open theme folder. On Linux that is `~/.config/perfect-sdr/themes`, on a
   Mac `~/Library/Application Support/perfect-sdr/themes`, on Windows `%APPDATA%\perfect-sdr\themes`. The first time you
   find `my-theme.toml` there, a copy of the default to play with.
2. Choose your theme in the same menu.
3. Change a value and save. The app follows within a second, and the radios keep playing.

A theme only has to say what is different. The rest comes from the theme in `extends`, and in the end from Graphite:

```toml
name = "Mine"
extends = "Graphite"

[radio]
colors = ["#6ff5dc", "#ffc884", "#a9b0ff", "#f09ad8"]

[style]
signal = "glow"
```

A theme with the name of a built-in one takes its place. It may extend the original of the same name.

## If something is wrong

A mistake costs only its own value: the app uses that of the parent and shows file, value and reason in the status bar. A
file that cannot be read at all leaves the last good version in place.

`python3 check_theme.py my-theme.toml` (Python 3.11 or newer) finds the same mistakes. It also warns if text is hard to
read, or if two radios look alike or like the red of transmitting. Keep `check_theme.py` beside the four themes of this
folder, because it compares yours with them.

## Drawing styles

Styles are part of the app, a theme picks them by name:

| Key | Choices |
|---|---|
| `signal` | `trace` a line, `glow` a shining line, `ridge` rows one behind the other, `bars`, `filled`, `colored` in the colors of the waterfall |
| `meter` | `bar`, `needle`, `segments`, `arc` |
| `digits` | `plain`, `tiles`, `seven_segment` |
| `buttons` | `flat`, `lamp` a small light in each button |
| `frame` | `none`, `wood` at both sides, `stripes` in the top bar |
| `texture` | `none`, `brushed` metal |

A new style is a new name in `apps/desktop/src/themes.rs` and a drawing function: signals in `scope.rs`, meters and digits
in `controls.rs`, the rest in `theme.rs`.

Fonts are named, not included. Any font installed on the computer works, and Roboto, Saira, Saira Condensed, Work Sans and
Bowlby One come with the app. Themes hold no code and load nothing from the internet.

`transmit` colors are only used for sending and should stay a clear red.

Good themes are welcome as a pull request. Put your name in `author` and choose a license that allows sharing.

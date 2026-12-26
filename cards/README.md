# QSL card designs

A design says what stands where on a QSL card. The app fills in the callsigns and the details of each contact, and the same
picture is on the screen, in the saved file and on the printed page. These five come with the app:
[Letterpress](letterpress.toml), [Great circle map](great-circle-map.toml), [Photo](photo.toml), [Morse](morse.toml) and
[Satellite](satellite.toml).

## Make your own

Choose Logbook > Card > Edit card, or Settings > Callsign and place > QSL card > Edit. Click something on the card to move it
or change it. The first change to one of the five makes a copy with its own name, and every change is saved by itself.

An own design is one text file, with its pictures inside, so you can give it to others. The files are in `cards` in the folder
for settings, on Linux `~/.config/perfect-sdr/cards`; on an iPad or iPhone in the Files app, under On My iPad, Perfect SDR,
Perfect SDR, Cards. Open folder in the editor leads there. A file you put there is in the list the next time the editor opens.

## The file

```toml
format = 1
name = "Mine"
background = "#ffffff"

[[part]]
kind = "text"
at = [700, 480]
text = "{my_callsign}"
size = 280
font = "Ultra"
color = "#c2301f"
align = "center"
fit = 1200
```

A card is 1400 wide and 900 high, ten for each millimetre of 140 by 90 mm, the usual size in Europe. Leave the outer 30 free
of text, because no cut is exact. What stands later in the file covers what stands before it.

| Value | Kinds | Meaning |
|---|---|---|
| `at` | all | Left upper corner. For a text, the line it stands on, at the side it keeps to |
| `size` | all | Width and height. For a text, the height of its letters |
| `needs` | all | The part is left out while this field is empty, for example `needs = "satellite"` |
| `text` | text | What it says. Fields stand in braces |
| `font` | text | Work Sans, Roboto, Saira, Saira Condensed, Old Standard TT, Ultra, Bebas Neue, Limelight, Special Elite or Bowlby One |
| `weight`, `italic` | text | 400, 500 or 700; true or false |
| `align` | text | `left`, `center` or `right` |
| `spacing` | text | More room between the letters, or less |
| `fit` | text | A longer text becomes smaller until it is no wider than this. Callsigns can be long |
| `outline` | text | Color of a shadow behind the letters |
| `color` | text, box | As `#rrggbb` |
| `line` | box | Only a frame, so thick |
| `opacity`, `fade` | box | 0 to 1; whether it fades away towards its lower edge |
| `data` | picture | A JPEG or PNG file in Base64. It fills its place, and what does not fit is cut off |
| `colors` | map, morse, earth | `map`: path, land, sea, lines. `morse`: code, letters. `earth`: what the satellite sees, land, stations, earth |

Fields: `their_callsign`, `their_name`, `their_locator`, `date`, `utc`, `band`, `frequency`, `mode`, `report`, `satellite`,
`distance`, `bearing`, `remark`, `my_callsign`, `my_name`, `my_place`, `my_locator`, `my_power`, `my_antenna`. A text whose fields
are all empty is left out. Of a list with commas, such as `{my_place}, {my_locator}`, only what is empty is left out.

## Pictures

`example-photo.jpg` shows antennas of the Deep Space Network, courtesy NASA/JPL-Caltech
([PIA26150](https://photojournal.jpl.nasa.gov/catalog/PIA26150)), cropped. JPL asks for the credit that stands on the card.

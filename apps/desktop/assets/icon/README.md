# Perfect SDR app icon

The words only: white on dark gray (#1e1e1e), letters from Roboto (outlines, no font needed at run time).

- `perfect-sdr.svg`: main icon. `perfect-sdr-small.svg`: only "SDR", used below 48 px where "Perfect" cannot be read.
- `linux/`: PNG 16 to 1024 for `hicolor/<size>x<size>/apps/perfect-sdr.png`. `hicolor/scalable` takes `perfect-sdr.svg`.
- `windows/perfect-sdr.ico`: 16 to 256. `macos/perfect-sdr.icns`: with the margin Mac icons have.
- `build_icons.py` makes all files again. It needs `500.ttf` and `800.ttf` (static Roboto, Google Fonts) beside it.

- [`apps/ios/Assets.xcassets`](../../../ios/Assets.xcassets): iPhone and iPad. A full square, because the system rounds
  the corners, once each for the normal, dark and tinted home screen. `build_icons.py` writes it to `out/ios`.

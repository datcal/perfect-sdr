# App Store pictures

- [`build.js`](build.js) puts pictures of the app into a frame with a title, in the sizes Apple asks for. Its first lines say how to start it.
- [`shots.json`](shots.json) has the titles, the order, the colors and the sizes.
- [`sstv_radio.py`](sstv_radio.py) is a made-up network radio that sends the test card [`card.png`](card.png) as SSTV, so that the
  picture on the SSTV screen is really decoded by the app.

Take the pictures in the simulator of an iPhone Pro Max and of a 13-inch iPad, with `xcrun simctl io booted screenshot`.
Use only the sample radios and a made-up callsign and place.

To send them, prepare a version first, then give [`app_store.py`](app_store.py) the folder that `build.js` has made:
`apps/ios/store/app_store.py pictures FOLDER`. A picture that is already there is not sent again.

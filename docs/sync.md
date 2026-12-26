# Sync between devices

The app can bring the logbook, the memories and some settings of all your devices to the same state. Choose the way in
Settings > Sync. The button at the top right shows when the last sync was, and a click on it syncs at once. Every device
keeps a full copy, works without a connection and catches up later.

| Keep data in | What it needs | Where it works |
|---|---|---|
| iCloud Drive | iCloud Drive on this computer, on Windows with Apple's program | macOS, Windows |
| A folder | A drive in your network, or any program that copies a folder to your devices, such as Dropbox, Syncthing or OneDrive | Everywhere |
| My server | A WebDAV address, for example of Nextcloud or a NAS | Everywhere |
| Google Drive | A Google account, and a build of the app that is registered at Google (see below) | Everywhere |

Apple has no iCloud Drive for Linux. If one of your devices runs Linux, choose another way for all of them.

## What is copied

- **Sync logbook:** all contacts.
- **Sync settings:** the memories, your callsigns with their places and which one is in use, what else QSL cards say about you, your own card designs with
  their pictures, themes and the look of the signals, choices for satellites and propagation, and the addresses of radios on the network. Another device offers those radios in its list, but does not
  connect them by itself.

Not copied: what belongs to one computer (sound devices, folders, windows, sticks on USB), what is used while listening
(filters, steps, gain), the microphone, recordings, pictures, and files of your own themes.

A card design is sent once you close the editor. If two devices have changed the same one before they knew of each other, both
versions stay, and one of them gets a number behind its name. To delete a design everywhere, delete it in the editor: a file
that is only taken out of the folder comes back. Versions of the app without shared designs leave them alone.

When you switch it on, what the other devices already share counts more than the settings of the new one. If two devices
change the same contact or setting, the later change counts. So keep the clocks right.

## How it works

Each device only adds lines to its own files, as [storage.md](storage.md) describes. Sync copies the lines that are missing
on either side and never removes one. A new contact is sent within seconds. News from other devices is looked for every
15 seconds in a folder and every 60 seconds on a server or in Google Drive. After errors the breaks grow, for a folder to one
minute and otherwise to 15 minutes.

In a folder there is also `files.txt` with the names of all files. An iPad shows the folders of some network drives as empty,
but opens every file whose name it knows. It finds the data of the other devices as soon as one of them has written this list,
which version 0.12.0 and older do not do. If it knows one file of a device, it also looks for the others of that device.

An iPad or iPhone also goes on with the old content of a file on such a drive that another device has changed. It then makes
the folder `copies`. While that folder is there, every computer with a version from after 0.16.1 keeps the latest state of
each file in it a second time, under a name that contains the length, and the iPad reads that one. So at least one computer
with such a version has to sync with the folder. If you no longer use an iPad or iPhone, you can delete `copies`.

A network folder that you open in the file manager of KDE gets a new path after every sign-in. The app asks KDE for it again,
so it does not have to be chosen again.

The files are not encrypted by the app. Whoever runs the service can read them, as with your other files there.

The password for the server and the access to Google are in `accounts.json` beside `desktop.conf`. On Linux and macOS only
your user may read it. They are not copied to other devices and are not told to programs that use MCP. The app refuses
to send a password over `http://`, except inside a private network.

## Google Drive in your own build

The app uses only the scope `drive.appdata`: a hidden folder of its own in your Drive. It cannot see anything else there.
To see how much it takes or to delete it, open the settings of Google Drive and choose Manage apps.

Google wants to know which app is asking, so the one who builds it has to register it once, which costs nothing:

1. In the [Google Cloud console](https://console.cloud.google.com/) make a project and enable the Google Drive API.
2. Under Google Auth Platform fill in Branding, choose External as Audience, and add the scope
   `https://www.googleapis.com/auth/drive.appdata` under Data Access.
3. Under Audience choose Publish app. As long as the state is Testing, Google ends every sign-in after 7 days.
4. Under Clients make a client of the type Desktop app.
5. Build with its two values in the environment: `PERFECT_SDR_GOOGLE_ID` and `PERFECT_SDR_GOOGLE_SECRET`. To try them with a
   finished build, set them when you start the app.

For the downloads on GitHub, the same names are read from the secrets of the repository. Google itself says that the secret
of a desktop app is not a secret, because everybody can read it in the program. It is not in the source code only so that
other builds do not use this registration by accident.

// SPDX-License-Identifier: MPL-2.0

//! The texts of the info buttons.

/// Title and explanation of every info button.
const TEXTS: &[(&str, &str)] = &[
    (
        "Propagation tab",
        "Whether shortwave is worth listening to right now, or whether the radio is to blame for the silence.",
    ),
    (
        "Web pages tab",
        "Opens pages about shortwave conditions in the browser.",
    ),
    ("Conditions", "Sun, magnetic field and forecasts."),
    (
        "Who is heard",
        "Radios on the internet to compare with, and maps of who hears whom.",
    ),
    ("Read", "Explanations of how shortwave travels."),
    (
        "Map band",
        "The band whose connections the map shows. Pressing a band in the table chooses it too.",
    ),
    (
        "Heard paths",
        "Lines to the places that heard stations around you, or were heard there, in the last hour. Brighter is more reports.",
    ),
    (
        "Beacons",
        "Eighteen stations around the world that take turns on five frequencies, ten seconds each. They send their callsign and four dashes with 100, 10, 1 and 0.1 watts: the more dashes you hear, the better.",
    ),
    ("Data", "Where the values come from."),
    (
        "Transceiver",
        "What the radio is tuned to, its mode and its signal meter.",
    ),
    ("Connection", "Connects your radio, and how that is done."),
    (
        "Connect transceiver",
        "Connects the radio that is set up in the settings, also after the next start. Press again to disconnect.",
    ),
    (
        "Transceiver settings",
        "How the radio is connected and at which address it is.",
    ),
    (
        "Transceiver connection",
        "Hamlib is a free program that knows several hundred radios; its part rigctld has to run. Icom network is for Icom radios with a network port and needs no other program.",
    ),
    (
        "Transceiver address",
        "For Hamlib the computer on which rigctld runs, with its port if it is not 4532. Empty is this computer. For an Icom the address that its network menu shows.",
    ),
    (
        "Transceiver user",
        "The name of the user that is set up in the network menu of the radio.",
    ),
    (
        "Transceiver password",
        "The password of that user. It is kept on this computer only, in a file that only you can read.",
    ),
    (
        "Follow transceiver",
        "Keeps your radio and the selected receiver on the same frequency and mode. Receiver follows: turn the knob of the radio and the app goes along. Transceiver follows: a click in the spectrum tunes the radio. Both ways does both.",
    ),
    ("Once", "Copies frequency and mode a single time."),
    (
        "Take over",
        "Tunes the selected receiver to the frequency and mode of your radio.",
    ),
    (
        "Send to radio",
        "Tunes your radio to the frequency and mode of the selected receiver.",
    ),
    (
        "Refresh",
        "Loads what can be newer by now from NOAA and wspr.live.",
    ),
    (
        "Propagation data",
        "By itself loads every half hour while the Propagation screen is open. By hand only loads with Refresh.",
    ),
    (
        "Bands",
        "How open each band is around you, from the reports of automatic WSPR stations in the last hour. It counts how many parts of the world are reached; far ones count more. WSPR gets through when voices do not.",
    ),
    (
        "Shortwave broadcast",
        "The bands of radio stations. Their state is that of the closest amateur band, because nobody measures them.",
    ),
    (
        "Magnetic field",
        "The Kp index: up to 2 is quiet, from 5 on a storm weakens shortwave, most of all in the north and south.",
    ),
    (
        "Satellites tab",
        "Follow a satellite pass, decode its pictures and record it.",
    ),
    (
        "Logbook tab",
        "Your contacts, your QSL cards and where they are kept.",
    ),
    (
        "QSL cards tab",
        "Cards that confirm your contacts: choose a design or make your own, print or save the cards, and note which are sent.",
    ),
    (
        "In its own window",
        "Press a part to take it out of this window, and again to put it back. Closing its window puts it back too.",
    ),
    ("All windows", "Puts every part back in its screen."),
    (
        "This window, F11",
        "Lets the window fill the whole screen. F11 or Escape goes back.",
    ),
    (
        "Stop all",
        "Stops every connected radio at once. Receivers and settings are kept.",
    ),
    (
        "Start all",
        "Starts every connected radio again with the same settings.",
    ),
    (
        "Radios",
        "Connect or disconnect radios. Every connected radio gets its own spectrum and its own color.",
    ),
    (
        "New RX",
        "Adds another receiver on the current radio. Several receivers can listen inside the same spectrum at once.",
    ),
    (
        "Receiver",
        "A receiver picks one signal out of a radio's spectrum and turns it into sound.",
    ),
    (
        "Mode",
        "How the signal is turned into sound. NFM: ham and satellite voice. WFM: broadcast radio. AM: aircraft and broadcast. USB and LSB: voice on narrow bands. CW: Morse code.",
    ),
    (
        "Step, kHz",
        "How far the frequency moves per step. 12.5 suits most FM channels. 0.1 and 1 suit SSB and Morse.",
    ),
    (
        "Layout",
        "How the radios share the screen. One shows only the radio of the selected receiver.",
    ),
    (
        "Panels",
        "Opens a panel on the right. Press the button again to close it.",
    ),
    (
        "Inspect",
        "Tools to find out more about something you see in the waterfall.",
    ),
    (
        "Measure",
        "Drag a box around a signal, in the spectrum or in the waterfall, to read its width, strength and duration. Drag an edge to correct it. A click still tunes. Escape takes the box away.",
    ),
    (
        "Identify",
        "Listens for three seconds and guesses what kind of signal is in the box, or without a box, what the selected receiver is tuned to. The right mouse button asks about any signal. It listens to the present, not to the past. Only the kind is found out, not what it says.",
    ),
    (
        "Record",
        "Saves what you receive. Audio saves the sound. Spectrum saves the raw signal, so you can tune and decode it later.",
    ),
    (
        "Memories",
        "Your saved frequencies. Select one to tune to it.",
    ),
    (
        "Satellites",
        "Upcoming passes, where the satellite is now, and its frequencies.",
    ),
    (
        "SSTV",
        "Turns slow scan TV tones into pictures, line by line.",
    ),
    (
        "Logbook",
        "Your list of contacts, filled in from the radio when you log one.",
    ),
    ("Transmit", "Power, microphone and the transmit button."),
    ("QSL cards", "Makes a card that confirms a contact."),
    (
        "Audio",
        "Records the sound of the selected receiver's radio, at full volume even if it is muted.",
    ),
    (
        "Spectrum",
        "Settings for the line graph above the waterfall.",
    ),
    (
        "Rewind",
        "Listen once more to what the radio has just received. The whole band is kept, so you can also tune to a signal you missed. The waterfall moves along; drag the seconds beside it to go further back.",
    ),
    (
        "Rewind 10 s",
        "Goes back ten seconds, as the left arrow key does.",
    ),
    (
        "Ahead 10 s",
        "Goes ten seconds closer to the present, as the right arrow key does.",
    ),
    ("Live", "Back to what is received right now."),
    (
        "Begin recordings earlier",
        "Recordings contain what was received so long before you pressed the button. While you listen to the past, they begin at what you hear instead.",
    ),
    (
        "Keep for rewinding",
        "How much of the past stays in memory, for each radio. A minute of the widest band takes about 290 MB.",
    ),
    (
        "Record spectrum",
        "Records the raw signal of the radio, as a WAV file with I and Q, so you can tune and decode it later. This takes about 10 MB per second at 2.4 MHz.",
    ),
    (
        "Controls",
        "Shows or hides the receiver controls on the left.",
    ),
    (
        "Log part",
        "Shows or hides the log beside the waterfall, to write a contact down while you talk.",
    ),
    (
        "Transmit part",
        "Shows or hides the transmitter beside the waterfall. It makes test recordings, nothing goes on the air.",
    ),
    (
        "Send on",
        "Where you send: on the frequency you hear, where a repeater listens, or on a frequency you type.",
    ),
    (
        "Repeater shift",
        "How far from the frequency you hear the repeater listens, in MHz. Empty means what is usual: \u{2212}0.6 on 2 m and \u{2212}7.6 on 70 cm. Some repeaters differ.",
    ),
    ("Send frequency", "The frequency you send on, in MHz."),
    ("Receivers", "Shows or hides the table with all receivers."),
    (
        "Show",
        "Parts of the window you can hide to give the spectrum more room.",
    ),
    (
        "Waterfall colors",
        "The colors used for weak to strong signals. Black is always the noise floor; the brightest color follows the strongest signals.",
    ),
    (
        "Track",
        "Follows the selected satellite and corrects the frequency while it moves.",
    ),
    ("Decode", "Tools that turn signals into pictures or text."),
    ("Contacts", "Your logbook and the cards made from it."),
    (
        "Keep in sync",
        "Where your logbook and settings are kept, and whether other devices share them.",
    ),
    ("Sync", "Choose where your logbook and settings are kept."),
    (
        "Frequency",
        "The frequency of the selected receiver in Hz. Scroll over a digit, or click its upper or lower half, to change only that digit.",
    ),
    (
        "Signal level",
        "Strength of the selected signal. S9 is a strong signal. SNR is how far it stands above the noise. The white mark is the recent peak.",
    ),
    (
        "Filter",
        "The part of the spectrum you hear. Too narrow cuts the voice, too wide lets in noise and neighbors. You can also drag the filter edges in the spectrum.",
    ),
    (
        "Volume",
        "Loudness of this receiver only. Each receiver has its own volume.",
    ),
    (
        "Squelch",
        "Keeps the receiver silent until a signal is stronger than this level. Turn it to zero to hear everything.",
    ),
    (
        "RF gain",
        "Amplification inside the radio. Raise it until weak signals appear. If false signals show up everywhere, it is too high. Below 24 MHz an RTL-SDR has no such amplifier: zero lets its chip lift weak signals, anything else leaves them as they are.",
    ),
    (
        "AGC",
        "How quickly weak signals get louder after a strong one, for AM, USB, LSB and CW. Fast suits Morse, slow suits voice. Off keeps a fixed gain, except for signals that would be too loud. FM is always equally loud.",
    ),
    (
        "Reduction",
        "Removes steady hiss from the sound. High values can make voices sound hollow.",
    ),
    (
        "Blanker",
        "Removes short clicks, such as from engines or electric fences. Too high, it also damages strong signals.",
    ),
    (
        "Notch",
        "Removes whistles. With the slider on the left it finds steady ones by itself, except in CW. Otherwise it removes the tone you choose.",
    ),
    (
        "Floor",
        "Signals weaker than this level are drawn black. Raise it for a cleaner picture, lower it to find weak signals.",
    ),
    (
        "Contrast",
        "The distance between the darkest and the brightest color. A smaller number makes weak signals stand out.",
    ),
    (
        "Spectrum window",
        "Minus and plus change how much of the band you see. Stop pauses only this radio. Maximize shows only this radio. The cross disconnects it. Click in the spectrum to tune.",
    ),
    (
        "Spectrum menu",
        "Actions for the exact frequency you pointed at.",
    ),
    (
        "Receivers table",
        "All receivers of all radios. The color shows the radio. Select a row to control that receiver.",
    ),
    (
        "Out",
        "Which ear plays the radio: left, right or both. Useful for listening to two radios at once. All receivers of one radio share it, because only one of them is heard.",
    ),
    (
        "Mute",
        "Silences one receiver without stopping it. The cross closes the receiver.",
    ),
    (
        "Sky plot",
        "The sky seen from your station. The middle is straight up, the edge is the horizon. The line is the path of the pass, the dot is the satellite now.",
    ),
    (
        "Tune to downlink",
        "Tunes the selected receiver to the frequency the satellite sends on.",
    ),
    (
        "Tracking",
        "Corrects the frequency during the pass. A moving satellite sounds a little too high while it approaches and too low once it has passed.",
    ),
    ("Passes", "Coming passes over your station."),
    (
        "SSTV picture",
        "The picture appears line by line while it is received, a full PD120 picture takes about two minutes. Slant is corrected by itself. Every picture is saved when it ends, also while another screen is open.",
    ),
    (
        "Picture mode",
        "Auto recognizes the picture type by itself, most of the time even if the start was missed. For a weak signal whose start was missed, choose the type by hand.",
    ),
    (
        "Saved pictures",
        "The newest pictures. Click one to see it large, and once more to go back. Browse opens the folder with all of them.",
    ),
    (
        "New contact",
        "Type the callsign and press Enter. Date, time, frequency and mode are filled in for you. Through a satellite, the frequency is the one you heard.",
    ),
    (
        "Quick entry",
        "Type a callsign and press Enter, the contact is saved with the time you began to type. After the callsign you can write the report you sent, the one you received, the name and the grid. Anything after the name is the comment. Put commas between several callsigns. Tab completes a callsign you know, the up arrow brings the last contact back to correct it.",
    ),
    (
        "Quick frequency",
        "The frequency of the radio you talk with. It stays until you change it. The list also has the frequency of the receiver, those you used before and the saved ones.",
    ),
    (
        "Contact list",
        "Your contacts, newest first, as they are saved on this computer. The last column shows the state of the QSL card.",
    ),
    (
        "ADIF",
        "The common file format for logbooks. Use it to move contacts to or from other programs.",
    ),
    (
        "Card design",
        "How your QSL cards look. Callsigns and the details of the contact are filled in for you. Edit opens the editor, where you can change everything.",
    ),
    (
        "Card editor",
        "Here you make the card your own. A design that comes with the app never changes: the first change makes a copy with its own name, which is saved by itself.",
    ),
    (
        "Card designs",
        "Click a design to use it for your cards. Own designs are files in one folder. Put a file from a friend there and it is in this list the next time you open the editor.",
    ),
    (
        "Card parts",
        "Puts something new in the middle of the card. Then drag it where you want it.",
    ),
    (
        "Card fields",
        "These are filled in from the logbook for each contact. In a text they stand in braces, such as {date}. A text whose fields are all empty is left out.",
    ),
    (
        "Card about you",
        "What the card says about you, beside your callsign and grid locator from the settings. It is the same in all designs. Place, power and antenna belong to the callsign in use.",
    ),
    (
        "Card list",
        "Everything on the card, the front at the top. Click something here if it is hard to hit on the card.",
    ),
    ("Card order", "What is in front covers what is behind it."),
    (
        "Card font",
        "The app brings these fonts along, so the card looks the same on every device.",
    ),
    (
        "Name of the card design",
        "What this design is called. Its file has the same name. Press Enter when you are done.",
    ),
    (
        "Text on the card",
        "What this text says. Words in braces, such as {date}, are filled in for each contact.",
    ),
    (
        "Color on the card",
        "The colors that are on the card come first. For any other, type its number, such as #c2301f.",
    ),
    (
        "Operator name",
        "Your name, as other operators should read it on the card.",
    ),
    (
        "City and country",
        "Where your station is, in words, for example Istanbul, Turkey.",
    ),
    (
        "Power on cards",
        "The power you usually send with. The Letterpress card shows it; without it, there is a line to write on.",
    ),
    (
        "Antenna on cards",
        "The antenna you usually use. The Letterpress card shows it; without it, there is a line to write on.",
    ),
    (
        "Card details",
        "What is printed on the card. It comes from the logbook entry.",
    ),
    (
        "Card actions",
        "Saves the card in the folder Perfect SDR in your pictures, or marks it as sent so the logbook stays correct.",
    ),
    ("Memory groups", "Shows only one kind of saved frequency."),
    (
        "Memory list",
        "Select a row to tune to it. The mode is set as well.",
    ),
    (
        "Selected memory",
        "The memory you clicked last. Type another name and press Enter, or delete it.",
    ),
    (
        "Save current frequency",
        "Stores the frequency and mode of the selected receiver, in the group that is shown.",
    ),
    (
        "Settings",
        "Settings for the whole program. They apply to all radios.",
    ),
    (
        "Callsign",
        "Your ham radio callsign. It is used in the logbook and on QSL cards.",
    ),
    (
        "My callsigns",
        "If you have several callsigns, add them all here. Each keeps its own place, power and antenna. Click the one you use now: new contacts, satellites and distances follow it. Contacts you made before keep the callsign they were made with, also on their QSL cards.",
    ),
    (
        "New callsign",
        "Type it and press Enter. It begins with the place of the one before.",
    ),
    (
        "Logged as",
        "Shows only contacts you made with one of your callsigns. Export writes only these as well, because most online logbooks want a file for each callsign.",
    ),
    (
        "Callsign of the contact",
        "Which of your callsigns you used in this contact. If you choose another one, its place comes along.",
    ),
    (
        "Grid locator",
        "Your position as a short code, such as JO40 or, more exactly, JO40ab. Satellite passes are calculated for this place. It stays on this computer.",
    ),
    (
        "Height, m",
        "Height of your station above sea level. It makes satellite passes a little more exact.",
    ),
    (
        "Speaker",
        "Where the sound of all radios is played. System default goes along when you choose another one on your desktop. If the chosen one is unplugged, the system default plays until it is back.",
    ),
    (
        "Sound output",
        "Where the sound goes right now. Test plays a note on the left and then a higher one on the right.",
    ),
    (
        "Output level",
        "How loud the left and the right side are. If a bar turns red, the sound is too loud and distorted: lower a volume.",
    ),
    (
        "Main volume",
        "The volume of everything the app plays. The volumes of the receivers stay as they are to each other.",
    ),
    (
        "Low cut",
        "Takes away deep tones below this frequency, such as hum. 300 Hz suits voices, Off suits music.",
    ),
    (
        "High cut",
        "Takes away high tones above this frequency, such as hiss. 3 kHz suits voices, Off suits music.",
    ),
    (
        "Same in both ears",
        "Plays everything on both sides, also radios that are set to the left or to the right. For listening with one ear.",
    ),
    (
        "Swap left and right",
        "For headphones worn the other way round or speakers that are connected the wrong way.",
    ),
    (
        "Gaps in the sound",
        "How often the sound of a radio broke off since the start, because the network or the computer was too slow. If it goes up while you listen, choose a longer delay. Stopping a radio counts too.",
    ),
    (
        "Delay",
        "How much sound is kept in reserve. Low is heard 0.1 seconds later, Normal 0.3 and Safe 0.6. A longer reserve bridges a slow network or computer.",
    ),
    (
        "All columns",
        "Also lists frequency, reports, grid and distance of each contact. Without it they are beside the list once a \
         contact is chosen.",
    ),
    (
        "Peak hold",
        "Draws a gray line at the strongest recent level, so short signals are not missed.",
    ),
    (
        "Signal names",
        "Writes the names of known signals above their peaks.",
    ),
    (
        "Reconnect by itself",
        "If a network or USB radio drops out, the program keeps trying to reach it. When off, the radio stays stopped until you start it again.",
    ),
    (
        "Start with the program",
        "Connects the radios that were connected when the program was closed, with the same receivers. When off, the program opens without a radio.",
    ),
    (
        "Correction",
        "How much too fast the clock of a radio runs, in millionths (ppm), as other programs count it too. If signals appear below their real frequency, it needs to be higher. Each radio has its own.",
    ),
    (
        "Known frequency, MHz",
        "The real frequency of the signal the selected receiver is tuned to.",
    ),
    (
        "Orbit data",
        "How often the orbits are loaded from the internet (celestrak.org, or db.satnogs.org when that does not answer). They are kept for the time without a connection, but data older than two weeks makes pass times wrong.",
    ),
    (
        "Lowest pass",
        "Hides passes that stay below this height. Low passes are often blocked by houses and hills.",
    ),
    (
        "Remind me before a pass",
        "Tells you before the satellite you follow rises, and before every pass that will be recorded. Shown in the app and as a notification of your desktop.",
    ),
    (
        "Folder",
        "Where recordings are saved: a folder in your music folder, or a full path.",
    ),
    (
        "Audio format",
        "WAV is the simplest. FLAC is smaller with the same quality.",
    ),
    (
        "Record every pass",
        "Records every pass that gets as high as Lowest pass says. The ticks in the list of passes then leave out single ones. Weather satellites are only recorded as spectrum, because their pictures are too wide for the sound.",
    ),
    (
        "Record passes as",
        "Sound is small. Spectrum is everything the radio receives, so you can tune to all signals of the satellite later, but takes about 10 MB per second. Weather satellites are always recorded as spectrum.",
    ),
    (
        "Keep data in",
        "This device keeps everything here. The others bring your devices together through a folder they share, a server you run, or your own Google Drive. Every device keeps a full copy and works without internet.",
    ),
    (
        "Sync folder",
        "A folder that a program such as Dropbox or Syncthing copies to your devices. The app makes a folder Perfect SDR in it.",
    ),
    ("Find the folder", "Opens a window to choose the folder."),
    (
        "Server address",
        "The WebDAV address of a folder on your server. In Nextcloud it is in the settings of Files. The app makes a folder perfect-sdr in it.",
    ),
    ("Server user", "Your name on the server."),
    (
        "Server password",
        "Kept on this computer in a file that only you can read. For Nextcloud make an app password in its security settings.",
    ),
    (
        "Google account",
        "Signs in with your browser. The app never sees your Google password, and it can only see its own files.",
    ),
    (
        "Sync state",
        "Whether everything has been copied. It happens by itself about once a minute.",
    ),
    ("Sync logbook", "Shares your contacts between your devices."),
    (
        "Sync settings",
        "Shares memories, network radios, your station, your own card designs and the look of the app. What belongs to one computer, such as its speaker, and everything about transmitting stays here.",
    ),
    ("Shortcuts", "Keys that work anywhere in the main window."),
    (
        "Listen tab",
        "Daily listening: all connected radios, their receivers and controls.",
    ),
    ("SSTV tab", "Receives slow scan TV pictures and keeps them."),
    ("Pass", "Tools for the selected pass."),
    (
        "Record pass",
        "Ticked passes are recorded by themselves, from rise to set, also after a restart of the app. The receiver of this screen is tuned to the satellite and goes back afterwards. If two satellites are up, the first one is recorded.",
    ),
    (
        "Satellites shown",
        "Shows all satellites, only amateur radio satellites, or only weather satellites.",
    ),
    ("Update", "Loads fresh satellite orbits from the internet."),
    (
        "Map",
        "Where the satellite is now. The circle is the area that can hear it. The solid line is the next orbit, the dashed line is where it came from. The cross is your station, the dark part is night.",
    ),
    (
        "Pass timeline",
        "Each hill is one pass. A higher hill means a higher and better pass. Click a hill to select it.",
    ),
    (
        "Frequencies",
        "What this satellite sends and receives on. Select a row to tune to it.",
    ),
    (
        "Import",
        "Reads contacts from an ADIF file, the common format for logbooks. Contacts you already have are left out.",
    ),
    (
        "Export",
        "Writes your contacts to an ADIF file, the common format for logbooks.",
    ),
    ("Band", "Shows only contacts on one band."),
    ("Contact mode", "Shows only contacts made in one mode."),
    (
        "Card state",
        "Shows only contacts whose QSL card is in this state.",
    ),
    (
        "Contact map",
        "Where your contacts were, by their grid locator. The bright line is the selected contact.",
    ),
    (
        "Selected contact",
        "The contact you selected in the list, with its QSL card.",
    ),
    (
        "Tune up or down",
        "Moves the selected receiver by one step.",
    ),
    ("Next receiver", "Selects the next receiver in the table."),
    (
        "Start or stop",
        "Starts or stops the radio of the selected receiver.",
    ),
    (
        "Log contact",
        "Writes a contact down, with time, frequency and mode filled in.",
    ),
    (
        "Search",
        "Finds every function, setting, band and memory by its name and runs it. Type a frequency in MHz to tune to it, or a value behind the name of a slider, such as volume 40.",
    ),
    (
        "Control through MCP",
        "Claude and other assistants can then see and use everything in this app. Only programs on this computer can connect.",
    ),
    (
        "Address for MCP",
        "Enter this in the assistant. In Claude Code: claude mcp add --transport http perfect-sdr and then the address.",
    ),
    (
        "Errors",
        "Opens the file with everything that went wrong, also before the last start. On an iPad it is in the Files app, under On My iPad, Perfect SDR, Perfect SDR. It is useful when you report a problem.",
    ),
    (
        "Send error reports",
        "Sends errors and crashes to the developer, through the service Sentry, so that they can be fixed. A report has the error, the version and the system, but not who or where you are. Off by default. Those that were kept until now are sent too; Show reports has all of them.",
    ),
    (
        "Reports",
        "How many errors were kept or sent. Show reports opens them with every word that is in them, and can delete them. Without a connection they wait, also until the next start.",
    ),
    (
        "Version",
        "Which version of the app this is. A plus sign and letters behind it mean that it was built from the source code between two releases.",
    ),
    (
        "Update",
        "Loads the newest version from GitHub and puts it in the place of this one. The old one is removed, and your settings, contacts and memories stay. The new version runs after a restart.",
    ),
    (
        "Look for new versions",
        "Asks GitHub shortly after the start and every six hours whether there is a newer version, and shows a button at the top if there is one. Nothing is installed by itself.",
    ),
    ("System", "The system and the processor this build is for."),
    (
        "License",
        "The app is free. Everybody may use, change and share it under this license.",
    ),
    (
        "Privacy policy",
        "Opens the page in the browser that says what the app stores, what it loads from the internet and what never leaves this device.",
    ),
    (
        "Source code",
        "Opens the page of the project in the browser.",
    ),
    (
        "Report a problem",
        "Opens a form on GitHub in the browser. It asks for the version shown here.",
    ),
    (
        "Show info buttons",
        "Puts a small i next to every menu and setting. Press it to read what it does. Turn this off once you know your way around.",
    ),
    ("Radio", "Connects, starts and sets up your radios."),
    (
        "Bandwidth",
        "How much of the band the radio receives at once. More shows more neighbors, but needs a faster network. Automatic takes as much as the network carries.",
    ),
    (
        "Calibrate",
        "Measures the signal of the selected receiver, compares it with the known frequency and corrects the radio.",
    ),
    ("Previous", "Goes back to the frequency you had before."),
    ("History", "The last frequencies you tuned to."),
    (
        "Frequency lock",
        "Protects the frequency, so a stray click does not change it.",
    ),
    ("Lock", "Protects settings against stray clicks."),
    (
        "Center",
        "Keeps the spectrum where it is when you move along the band.",
    ),
    (
        "Screenshot",
        "Saves a picture of this window in the folder Perfect SDR in your pictures.",
    ),
    ("Extras", "Small helpers."),
    ("Browse", "Opens the folder with your recordings."),
    (
        "Band plan",
        "Shows above the frequencies what each part of the band is used for.",
    ),
    (
        "Smoothing",
        "Makes the spectrum line calmer. High values react more slowly.",
    ),
    (
        "Persistence",
        "Leaves a trace of the last seconds. Places where a signal often is glow brighter.",
    ),
    (
        "Signal display",
        "How the spectrum is drawn: a line, a glowing line, ridges one behind the other, bars, a filled area or the colors \
         of the waterfall. From theme uses what the theme brings along.",
    ),
    (
        "Theme",
        "Colors, letters, meters and shapes of the whole app. Your own themes are text files; Open theme folder shows \
         where they are. A saved change is seen at once.",
    ),
    (
        "3D view",
        "Shows the waterfall as a landscape. The newest signals are in front, strong ones are hills.",
    ),
    (
        "Level range",
        "How many decibels the spectrum shows from bottom to top.",
    ),
    (
        "Colors",
        "The colors used for weak to strong signals. Black is always the noise floor; the brightest color follows the strongest signals.",
    ),
    ("Speed", "How fast the waterfall moves down."),
    (
        "Resolution",
        "How fine the details are. High separates close signals, but short signals get blurred.",
    ),
    (
        "Window",
        "The math used to draw the spectrum. Blackman-Harris suits most signals.",
    ),
    ("Edges", "Bars around the spectrum."),
    (
        "Look",
        "How the whole app and the spectrum are drawn. The colors of the waterfall follow the theme too, unless you chose others.",
    ),
    (
        "Level scale",
        "The color bar at the right shows which color stands for which level. Drag it up or down to change it.",
    ),
    (
        "Navigator",
        "The bar below the waterfall shows a wider part of the band. Drag in it to move along the band. The receivers, shown as lines, stay on their frequencies; one that the radio cannot receive any more is silent until you go back.",
    ),
    (
        "Waterfall",
        "Settings for the scrolling picture below the spectrum.",
    ),
    ("Arrange", "How several radios share the screen."),
    ("Stacked", "One radio above the other."),
    ("Side by side", "Radios next to each other."),
    ("One", "Only the radio of the selected receiver."),
    ("Grid", "Two radios per row."),
    ("Ready-made", "Arrangements that suit a certain job."),
    (
        "Standard",
        "The receiver on the left, the spectrum beside it.",
    ),
    ("Spectrum only", "Hides everything except the spectrum."),
    (
        "With the table",
        "The table of all receivers below the spectrum too.",
    ),
    (
        "Compare",
        "Two radios side by side with the receiver table.",
    ),
    ("My layouts", "Arrangements you saved yourself."),
    (
        "Save layout",
        "Saves the present arrangement under a name: panels, sizes, the placing of the radios and windows of their own. Also deletes saved ones.",
    ),
    ("Manage", "Add and close receivers."),
    ("Copy", "Adds a receiver with the same frequency and mode."),
    ("Close", "Closes the selected receiver."),
    (
        "Close others",
        "Closes all receivers except the selected one.",
    ),
    ("Sound", "Which receivers you hear."),
    ("Mute all", "Silences every receiver."),
    ("Mute others", "You hear only the selected receiver."),
    ("Unmute all", "You hear every receiver again."),
    (
        "Choose receiver",
        "What this screen works with: its frequency, its radio and that radio's pictures, scan or recording. The color is that of the radio. Each screen has its own choice and keeps it, so SSTV can wait for pictures on one receiver while you listen to another on Receive. A screen where you chose nothing goes along with Receive. If a radio has several receivers, the loudspeaker marks the one you hear: the last one you chose or tuned. Choosing on SSTV does not change what you hear.",
    ),
    (
        "Select receiver",
        "Each button is one receiver with its frequency and mode.",
    ),
    (
        "Play back",
        "Plays recordings of the raw signal, as if they were live.",
    ),
    (
        "Open",
        "Lists your recordings and plays them. A recording of the spectrum becomes a radio, whose receiver you can tune inside the recorded band.",
    ),
    (
        "Recordings",
        "Plays what you recorded. Sound goes to the speakers. A recording of the spectrum becomes a radio, whose receiver you can tune inside the recorded band. Your other receivers are muted until you close it.",
    ),
    (
        "Sample signals",
        "Plays signals that the app makes itself, to try it without a radio: Morse code, SSB, narrow FM and AM around 145.5 MHz. The file of 19 MB is kept with your recordings, where you can delete it.",
    ),
    ("Back 10 s", "Jumps back ten seconds."),
    ("Play", "Plays the open recording or pauses it."),
    ("Forward 10 s", "Jumps ahead ten seconds."),
    ("Repeat", "Starts the recording again when it ends."),
    ("By itself", "Recordings that start without you."),
    (
        "Schedule",
        "Records at times you choose, once, every day or every week. The app has to run then, with a radio. The receiver of the Receive screen is tuned for it and goes back afterwards.",
    ),
    (
        "Scheduled date",
        "The day of the recording in UTC, such as 2026-12-24.",
    ),
    (
        "Scheduled start",
        "When the recording begins, in UTC, such as 19:30.",
    ),
    (
        "Scheduled minutes",
        "How long it records, up to 1440 minutes, which is a day.",
    ),
    (
        "Scheduled MHz",
        "The frequency on the air. Your radio has to reach it.",
    ),
    (
        "Scheduled mode",
        "The mode the receiver uses while it records.",
    ),
    (
        "Scheduled recording",
        "Sound is what you would hear. Spectrum is the whole band around it, to tune and hear later, about 10 MB per second.",
    ),
    (
        "Repeat the schedule",
        "Once, or again every day or every week at the same time, such as for a net.",
    ),
    (
        "Aim by sound",
        "Plays a tone that rises as the beacon gets stronger, so you can turn the dish without looking at the screen. It stays low while the beacon is not found.",
    ),
    (
        "Amateur, MHz",
        "Ham bands. The button tunes to a common calling frequency.",
    ),
    (
        "Services, MHz",
        "Well-known services outside the ham bands.",
    ),
    ("1 to 5", "Saved frequencies. Click one to tune to it."),
    ("6 to 10", "Saved frequencies. Click one to tune to it."),
    (
        "11 to 15",
        "Saved frequencies. Save here stores the current one.",
    ),
    ("All memories", "The full list of saved frequencies."),
    ("List", "Shows the full list on the right."),
    (
        "Audio spectrum",
        "What you hear, from low tones on the left to high tones on the right.",
    ),
    (
        "Track satellite",
        "The satellite that the map and the radio follow.",
    ),
    (
        "Radio follows",
        "What the radio does by itself during a pass.",
    ),
    (
        "Doppler",
        "Moves a receiver that is on a frequency of the followed satellite along with its signal, from shortly before it rises until it sets.",
    ),
    (
        "Receive",
        "Tunes the receiver to the followed satellite when it rises, unless it is on one of its frequencies already.",
    ),
    (
        "Send",
        "Shows below the frequencies where to send to be heard where you listen, with the Doppler shift. Set it on your transmitter; the app does not transmit.",
    ),
    (
        "Beacon lock",
        "The converter at the dish (LNB) drifts by many kHz. This finds the beacon in the middle of the transponder, whose frequency is exact, and moves the receiver along, so stations stay where they are.",
    ),
    (
        "Drift",
        "How far the beacon arrives beside the place where it should be, because of the converter and the radio.",
    ),
    (
        "Beacon above noise",
        "How well your dish receives, in the width of a voice channel. Turn the dish until this is highest.",
    ),
    (
        "Here against beacon",
        "The loudest moments on this channel compared with the beacon. No station may be stronger than the beacon.",
    ),
    (
        "LEILA",
        "A guard on the ground that puts a siren on stations that are too strong. When it sounds on your signal, sending stops and stays forbidden until you allow it again.",
    ),
    (
        "Link send",
        "Keeps the send frequency where your own signal comes down on the receiver. Without it you can move the send frequency by itself, for example to meet a station that is a little beside you.",
    ),
    (
        "Go to",
        "Tunes to a part of the band plan with the mode that belongs there, and shows the whole transponder. Back puts frequency, mode, filter and picture back to how they were before.",
    ),
    (
        "Beacon level",
        "A line at the height of the beacon. No station may stand above it.",
    ),
    (
        "Details",
        "Shows the close-up, the beacon and the direction of the dish below the transponder.",
    ),
    (
        "Close-up",
        "The stations around the receiver. Click to tune, turn the wheel for small steps.",
    ),
    (
        "Dish",
        "Where the dish has to look from your grid locator. Azimuth is the direction on the compass, measured from true north. Elevation is the height above the horizon. The skew is how far the LNB is turned in its holder.",
    ),
    (
        "QO-100 receive",
        "The frequency that the satellite sends on. The radio receives it much lower, because of the converter. Click the upper or lower half of a digit or turn the wheel on it to change it.",
    ),
    (
        "Send frequency",
        "Where you would send so that you come down on the receiver, 8089.5 MHz below it.",
    ),
    (
        "LNB, MHz",
        "What the converter at your QO-100 dish takes off the frequency. It is printed on it, usually 9750 or 9.75 GHz. 10489.7 MHz then arrives at 739.7 MHz.",
    ),
    ("On the map", "What the large map shows."),
    ("Footprint", "The area that can hear the satellite now."),
    ("Names", "Names of the other satellites."),
    ("Night", "Darkens the part of the earth where it is night."),
    (
        "Signal",
        "Shows the frequencies and the live signal below the map.",
    ),
    (
        "Selected pass",
        "The pass you selected in the table. Move the slider to see where the satellite will be.",
    ),
    ("Hours ahead", "How far ahead passes are listed."),
    ("Remind", "Warns you before a pass begins."),
    ("Reminder", "How long before a pass you are reminded."),
    ("Station", "Your own details."),
    ("My location", "Passes are calculated for this place."),
    (
        "My details",
        "Your callsign and location, as printed on cards.",
    ),
    ("Now", "Starts a recording right away."),
    (
        "Public radios",
        "Radios that people everywhere share through SpyServer. Each one can be used by a few listeners at a time. The owner decides what may be tuned and for how long, and sees your internet address. The list comes from airspy.com and is only loaded when you open it.",
    ),
    (
        "Add satellite",
        "Opens the list of all satellites that send something. The star makes one a favorite, and favorites are in front, on the map and in the passes.",
    ),
    ("Satellite lists", "Which groups of satellites are loaded."),
    ("Options", "How often orbits are updated, and more."),
    ("Amateur", "Satellites for radio amateurs."),
    (
        "CubeSats",
        "Small satellites, often from universities: AO-73, AO-91, JO-97 and SONATE-2. Not all of them send all the time.",
    ),
    ("Weather", "Satellites that send weather pictures."),
    ("Stations", "Space stations."),
    ("Pictures", "Pictures you received."),
    (
        "Change",
        "Puts the selected contact into the fields at the top, where you can correct it.",
    ),
    ("Delete", "Deletes the selected contact after asking you."),
    ("Card", "Shows the card of the selected contact."),
    (
        "Cards shown",
        "Which contacts are in the list: those without a card, those whose card is sent or received, or all.",
    ),
    (
        "Many cards",
        "The buttons are for the contacts you ticked. Without ticks they are for all in the list that still need a card.",
    ),
    (
        "Mark as sent",
        "Notes for these contacts that their card is sent today.",
    ),
    ("Waiting cards", "Contacts that still need a card."),
    (
        "Save all",
        "Saves the cards of all contacts in the list that still need one, as pictures.",
    ),
    (
        "Print",
        "Makes a PDF with the cards of all contacts in the list that still need one, four in real size on an A4 page, and opens it. Print it from there.",
    ),
    ("ADIF file", "The common file format for logbooks."),
    (
        "Backup",
        "Saves a copy of the whole logbook in the folder Perfect SDR in your documents. Import reads it again.",
    ),
    (
        "Follow receive",
        "Tunes the receiver to the followed satellite when it rises, unless it is on one of its frequencies already.",
    ),
    (
        "Follow send",
        "Shows below the frequencies where to send to be heard where you listen, with the Doppler shift. Set it on your transmitter; the app does not transmit.",
    ),
    (
        "List of amateur satellites",
        "QO-100, SO-50, RS-44, AO-7 and FO-29, which carry the voices and Morse of radio amateurs.",
    ),
    (
        "List of CubeSats",
        "Small satellites, often from universities: AO-73, AO-91, JO-97 and SONATE-2. Not all of them send all the time.",
    ),
    (
        "List of weather satellites",
        "Meteor-M2 4, which sends weather pictures. The app can record them but not draw them.",
    ),
    (
        "List of space stations",
        "The ISS, with voice, APRS and SSTV.",
    ),
    (
        "Type a frequency",
        "On the Receive screen while Controls are shown: type 145.8 and press Enter.",
    ),
    ("Full screen", "Fills the screen with the window, and back."),
    (
        "Close what is open",
        "Closes the menu, the window on top or the box of a measurement.",
    ),
    (
        "Position",
        "The middle of your grid locator. With six characters it is exact to a few kilometers, which is enough for satellites.",
    ),
    (
        "Last loaded",
        "When the newest values were loaded. They are used for a while, even without the internet.",
    ),
    (
        "Backup",
        "Writes a copy of the logbook with the date in its name to your documents.",
    ),
    (
        "Add to Claude Code",
        "Copies a command. Run it once in a terminal, and Claude Code can use this app while it is open.",
    ),
    (
        "First steps",
        "The instructions, on the page of the project.",
    ),
    ("Keys", "Every key that does something in the app."),
    (
        "Search for a function",
        "Type a word and the app lists every button, switch and setting that fits.",
    ),
    (
        "Where pictures are sent, MHz",
        "Frequencies where radio amateurs usually send SSTV. The space station sends pictures only on some days.",
    ),
    (
        "Transmit tab",
        "Makes the signal you would send and records it, to hear how you sound. Nothing goes on the air.",
    ),
    (
        "Speak a test",
        "Turns what you say into a signal on the frequency and in the mode of the receiver, and records it. Press again to stop.",
    ),
    (
        "Mic gain",
        "How strong your voice drives the transmitter. Too much sounds distorted and wide.",
    ),
    (
        "Microphone level",
        "The same as Mic gain where you transmit.",
    ),
    (
        "Microphone",
        "The microphone for the tests of the transmitter. It is only on while you speak a test.",
    ),
    (
        "Lower sound while sending",
        "Turns the receivers down while you speak, so that the microphone does not hear them.",
    ),
    (
        "Longest transmission",
        "Ends a test after this time, in case you forget it.",
    ),
    (
        "Morse text",
        "Makes the Morse code signal of this text and records it. Signs that have no Morse code are left out.",
    ),
    (
        "Morse speed",
        "Words per minute. 12 is easy to read for beginners, 20 is usual.",
    ),
    (
        "Last test",
        "Listen receives the recording like a signal from the air: tune, change the filter, look at the spectrum.",
    ),
    (
        "QO-100 send",
        "Whether the band plan allows your mode at the send frequency, for your own transmitter. Speak a test records your signal; nothing goes on the air.",
    ),
];

pub fn text(key: &str) -> &'static str {
    let mut all = TEXTS.iter().chain(crate::scan::HELP);
    all.find(|t| t.0 == key).map_or("", |t| t.1)
}

/// What stands above the text; a few keys are longer only to tell them apart.
pub fn title(key: &str) -> &str {
    match key {
        "Record spectrum" => "Spectrum",
        "Record audio" => "Audio",
        "Rewind 10 s" => "Back 10 s",
        "Start scan" => "Start",
        "QO-100 receive" => "Receive",
        "QO-100 send" => "Send",
        _ => key.strip_suffix(" tab").unwrap_or(key),
    }
}

// SPDX-License-Identifier: MPL-2.0

//! What other programs can ask the app to do, see [`crate::mcp`].
//!
//! The tools call the same methods of [`Station`] as the buttons. What has no tool of its own can be done with
//! `input`, which clicks and types in the window like a hand, so nothing in the app is out of reach.

mod measure;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyWindowHandle, App, Context, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent,
    WeakEntity, Window, point, px,
};
use perfect_sdr_engine::{MAX_CORRECTION, Recording, WEB_PAGE, spyserver, usb};
use perfect_sdr_logbook::{Card, Contact as Entry, new_id};
use perfect_sdr_orbit::Location;
use perfect_sdr_propagation::beacons::{self, FREQUENCIES};
use perfect_sdr_propagation::reports::{BANDS, BROADCAST};
use perfect_sdr_propagation::space;
use serde_json::{Map, Value, json};

use crate::card::{self, Design};
use crate::cards;
use crate::catalog::{self, Only};
use crate::choice::At;
use crate::config;
use crate::dialogs::PAGES;
use crate::journal;
use crate::orbit::{Outlook, SATELLITES, Satellite};
use crate::own;
use crate::panels::{CHOICES, GROUPS};
use crate::propagation;
use crate::qo100::{self, Kind};
use crate::records::{Contact, Memory};
use crate::scan;
use crate::sound;
use crate::station::*;
use crate::sync;
use crate::themes;
use crate::transceiver;
use crate::windows::{Module, Opened, monitors};

pub type Arguments = Map<String, Value>;

/// What a tool gives back. Sound and pictures take a while; whoever asked waits for them, not the window.
pub enum Outcome {
    Done(Value),
    Sound {
        recording: Recording,
        seconds: f32,
        /// The folder in which to keep it.
        save: Option<PathBuf>,
    },
    /// A PNG file, if there is one, and what is known about it.
    Image(Option<Vec<u8>>, Value),
    #[cfg(target_os = "linux")]
    Picture {
        picture: std::sync::mpsc::Receiver<Result<gpui_renderer_wgpu::Picture, String>>,
        /// Size of the window in the units of `input`.
        size: (u32, u32),
    },
}

pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    /// Names, types and explanations of the arguments.
    pub arguments: &'static [(&'static str, &'static str, &'static str)],
    pub reads_only: bool,
}

const fn tool(
    name: &'static str,
    reads_only: bool,
    about: &'static str,
    arguments: &'static [(&'static str, &'static str, &'static str)],
) -> Tool {
    Tool {
        name,
        about,
        arguments,
        reads_only,
    }
}

const WINDOW: (&str, &str, &str) = (
    "window",
    "string",
    "Part with its own window, see window. Default: main",
);

/// The tools that work on this system. Pictures of a window can only be taken on Linux so far.
pub fn tools() -> impl Iterator<Item = &'static Tool> {
    TOOLS
        .iter()
        .filter(|t| cfg!(target_os = "linux") || t.name != "screenshot")
}

const TOOLS: &[Tool] = &[
    measure::TOOL,
    tool(
        "state",
        true,
        "Everything the app shows: its version, radios, receivers with frequency, mode, volume, output and level, the open \
         screen, and with all=true also every switch, option (with its choices), slider, text field, memory, \
         satellite (where it is, its channels), satellite pass and the latest contacts. Radios with sample=true, which are \
         only there if the app was started with --samples, make up their signals.",
        &[("all", "boolean", "Also list switches, options and so on")],
    ),
    tool(
        "radio",
        false,
        "Connects, disconnects, starts or stops a radio, gives one on the network another address, or changes its RF gain, the correction of its frequency or the part of \
         the band it shows.",
        &[
            (
                "radio",
                "string",
                "Its id from state, 'usb' for the first stick, usb:SERIAL, host:port of an rtl_tcp server or sdr://host:port \
                 of a SpyServer, such as those in public_radios. \
                 Default: the radio of the selected receiver",
            ),
            (
                "action",
                "string",
                "connect, disconnect, start, stop or change_address. The last one also works with a radio that is not \
                 connected",
            ),
            (
                "address",
                "string",
                "For change_address: the new address as host, host:port or sdr://host:port. The radio keeps its settings",
            ),
            (
                "gain",
                "number",
                "0 to 100, 0 is automatic. Below 24 MHz an RTL-SDR only tells 0 from the rest",
            ),
            (
                "correction_ppm",
                "number",
                "How much too fast its clock runs, -200 to 200. Higher moves the signals up",
            ),
            (
                "calibrate_hz",
                "number",
                "Finds the correction: the real frequency of the signal the selected receiver is tuned to. For the radio of \
                 that receiver only",
            ),
            (
                "center_hz",
                "number",
                "Middle of the shown part of the band. If it is outside of what the radio receives now, the radio moves \
                 there. Its receivers keep their frequencies; the one that is heard is silent if it does not fit into \
                 the new band (left_behind in state) until it is tuned or selected or the band is back. While its sound \
                 is recorded, the radio stays near it",
            ),
            ("span_hz", "number", "Width of the shown part of the band"),
        ],
    ),
    tool(
        "receiver",
        false,
        "Adds, closes, selects or changes a receiver. The values given are set; it becomes the selected one of \
         the open screen. Each screen has its own, and one where nobody chose goes along with Receive; state lists the screens \
         of each receiver. Of several receivers on one radio only the one chosen or tuned last is heard. That of SSTV is \
         decoded without being heard.",
        &[
            (
                "receiver",
                "integer",
                "Its number from state. Default: the selected one",
            ),
            (
                "screen",
                "string",
                "Do it for this screen instead of the open one: Receive, Scan, Satellites, Propagation, SSTV, Logbook or Transmit",
            ),
            ("action", "string", "add, close or set (default)"),
            ("radio", "string", "For add: id of the radio"),
            ("frequency_hz", "number", "In Hz"),
            ("mode", "string", "AM, NFM, WFM, USB, LSB or CW"),
            ("width_khz", "number", "Filter width in kHz"),
            ("volume", "number", "0 to 100"),
            ("squelch", "number", "0 to 100, 0 is off"),
            (
                "output",
                "string",
                "both, left or right. Changes all receivers of the same radio, which share one sound",
            ),
            ("muted", "boolean", "Silences only this receiver"),
        ],
    ),
    tool(
        "set",
        false,
        "Sets switches (true or false), options (one of their choices), sliders (0 to 100) and text fields by the \
         names that state with all=true lists. Transmitting can only be allowed by hand. For the sound: the option AGC, the \
         switches Reduction, Blanker and Notch with the sliders Noise reduction (0.3 dB per step), Noise blanker and Notch \
         frequency (50 Hz per step, 0 finds whistles by itself). Record audio and Record spectrum record the radio of the \
         selected receiver into files, which begin as long before as the option Begin recordings earlier says; state shows \
         them. Speaker takes a name from sound_output in state, or System default; what is done to all sound together are the \
         slider Main volume, the options Delay, Low cut and High cut, and the switches Same in both ears and Swap left and \
         right.",
        &[(
            "values",
            "object",
            "For example {\"3D view\": true, \"Colors\": \"Plasma\"}",
        )],
    ),
    tool(
        "show",
        false,
        "Opens a screen or a window, or arranges the radios.",
        &[
            (
                "screen",
                "string",
                "Receive, Scan, Satellites, Propagation, SSTV, Logbook or Transmit. On a computer Transmit is a part of \
                 Receive; the switches Controls, Log part and Transmit part open and close its parts",
            ),
            (
                "window",
                "string",
                "radios, settings, recordings, schedule, layouts, reports, card editor or none",
            ),
            ("page", "string", "Page of the settings"),
            (
                "layout",
                "string",
                "stacked, side by side, one or grid, or the name of a saved layout",
            ),
            (
                "save_layout",
                "string",
                "Saves how the window is arranged now under this name",
            ),
            ("delete_layout", "string", "Name of a saved layout"),
            (
                "maximize",
                "string",
                "Id of the radio that fills the space, or none",
            ),
        ],
    ),
    tool(
        "search",
        false,
        "Finds every function of the app by words in its name, its place or its explanation, like Ctrl+K, and runs one. \
         Use it for what has no tool of its own, before input. A function may open its screen.",
        &[
            ("text", "string", "Words to look for. Default: list all"),
            (
                "run",
                "string",
                "Instead: run the function with exactly this name from the list",
            ),
        ],
    ),
    tool(
        "window",
        false,
        "Gives a part of the app its own window, for example a waterfall on a second monitor, puts it back, or fills \
         the screen. The parts and monitors are in state with all=true.",
        &[
            (
                "window",
                "string",
                "Name of the part, such as 'radio 0' or 'satellite map', or main",
            ),
            (
                "action",
                "string",
                "out, back, full (fills the monitor) or normal",
            ),
            (
                "monitor",
                "integer",
                "For out and full: number of the monitor. Not for main",
            ),
        ],
    ),
    tool(
        "rewind",
        false,
        "Listens to what a radio received a while ago, with the waterfall moving along. The whole band is kept, so any \
         frequency in it can be tuned and heard in the past, also with another mode. How much is kept is the option \
         Keep for rewinding. A recording started meanwhile begins at what is heard. Without seconds_ago it only tells \
         where it is.",
        &[
            (
                "radio",
                "string",
                "Id of the radio. Default: the current one",
            ),
            ("seconds_ago", "number", "0 is the present"),
        ],
    ),
    tool(
        "recordings",
        false,
        "Lists the recordings of sound and of bands, and plays them. A recording of a band becomes a radio of its own with \
         a receiver that can be tuned and used like any other, but not outside of the band. The other receivers are muted \
         until it is closed. The switch Repeat starts it again at the end.",
        &[
            (
                "action",
                "string",
                "list (default), play, pause, close, or sample, which plays signals the app makes itself, to try it \
                 without a radio; it begins a moment later",
            ),
            (
                "file",
                "string",
                "Opens this one and plays it: a name from the list, or the path of a WAV or FLAC file",
            ),
            ("seconds", "number", "Goes to this moment of the recording"),
        ],
    ),
    tool(
        "schedule",
        false,
        "Lists, adds and deletes recordings that begin at a chosen time. The app has to run then, with a radio. The \
         receiver of the Receive screen is tuned for it and goes back afterwards.",
        &[
            ("action", "string", "list (default), add or delete"),
            ("number", "integer", "For delete: its number in the list"),
            ("date", "string", "UTC date, as 2026-12-24. Default: today"),
            ("time", "string", "UTC time of the start, as 21:47"),
            ("minutes", "integer", "1 to 1440, default 60"),
            (
                "frequency_hz",
                "number",
                "In Hz. Default: that of the receiver",
            ),
            (
                "mode",
                "string",
                "WFM, NFM, AM, USB, LSB or CW. Default: that of the receiver",
            ),
            ("record", "string", "Sound (default), Spectrum or Both"),
            ("repeat", "string", "Once (default), Daily or Weekly"),
        ],
    ),
    tool(
        "public_radios",
        true,
        "Radios that people everywhere share through SpyServer, with address, range, place and free places; the near ones \
         with a free place come first. The list comes from airspy.com. If loading is true, ask again in a second. Connect \
         one with radio. Some do not answer. Their owners block programs that try many in a row, so only connect to one \
         that the user wants to hear.",
        &[
            (
                "find",
                "string",
                "Only those that fit all these words. A number is a frequency in MHz, others are looked for in the name, \
                 the antenna, the receiver, the grid square and the address",
            ),
            ("count", "integer", "How many at most, default 20"),
        ],
    ),
    tool(
        "signals",
        true,
        "The strongest signals a radio receives right now: frequency, level and distance to the noise in dB.",
        &[
            (
                "radio",
                "string",
                "Id of the radio. Default: the current one",
            ),
            ("count", "integer", "How many at most, default 10"),
        ],
    ),
    tool(
        "sound",
        true,
        "Records what goes to the speakers and measures left and right separately: level, peak, whether a side is \
         completely silent, and how alike they are (1 is the same). With save=true it also keeps a WAV file.",
        &[
            ("seconds", "number", "0.1 to 120, default 3"),
            (
                "save",
                "boolean",
                "Keep a WAV file in the folder of the recordings",
            ),
        ],
    ),
    tool(
        "sstv",
        false,
        "The SSTV picture that a radio is receiving or received last, as a picture and with its state, or a saved one. Pictures are found by themselves in NFM, AM, USB and LSB on every radio, whatever \
         screen is open, and saved when they end. The option Picture mode, see set, helps with weak ones whose \
         beginning was missed.",
        &[
            (
                "picture",
                "string",
                "current (default) or the name of a saved one, from saved_pictures in state with all=true",
            ),
            (
                "radio",
                "string",
                "Its id from state. Default: the radio of the selected receiver",
            ),
            (
                "save",
                "boolean",
                "Save the current one now, even if it is not complete",
            ),
        ],
    ),
    tool(
        "screenshot",
        true,
        "A picture of a window. Positions in it are those that input takes. The window must be visible.",
        &[WINDOW],
    ),
    tool(
        "input",
        false,
        "Uses the window like a hand, for everything without a tool of its own. Take a screenshot first.",
        &[
            (
                "action",
                "string",
                "click, double_click, right_click, drag, scroll, move, key or type",
            ),
            WINDOW,
            ("x", "number", "Position from the left"),
            ("y", "number", "Position from the top"),
            ("to_x", "number", "End of a drag"),
            ("to_y", "number", "End of a drag"),
            ("steps", "number", "For scroll: up is positive"),
            (
                "text",
                "string",
                "For type: the text. For key: such as enter, escape, up or ctrl-l",
            ),
        ],
    ),
    tool(
        "themes",
        true,
        "Lists the themes and what is wrong with their files, after reading changed files again. Themes are text files in \
         the folder it names. Choose one with set, for example {\"Theme\": \"Night station\", \"Signal display\": \"Glow\"}.",
        &[],
    ),
    tool(
        "card_design",
        false,
        "The designs of the QSL cards. list (default) names them, the one that is used, and what is wrong with files. get \
         returns a design as the text of a TOML file. save takes such a text, keeps it as an own design with the name in it and \
         uses it; five designs come with the app and never change, so give a changed one a new name. rename and delete are for \
         own designs. Choose one with set, for example {\"Card design\": \"Morse\"}; the contact tool saves a card as a picture to \
         look at. A card is 1400 wide and 900 high. Copy how a part is written from the designs that are there. Kinds: text, box, \
         picture, map, morse, earth. Fields in a text: {their_callsign}, {date} and so on, all in fields of the list. In \
         what get returns, data = \"part 3\" stands for the picture of the third part, and save understands it for the same \
         design. A new picture is file = \"/path/to/picture.jpg\". What cards say about the person is set with Operator name, City \
         and country, Power on cards and Antenna on cards.",
        &[
            ("action", "string", "list, get, save, rename or delete"),
            (
                "name",
                "string",
                "Which design, for get, rename and delete. Without it, the one that is used",
            ),
            ("new_name", "string", "For rename"),
            ("design", "string", "For save: the text of the TOML file"),
            (
                "from",
                "string",
                "For save: the design whose pictures data = \"part 3\" means, if it has another name",
            ),
        ],
    ),
    tool(
        "scan",
        false,
        "Goes through a band or the memories by itself and lists the signals that are on the air, with one radio. Returns the state and the list. What it does with a signal is the option When something is \
         heard, see set: Only list it goes on, Listen stays while it is there. More of it: the options Scan speed, Wait for \
         an answer and Memories to scan, and the slider Threshold (0.4 dB per step). Tuning the radio ends the scan.",
        &[
            (
                "action",
                "string",
                "state (default), start, stop, go_on (leaves the signal that is listened to) or clear (the list)",
            ),
            (
                "radio",
                "string",
                "For start: its id from state, whose receiver is then selected. Default: the radio of the selected receiver",
            ),
            ("from_mhz", "number", "Beginning of the band"),
            ("to_mhz", "number", "End of the band"),
            (
                "step_khz",
                "number",
                "Distance of the channels: 0.5, 1, 5, 6.25, 8.33, 9, 10, 12.5, 25, 50, 100 or 200",
            ),
            (
                "mode",
                "string",
                "Of the signals in the band: AM, NFM, WFM, USB, LSB or CW",
            ),
            ("memories", "boolean", "Scan the memories instead of a band"),
            (
                "skip_hz",
                "number",
                "A frequency that is to be left out from now on",
            ),
            ("unskip_hz", "number", "A frequency to scan again"),
        ],
    ),
    tool(
        "satellite",
        false,
        "Follows a satellite, selects a pass or marks it to be recorded by itself, or loads new orbits. \
         While a satellite is followed and the switch Doppler is on, receivers on one of its channels follow its \
         signal. Passes need the place of the station: set the text \"Grid locator\". Satellites and passes are in \
         state with all=true. QO-100 is received through a converter: set the text \"LNB, MHz\", follow QO-100 and tune to \
         tune_to_hz of a channel. The switch Beacon lock then takes out the drift, and qo100 in state tells about the \
         beacon, how strong the station here is against it, whether LEILA's siren sounds, and what the band plan allows \
         here. While QO-100 is followed, receivers can also be tuned to its own frequencies around 10489.75 MHz, and \
         go or listen shows its transponder on the Satellites screen. The app cannot send yet.",
        &[
            ("satellite", "string", "Name of the satellite"),
            ("pass", "integer", "Number of the pass from state"),
            ("record", "boolean", "Whether to record this pass"),
            (
                "go",
                "string",
                "Tunes to a part of QO-100 and shows its transponder: CW, Digital, Digital wide, SSB low, SSB high or Mixed. \
                 Whole only shows it. Back puts the radio back to how it was before",
            ),
            (
                "send_as",
                "string",
                "What would be sent through QO-100: Voice, CW or Digital. Sets the mode too",
            ),
            (
                "move_send_hz",
                "number",
                "Moves the send frequency against the receiver, which switches Link send off",
            ),
            (
                "update",
                "boolean",
                "Load the orbits from the internet if they are more than two hours old",
            ),
            (
                "find",
                "string",
                "Looks among all satellites that send something, by name or catalog number, and returns up to 50. Empty for \
                 the first ones. The list is loaded from the internet the first time: ask again while it says loading",
            ),
            (
                "open",
                "integer",
                "Follows any satellite by its catalog number, from find, also one that is no favorite",
            ),
            (
                "add",
                "integer",
                "Makes a satellite a favorite, by its catalog number from find",
            ),
            (
                "remove",
                "string",
                "Name of a satellite that shall be no favorite any more",
            ),
            (
                "listen",
                "string",
                "Name of a channel of the followed satellite, from state: tunes to it and, on a computer, opens the page \
                 for this kind of signal. none goes back to the satellites",
            ),
        ],
    ),
    tool(
        "propagation",
        false,
        "Tells how far shortwave reaches right now: a verdict, how open each band is around the station (from WSPR \
         reports of the last hour), the closest state for the broadcast bands, sun and magnetic field, and which beacon \
         sends on which frequency. Can also load newer data, which arrives a few seconds later, or tune to the \
         beacons. Needs the text \"Grid locator\". The band on the map is the option Map band.",
        &[
            (
                "update",
                "boolean",
                "Load what is older than half an hour from the internet",
            ),
            (
                "listen",
                "string",
                "Tune the selected receiver to the beacons on this band: 20 m, 17 m, 15 m, 12 m or 10 m",
            ),
            (
                "page",
                "string",
                "Open one of the web pages of Propagation in the browser, for example Web receivers",
            ),
        ],
    ),
    tool(
        "log_contact",
        false,
        "Adds a contact to the logbook. What is not given is taken from the clock and the selected receiver. For \
         a contact through a satellite the frequency is the one it was heard on.",
        CONTACT,
    ),
    tool(
        "contacts",
        true,
        "Searches the logbook, newest first, and returns the contacts with their ids. With fields=true also every \
         ADIF field of each.",
        &[
            (
                "search",
                "string",
                "Part of the callsign, name, grid, satellite or comment",
            ),
            ("id", "string", "Only the contact with this id"),
            ("from", "string", "First date, as 2026-12-24"),
            ("to", "string", "Last date"),
            ("card", "string", "Make card, Sent, Received or No card"),
            (
                "own_callsign",
                "string",
                "Only contacts that the person made with this callsign of theirs",
            ),
            ("limit", "integer", "How many at most, default 50"),
            ("skip", "integer", "How many to leave out at the start"),
            ("fields", "boolean", "Also return all ADIF fields"),
        ],
    ),
    tool(
        "contact",
        false,
        "Changes a contact in the logbook, deletes it, selects it on the screen, or saves its QSL card as a picture \
         in the design that is chosen (set Card design). Only what is given changes; an empty text clears a field.",
        CHANGED_CONTACT,
    ),
    tool(
        "own_callsign",
        false,
        "The callsigns of the person. Many have one for each country. Each has its own grid locator, height, city, power \
         and antenna, and one is in use: new contacts, satellites and distances are for that one. Returns all of them. \
         Contacts made before keep the callsign they were made with.",
        &[
            (
                "action",
                "string",
                "list (default), use, add (which also uses it, with the place of the one before), set or remove",
            ),
            ("callsign", "string", "Which one, for all but list"),
            ("new_callsign", "string", "For set: what it is from now on"),
            ("grid", "string", "For add and set: its grid locator"),
            (
                "height_m",
                "string",
                "For add and set: height above the sea",
            ),
            (
                "city_and_country",
                "string",
                "For add and set: as printed on QSL cards",
            ),
            (
                "power",
                "string",
                "For add and set: as printed on QSL cards",
            ),
            (
                "antenna",
                "string",
                "For add and set: as printed on QSL cards",
            ),
        ],
    ),
    tool(
        "logbook",
        false,
        "Files of the whole logbook. import reads contacts from ADIF, as a file or as text, and leaves out those that \
         are there already. export and backup write all contacts into a new ADIF file in the documents folder, export with \
         own_callsign only those made with it. \
         save_cards draws the QSL cards of all contacts in the list on the screen that need one, at most \
         500; set Search to choose them. print_cards puts them into a PDF file in the documents folder and opens it. mark_cards \
         says that they are sent. On the screen QSL cards the list is that of Cards shown.",
        &[
            (
                "action",
                "string",
                "import, export, backup, save_cards, print_cards or mark_cards",
            ),
            (
                "file",
                "string",
                "For import: path of an ADIF file on this computer",
            ),
            ("adif", "string", "For import: the text of an ADIF file"),
            (
                "own_callsign",
                "string",
                "For export: only contacts made with this callsign of the person",
            ),
        ],
    ),
    tool(
        "sync",
        false,
        "Copies the logbook, the memories and the settings between the devices of the person, and says how that goes. \
         Choose the way with set: Keep data in, and depending on it Sync folder, or Server address, Server user and \
         Server password (WebDAV). For Google Drive, sign_in opens the browser, where the person has to agree.",
        &[(
            "action",
            "string",
            "state (default), now, sign_in or sign_out",
        )],
    ),
    tool(
        "error_log",
        false,
        "Reads the log of the app, the newest lines last: errors, warnings, lost and found radios, also from before the last \
         start. Look here first if something does not work. Passwords, the callsign, the place and names of computers are \
         left out. reports lists the error reports with all that is in them, those that wait and those that were sent. They \
         only go to the developer while the switch Send error reports is on; ask the person before you switch it on. test sends a trial report then; ask for the log again a moment later to see \
         whether it arrived. delete_reports deletes all reports on this device.",
        &[
            (
                "action",
                "string",
                "read (default), reports, test or delete_reports",
            ),
            ("count", "integer", "How many lines at most, default 50"),
            (
                "level",
                "string",
                "error, warning (also errors) or info (all, default)",
            ),
            ("search", "string", "Only lines with this text"),
        ],
    ),
    tool(
        "update",
        false,
        "Says whether there is a newer version of the app and installs it. look asks GitHub, which takes a moment, so ask \
         for the state again after it. install loads the version and puts it in the place of this one, which can take \
         minutes. restart closes the app and opens the new version; the connection breaks off then. by_hand in the \
         answer says why the app cannot do it by itself.",
        &[(
            "action",
            "string",
            "state (default), look, install or restart",
        )],
    ),
    tool(
        "transceiver",
        false,
        "Reads and sets frequency and mode of the transceiver beside the computer, such as an Icom, Kenwood or Yaesu. \
         Choose the way with set: Transceiver connection, Transceiver address, and for an Icom on the network Transceiver \
         user and Transceiver password. The option Follow transceiver keeps it and the selected receiver on the same \
         frequency. It cannot make the radio transmit. New values show in the state a moment later.",
        &[
            (
                "action",
                "string",
                "state (default), connect, disconnect, take_over (tunes the selected receiver like the transceiver) or \
                 send (tunes the transceiver like the selected receiver)",
            ),
            ("frequency_hz", "number", "Tunes the transceiver, in Hz"),
            ("mode", "string", "AM, NFM, WFM, USB, LSB or CW"),
        ],
    ),
    tool(
        "memory",
        false,
        "Saves a frequency in the memories, changes, tunes to or deletes one. The memories are in state with all=true.",
        &[
            ("action", "string", "add, set, tune or delete"),
            ("id", "string", "Id of the memory, for all but add"),
            ("name", "string", "Its name"),
            (
                "frequency_hz",
                "number",
                "In Hz. Default for add: that of the selected receiver",
            ),
            ("mode", "string", "AM, NFM, WFM, USB, LSB or CW"),
            (
                "group",
                "string",
                "Satellites, Repeaters, Broadcast or Other",
            ),
        ],
    ),
];

/// What a contact can have.
macro_rules! contact_arguments {
    ($($first:expr),*) => {
        &[
            $($first,)*
            ("call", "string", "Callsign"),
            ("date", "string", "UTC date, as 2026-12-24"),
            ("time", "string", "UTC time, as 21:47"),
            ("name", "string", "Name of the operator"),
            ("sent", "string", "Report sent"),
            ("received", "string", "Report received"),
            ("grid", "string", "Grid locator"),
            ("satellite", "string", "Name of the satellite, for example QO-100"),
            ("comment", "string", "Any text"),
            ("frequency_hz", "number", "In Hz"),
            ("mode", "string", "Such as FM, USB, CW or FT8"),
            ("card", "string", "State of the QSL card: Make card, Sent, Received or No card"),
            (
                "own_callsign",
                "string",
                "The callsign of the person in this contact. Default for a new contact: the one in use",
            ),
            ("fields", "object", "Any other ADIF fields, for example {\"TX_PWR\": \"5\"}"),
        ]
    };
}

const CONTACT: &[(&str, &str, &str)] = contact_arguments!();
const CHANGED_CONTACT: &[(&str, &str, &str)] = contact_arguments!(
    ("id", "string", "Its id from contacts"),
    (
        "action",
        "string",
        "set (default), delete, select or save_card"
    )
);

/// The switches that are off at the start; [`ON`] has the others.
const OFF: [&str; 26] = [
    crate::tablet::ALL_COLUMNS,
    qo100::AIM,
    journal::SWITCH,
    transceiver::SWITCH,
    "Peak hold",
    "Signal names",
    "Show info buttons",
    "Control through MCP",
    "Persistence",
    "3D view",
    "Frequency lock",
    "Center lock",
    "Record audio",
    "Record spectrum",
    "Repeat",
    "Follow receive",
    "Follow send",
    "List of CubeSats",
    "Reduction",
    "Blanker",
    "Notch",
    "Start with the program",
    "Record every pass",
    "Lower sound while sending",
    sound::MONO,
    sound::SWAPPED,
];

pub const SLIDERS: [(&str, Slider); 9] = [
    (sound::MAIN, Slider::Main),
    ("Noise reduction", Slider::Reduction),
    ("Noise blanker", Slider::Blanker),
    ("Notch frequency", Slider::Notch),
    ("Waterfall floor", Slider::Floor),
    ("Waterfall contrast", Slider::Contrast),
    ("Microphone level", Slider::Microphone),
    ("Moment in the pass", Slider::PassTime),
    ("Threshold", Slider::Threshold),
];

const OUTPUTS: [&str; 3] = ["both", "left", "right"];

pub fn switches() -> impl Iterator<Item = &'static str> {
    let more = OFF.into_iter().filter(|s| !ON.contains(s));
    ON.into_iter().chain(more)
}

/// Finds something by its name, no matter how it is capitalised, and says what there is if it is unknown.
fn find<T>(
    what: &str,
    wanted: &str,
    all: impl IntoIterator<Item = T>,
    name: impl Fn(&T) -> &str,
) -> Result<T, String> {
    let mut names = Vec::new();
    for item in all {
        if name(&item).eq_ignore_ascii_case(wanted.trim()) {
            return Ok(item);
        }
        names.push(name(&item).to_string());
    }
    Err(format!(
        "There is no {what} \"{wanted}\". Possible: {}",
        names.join(", ")
    ))
}

/// The arguments of a call, with an error for those of a wrong kind.
struct Given<'a>(&'a Arguments);

impl Given<'_> {
    fn get<T>(
        &self,
        name: &str,
        kind: &str,
        read: impl Fn(&Value) -> Option<T>,
    ) -> Result<Option<T>, String> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => read(value)
                .map(Some)
                .ok_or_else(|| format!("{name} must be {kind}")),
        }
    }

    fn number(&self, name: &str) -> Result<Option<f64>, String> {
        self.get(name, "a number", |v| v.as_f64().filter(|n| n.is_finite()))
    }

    fn percent(&self, name: &str) -> Result<Option<f32>, String> {
        self.get(name, "a number from 0 to 100", |v| {
            v.as_f64()
                .filter(|n| (0.0..=100.0).contains(n))
                .map(|n| n as f32)
        })
    }

    fn whole(&self, name: &str) -> Result<Option<usize>, String> {
        self.get(name, "a whole number", |v| v.as_u64().map(|n| n as usize))
    }

    fn truth(&self, name: &str) -> Result<Option<bool>, String> {
        self.get(name, "true or false", Value::as_bool)
    }

    /// Numbers are taken too, because ids are numbers.
    fn text(&self, name: &str) -> Result<Option<String>, String> {
        self.get(name, "text", |v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
    }
}

/// Does what was asked for. Runs in the thread of the window.
pub fn run(
    station: &WeakEntity<Station>,
    tool: &str,
    arguments: &Arguments,
    window: &mut Window,
    cx: &mut App,
) -> Result<Outcome, String> {
    let known = tools()
        .find(|t| t.name == tool)
        .ok_or_else(|| format!("There is no tool \"{tool}\""))?;
    if let Some(name) = arguments
        .keys()
        .find(|k| known.arguments.iter().all(|a| a.0 != k.as_str()))
    {
        return Err(format!("{tool} has no argument \"{name}\""));
    }
    let given = Given(arguments);
    let gone = |_| "The window is closed".to_string();

    let (module, target) = match tool {
        "screenshot" | "input" | "window" => target(station, tool, &given, window, cx)?,
        _ => (None, window.window_handle()),
    };

    #[cfg(target_os = "linux")]
    if tool == "screenshot" {
        let (trigger, picture) = gpui_renderer_wgpu::picture();
        station
            .update(cx, |s, _| s.picture = Some((module, trigger)))
            .map_err(gone)?;
        let size = in_window(target, window, cx, |window, _| {
            window.refresh();
            window.viewport_size()
        })?;
        return Ok(Outcome::Picture {
            picture,
            size: (f32::from(size.width) as u32, f32::from(size.height) as u32),
        });
    }
    let monitors = monitors(cx);

    station
        .update(cx, |s, _| {
            s.remote = true;
            s.monitors = monitors;
            if !known.reads_only {
                s.notice = None;
            }
        })
        .map_err(gone)?;
    // Clicks reach the station through the window, so it must not be in use here.
    let result = if tool == "input" {
        in_window(target, window, cx, |window, cx| input(&given, window, cx))
            .flatten()
            .map(|()| Value::Null)
    } else if tool == "window" && module.is_none() {
        let full = match given.text("action")?.as_deref() {
            Some("full") => Ok(true),
            Some("normal") => Ok(false),
            _ => Err("main can only be full or normal".into()),
        };
        full.map(|full| {
            if window.is_fullscreen() != full {
                window.toggle_fullscreen();
            }
            Value::Null
        })
    } else {
        station
            .update(cx, |s, cx| {
                cx.notify();
                // Tools that belong to a screen work with its receiver, the others with that of the open screen.
                let at = match tool {
                    "scan" => At::On(Screen::Scan),
                    "satellite" => At::On(Screen::Satellites),
                    "transceiver" => At::On(Screen::Receive),
                    _ => At::Main,
                };
                s.at(at, |s| s.command(tool, &given, cx))
            })
            .map_err(gone)?
    };
    station
        .update(cx, |s, _| {
            s.remote = false;
            if tool == "sstv" {
                let save = given.truth("save")?.unwrap_or(false);
                let (picture, radio) = (given.text("picture")?, given.text("radio")?);
                let (file, state) = s.at(At::On(Screen::Sstv), |s| {
                    s.picture_file(picture.as_deref(), radio, save)
                })?;
                return Ok(Outcome::Image(file, state));
            }
            if tool == "sound" {
                let seconds = given.percent("seconds")?.unwrap_or(3.0);
                let audio = s
                    .audio
                    .as_ref()
                    .ok_or_else(|| s.audio_error.clone().unwrap_or_default())?;
                return Ok(Outcome::Sound {
                    recording: audio.record(seconds),
                    seconds,
                    save: given
                        .truth("save")?
                        .unwrap_or(false)
                        .then(|| s.recordings_folder()),
                });
            }
            result.map(|value| {
                Outcome::Done(match value.is_null() {
                    true => s.at(At::Main, |s| s.summary()),
                    false => value,
                })
            })
        })
        .map_err(gone)?
}

/// Runs something with one of the windows, which may be the one that is in use already.
fn in_window<T>(
    target: AnyWindowHandle,
    window: &mut Window,
    cx: &mut App,
    run: impl FnOnce(&mut Window, &mut App) -> T,
) -> Result<T, String> {
    if target == window.window_handle() {
        return Ok(run(window, cx));
    }
    target
        .update(cx, |_, window, cx| run(window, cx))
        .map_err(|_| "The window is closed".into())
}

/// The part and the window that are meant by the argument `window`.
fn target(
    station: &WeakEntity<Station>,
    tool: &str,
    given: &Given,
    window: &Window,
    cx: &App,
) -> Result<(Option<Module>, AnyWindowHandle), String> {
    let main = (None, window.window_handle());
    let Some(name) = given.text("window")?.filter(|n| n != "main") else {
        return Ok(main);
    };
    let station = station.upgrade().ok_or("The window is closed")?;
    let station = station.read(cx);
    let all = station.modules().into_iter().map(|m| (m, m.key()));
    let module = find("window", &name, all, |m| m.1.as_str())?.0;
    match station.windows.get(&module) {
        Some(Opened::Window(handle)) => Ok((Some(module), (*handle).into())),
        _ if tool == "window" => Ok((Some(module), main.1)),
        _ => Err(format!("{name} has no window of its own yet")),
    }
}

/// A click, a drag, a turn of the wheel or a key.
fn input(given: &Given, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let action = given.text("action")?.unwrap_or_default();
    let size = window.viewport_size();
    let place = |x: &str, y: &str| -> Result<Point<Pixels>, String> {
        let (Some(x), Some(y)) = (given.number(x)?, given.number(y)?) else {
            return Err(format!("{action} needs {x} and {y}"));
        };
        let place = point(px(x as f32), px(y as f32));
        if x < 0.0 || y < 0.0 || place.x >= size.width || place.y >= size.height {
            return Err(format!(
                "{x}, {y} is outside the window, which is {} by {}",
                f32::from(size.width),
                f32::from(size.height)
            ));
        }
        Ok(place)
    };
    let modifiers = Modifiers::default();
    let go = |position, pressed_button| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            modifiers,
        })
    };
    let press = |button, position, click_count| {
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        })
    };
    let release = |button, position, click_count| {
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        })
    };
    let events = match action.as_str() {
        "move" => vec![go(place("x", "y")?, None)],
        "click" | "double_click" | "right_click" => {
            let at = place("x", "y")?;
            let button = match action.as_str() {
                "right_click" => MouseButton::Right,
                _ => MouseButton::Left,
            };
            let clicks = if action == "double_click" { 2 } else { 1 };
            let mut events = vec![go(at, None)];
            for click in 1..=clicks {
                events.extend([press(button, at, click), release(button, at, click)]);
            }
            events
        }
        "drag" => {
            let (from, to) = (place("x", "y")?, place("to_x", "to_y")?);
            let mut events = vec![go(from, None), press(MouseButton::Left, from, 1)];
            events.extend((1..=10).map(|i| {
                let part = i as f32 / 10.0;
                let between = point(
                    from.x + (to.x - from.x) * part,
                    from.y + (to.y - from.y) * part,
                );
                go(between, Some(MouseButton::Left))
            }));
            events.push(release(MouseButton::Left, to, 1));
            events
        }
        "scroll" => {
            let at = place("x", "y")?;
            let steps = given.number("steps")?.unwrap_or(1.0).clamp(-100.0, 100.0);
            vec![
                go(at, None),
                PlatformInput::Scroll(ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Lines(point(0.0, steps as f32 * LINES_PER_NOTCH)),
                    modifiers,
                    touch_phase: Default::default(),
                    source: Default::default(),
                }),
            ]
        }
        "key" => {
            let name = given.text("text")?.ok_or("key needs text")?;
            let system = if cfg!(target_os = "macos") {
                gpui::OperatingSystem::Mac
            } else {
                gpui::OperatingSystem::Linux
            };
            let key =
                Keystroke::parse_with_os(&name, system).map_err(|_| "There is no such key")?;
            window.dispatch_keystroke(key, cx);
            return Ok(());
        }
        "type" => {
            for c in given.text("text")?.ok_or("type needs text")?.chars() {
                let key = Keystroke {
                    modifiers,
                    key: c.to_lowercase().to_string(),
                    key_char: Some(c.to_string()),
                };
                window.dispatch_keystroke(key, cx);
            }
            return Ok(());
        }
        _ => {
            return Err(
                "action must be click, double_click, right_click, drag, scroll, move, key or type"
                    .into(),
            );
        }
    };
    for event in events {
        window.dispatch_event(event, cx);
    }
    Ok(())
}

impl Station {
    fn command(
        &mut self,
        tool: &str,
        given: &Given,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        match tool {
            "state" => {
                let mut state = self.summary();
                if given.truth("all")?.unwrap_or(false)
                    && let (Some(state), Value::Object(more)) =
                        (state.as_object_mut(), self.details())
                {
                    state.extend(more);
                }
                return Ok(state);
            }
            "measure" => return self.measure_command(given),
            "public_radios" => {
                self.load_shared();
                let wanted = given.text("find")?.unwrap_or_default();
                let count = given.whole("count")?.unwrap_or(20).max(1);
                return Ok(self.shared_json(&wanted, count));
            }
            "signals" => return self.signals(given),
            "recordings" => {
                let (action, file) = (given.text("action")?, given.text("file")?);
                let seconds = given.number("seconds")?;
                return self.playback_command(action.as_deref(), file.as_deref(), seconds);
            }
            "schedule" => {
                let mode = match given.text("mode")? {
                    Some(name) => Some(find("mode", &name, Mode::ALL, |m| m.label())?),
                    None => None,
                };
                let action = given.text("action")?;
                return self.schedule_command(
                    action.as_deref(),
                    given.whole("number")?,
                    (given.text("date")?, given.text("time")?),
                    given.whole("minutes")?,
                    given.number("frequency_hz")?,
                    mode,
                    given.text("record")?,
                    given.text("repeat")?,
                );
            }
            "rewind" => {
                let device = self.connected(given.text("radio")?)?;
                return match given.number("seconds_ago")? {
                    Some(seconds) => self.rewind_to_seconds(device, seconds),
                    None => Ok(self.rewind_state(device)),
                };
            }
            "themes" => {
                self.follow_themes();
                let offers: Vec<Value> = themes::offers()
                    .into_iter()
                    .map(|o| json!({"name": o.name, "author": o.author, "file": o.file}))
                    .collect();
                return Ok(json!({
                    "chosen": self.option("Theme"),
                    "signal_display": self.option("Signal display"),
                    "waterfall_colors": self.option("Colors"),
                    "themes": offers,
                    "folder": themes::folder(),
                    "problems": themes::problems(),
                }));
            }
            "card_design" => return self.card_command(given),
            "radio" => self.radio_command(given)?,
            "receiver" => {
                let at = match given.text("screen")? {
                    Some(name) => At::On(find("screen", &name, Screen::ALL, |s| s.label())?),
                    None => At::Main,
                };
                self.at(at, |s| s.receiver_command(given))?
            }
            "set" => {
                let values = given
                    .get("values", "an object", |v| v.as_object().cloned())?
                    .ok_or("set needs values")?;
                for (name, value) in &values {
                    self.set_by_name(name, value)?;
                }
            }
            "show" => self.show_command(given)?,
            "search" => {
                let text = given.text("text")?.unwrap_or_default();
                return self.search_command(&text, given.text("run")?, cx);
            }
            "window" => self.window_command(given)?,
            "satellite" => {
                if let Some(text) = given.text("find")? {
                    self.load_catalog();
                    self.follow_catalog();
                    let found = self.all_satellites(&text, Only::All);
                    let count = found.len();
                    let found: Vec<Value> = found
                        .iter()
                        .take(50)
                        .map(|e| {
                            json!({
                                "number": e.number, "name": e.name, "other_names": e.others, "bands": e.bands(),
                                "can_send": e.sends, "stands_still": e.fixed, "pictures": e.pictures,
                                "favorite": self.is_favorite(e.number),
                            })
                        })
                        .collect();
                    return Ok(json!({
                        "loading": self.catalog.is_loading(), "problem": self.catalog.problem, "found": count,
                        "satellites": found,
                    }));
                }
                if let Some(number) = given.whole("open")? {
                    let entry = self.entry_of(number)?;
                    self.open_entry(&entry);
                }
                if let Some(number) = given.whole("add")? {
                    let entry = self.entry_of(number)?;
                    if !self.is_favorite(entry.number) {
                        self.star_entry(&entry);
                    }
                }
                if let Some(name) = given.text("remove")? {
                    let all = SATELLITES.iter().enumerate();
                    let all = all.filter(|s| self.has_satellite(s.0));
                    let index = find("satellite", &name, all, |s| s.1.name)?.0;
                    self.star(index);
                }
                if let Some(name) = given.text("satellite")? {
                    let all = SATELLITES.iter().enumerate();
                    let found = find("satellite", &name, all, |s| s.1.name)?;
                    self.track(found.0);
                }
                if let Some(name) = given.text("listen")? {
                    self.show(Screen::Satellites);
                    if name.eq_ignore_ascii_case("none") {
                        self.leave_signal();
                    } else {
                        let all = SATELLITES[self.tracked].channels.iter();
                        let channel = find("signal", &name, all, |c| c.name)?;
                        self.listen_to_channel(channel);
                    }
                }
                if let Some(name) = given.text("go")? {
                    let goals = Self::qo100_goals().into_iter().map(|(n, p)| (n, Some(p)));
                    let goals = goals.chain([("Whole", None), ("Back", None)]);
                    let (name, goal) = find("part", &name, goals, |g| g.0)?;
                    self.on_qo100()?;
                    self.show(Screen::Satellites);
                    match goal {
                        Some(part) => self.go_to_segment(part),
                        None if name == "Back" => {
                            self.way_back()
                                .ok_or("The receiver did not come here from another frequency")?;
                            self.leave_qo100();
                            if crate::theme::desk() {
                                self.tablet.stop_listening();
                            }
                        }
                        None => self.show_transponder(),
                    }
                }
                if let Some(name) = given.text("send_as")? {
                    let kinds = [
                        ("Voice", Kind::Voice),
                        ("CW", Kind::Cw),
                        ("Digital", Kind::Digital),
                    ];
                    let kind = find("kind", &name, kinds, |k| k.0)?.1;
                    self.on_qo100()?;
                    self.set_kind(kind);
                }
                if let Some(hz) = given.number("move_send_hz")? {
                    if self.qo100_downlink().is_none() {
                        return Err("The receiver is not on the transponder of QO-100".into());
                    }
                    self.send_apart(hz);
                }
                if let Some(pass) = given.whole("pass")? {
                    if self.sky.pass(pass).is_none() {
                        return Err(format!("There is no pass {pass}"));
                    }
                    self.pass = pass;
                }
                match given.truth("record")? {
                    Some(record) => self.set_pass_recorded(self.pass, record),
                    None => {}
                }
                if given.truth("update")? == Some(true) {
                    self.update_orbits();
                }
            }
            "scan" => return self.scan_command(given),
            "propagation" => {
                if let Some(band) = given.text("listen")? {
                    let all = FREQUENCIES.iter().enumerate();
                    let found = find("band", &band, all, |f| f.1.0)?;
                    self.listen_to_beacons(found.0)?;
                }
                if let Some(name) = given.text("page")? {
                    let page = find("page", &name, propagation::PAGES, |p| p.0)?;
                    self.propagation.open = Some(page.1);
                }
                if given.truth("update")? == Some(true) {
                    self.update_propagation();
                }
                return Ok(self.propagation_state());
            }
            "log_contact" => {
                let call = given.text("call")?.filter(|c| !c.trim().is_empty());
                let mut entry = self.new_entry(&call.ok_or("log_contact needs a call")?);
                entry.set("RST_SENT", "59");
                entry.set("RST_RCVD", "59");
                fill(&mut entry, given)?;
                self.fill_own(&mut entry, given)?;
                let id = new_id();
                self.save_entry(&id, entry)?;
                return Ok(json!({"id": id, "contact": self.contact_by_id(&id).map(contact_json)}));
            }
            "contacts" => return self.find_contacts(given),
            "own_callsign" => return self.callsign_command(given),
            "contact" => return self.contact_command(given),
            "logbook" => return self.logbook_command(given, cx),
            "memory" => return self.memory_command(given),
            "transceiver" => {
                let mode = match given.text("mode")? {
                    Some(name) => Some(find("mode", &name, Mode::ALL, |m| m.label())?),
                    None => None,
                };
                let action = given.text("action")?;
                let frequency = given.number("frequency_hz")?;
                return self.transceiver_command(action.as_deref(), frequency, mode);
            }
            "sync" => {
                match given.text("action")?.as_deref() {
                    None | Some("state") => {}
                    Some("now") => self.sync_now()?,
                    Some("sign_in") => _ = self.sign_in()?,
                    Some("sign_out") => self.sign_out(),
                    Some(_) => return Err("action must be state, now, sign_in or sign_out".into()),
                }
                // What was set a moment ago may not have been noticed yet.
                self.follow_sync();
                return Ok(self.sync_state());
            }
            "error_log" => {
                match given.text("action")?.as_deref() {
                    None | Some("read") => {}
                    Some("reports") => return Ok(self.report_state()),
                    Some("delete_reports") => {
                        self.delete_reports();
                        return Ok(self.report_state());
                    }
                    Some("test") => self.send_test_report()?,
                    Some(_) => {
                        return Err("action must be read, reports, test or delete_reports".into());
                    }
                }
                let count = given.whole("count")?.unwrap_or(50);
                let (level, search) = (given.text("level")?, given.text("search")?);
                return self.log_state(count, level.as_deref(), search.as_deref());
            }
            "update" => {
                match given.text("action")?.as_deref() {
                    None | Some("state") => {}
                    Some("look") => self.look_for_update()?,
                    Some("install") => self.install_update()?,
                    Some("restart") => self.restart_updated()?,
                    Some(_) => return Err("action must be state, look, install or restart".into()),
                }
                return Ok(self.update_state());
            }
            _ => {}
        }
        Ok(Value::Null)
    }

    fn on_qo100(&self) -> Result<(), String> {
        if !qo100::is_it(self.tracked) {
            return Err("Follow QO-100 first, with satellite".into());
        }
        match self.receiver() {
            Some(_) => Ok(()),
            None => Err("There is no receiver".into()),
        }
    }

    fn scan_command(&mut self, given: &Given) -> Result<Value, String> {
        let (from, to) = (given.number("from_mhz")?, given.number("to_mhz")?);
        let step = given.number("step_khz")?.map(|khz| format!("{khz} kHz"));
        let mode = given.text("mode")?;
        let band = from.is_some() || to.is_some() || step.is_some() || mode.is_some();
        let memories = given.truth("memories")?;
        if band && memories == Some(true) {
            return Err("Either a band or the memories can be scanned".into());
        }
        let texts = [(scan::FROM, from), (scan::TO, to)];
        for (name, mhz) in texts {
            if let Some(mhz) = mhz {
                self.set_by_name(name, &mhz.to_string().into())?;
            }
        }
        let place = match memories {
            Some(true) => Some("Memories".to_string()),
            None if !band => None,
            _ => Some("Band".into()),
        };
        for (name, value) in [("Scan step", step), ("Scan mode", mode), ("Scan", place)] {
            if let Some(value) = value {
                self.set_by_name(name, &value.into())?;
            }
        }
        for (name, skipped) in [("skip_hz", true), ("unskip_hz", false)] {
            if let Some(hz) = given.number(name)? {
                self.skip(hz.round(), skipped);
            }
        }
        match given.text("action")?.as_deref() {
            None | Some("state") => {}
            Some("start") => {
                if let Some(wanted) = given.text("radio")? {
                    let device = self.connected(Some(wanted))?;
                    self.select_radio(device)?;
                }
                self.start_scan()?
            }
            Some("stop") => self.stop_scan(),
            Some("go_on") => self.scan_on(),
            Some("clear") => self.scan.found.clear(),
            Some(_) => return Err("action must be state, start, stop, go_on or clear".into()),
        }
        Ok(self.scan_state())
    }

    fn find_contacts(&self, given: &Given) -> Result<Value, String> {
        if let Some(problem) = self.records.problem().filter(|_| self.contacts.is_empty()) {
            return Err(problem);
        }
        let text = |name| Ok::<_, String>(given.text(name)?.unwrap_or_default());
        let (search, id, from, to) = (
            text("search")?.trim().to_uppercase(),
            text("id")?,
            text("from")?,
            text("to")?,
        );
        let card = match given.text("card")? {
            Some(name) => Some(find("card", &name, Card::ALL, |c| c.label())?.label()),
            None => None,
        };
        let own = given.text("own_callsign")?.map(|c| c.trim().to_uppercase());
        let found: Vec<&Contact> = self
            .contacts
            .iter()
            .filter(|c| {
                c.words.contains(&search)
                    && (id.is_empty() || c.id == id)
                    && c.date >= from
                    && (to.is_empty() || c.date <= to)
                    && card.is_none_or(|card| c.card == card)
                    && own.as_ref().is_none_or(|own| c.own == *own)
            })
            .collect();
        let limit = given.whole("limit")?.unwrap_or(50).clamp(1, 1000);
        let fields = given.truth("fields")?.unwrap_or(false);
        let some: Vec<Value> = found
            .iter()
            .skip(given.whole("skip")?.unwrap_or(0))
            .take(limit)
            .map(|c| {
                let mut contact = contact_json(c);
                if let Some(entry) = self.entry(&c.id).filter(|_| fields) {
                    contact["fields"] = json!(entry.fields);
                }
                contact
            })
            .collect();
        Ok(json!({"found": found.len(), "in_logbook": self.contacts.len(), "contacts": some}))
    }

    /// The own callsign that was given for a contact, with its place if it is known.
    fn fill_own(&self, entry: &mut Entry, given: &Given) -> Result<(), String> {
        let Some(call) = given.text("own_callsign")? else {
            return Ok(());
        };
        let call = call.trim().to_uppercase();
        if call != entry.get("STATION_CALLSIGN").to_uppercase() {
            entry.set("STATION_CALLSIGN", &call);
            if let Some(grid) = self.grid_of_own(&call) {
                entry.set("MY_GRIDSQUARE", &grid);
            }
        }
        Ok(())
    }

    fn callsign_command(&mut self, given: &Given) -> Result<Value, String> {
        let call = given.text("callsign")?;
        let call = || call.clone().ok_or("Which callsign?".to_string());
        let mut texts = Vec::new();
        for (argument, name) in [
            ("new_callsign", "Callsign"),
            ("grid", "Grid locator"),
            ("height_m", "Height, m"),
            ("city_and_country", cards::OWN[1].0),
            ("power", cards::OWN[2].0),
            ("antenna", cards::OWN[3].0),
        ] {
            if let Some(text) = given.text(argument)? {
                texts.push((name, text));
            }
        }
        // Before anything is changed.
        let wrong = |t: &&(&str, String)| {
            t.0 == "Grid locator" && !t.1.is_empty() && Location::from_grid(&t.1).is_none()
        };
        if let Some((_, grid)) = texts.iter().find(wrong) {
            return Err(format!(
                "{grid} is no grid locator, which looks like JO40 or JO40ab"
            ));
        }
        let before = match given.text("action")?.as_deref() {
            None | Some("list") => return Ok(self.callsigns_state()),
            Some("use") => {
                let id = self.own_named(&call()?)?;
                self.use_callsign(&id);
                return Ok(self.callsigns_state());
            }
            Some("remove") => {
                let id = self.own_named(&call()?)?;
                self.remove_callsign(&id)?;
                return Ok(self.callsigns_state());
            }
            Some("add") => {
                texts.retain(|t| t.0 != "Callsign");
                self.add_callsign(&call()?)?
            }
            Some("set") => {
                let id = self.own_named(&call()?)?;
                let all = self.own_callsigns();
                let before = all.iter().find(|o| self.is_in_use(o)).map(|o| o.id.clone());
                self.use_callsign(&id);
                before.unwrap_or(id)
            }
            Some(_) => return Err("action must be list, use, add, set or remove".into()),
        };
        for (name, text) in texts {
            self.set_by_name(name, &text.into())?;
        }
        // Changing one is not using it.
        self.use_callsign(&before);
        self.list_logged();
        Ok(self.callsigns_state())
    }

    fn contact_command(&mut self, given: &Given) -> Result<Value, String> {
        let id = given.text("id")?.ok_or("contact needs an id")?;
        let place = self.contacts.iter().position(|c| c.id == id);
        let place = place.ok_or(format!("There is no contact with the id \"{id}\""))?;
        match given.text("action")?.as_deref() {
            None | Some("set") => {
                let mut entry = self.entry(&id).ok_or("The contact is gone")?;
                fill(&mut entry, given)?;
                self.fill_own(&mut entry, given)?;
                self.save_entry(&id, entry)?;
                Ok(json!({"id": id, "contact": self.contact_by_id(&id).map(contact_json)}))
            }
            Some("delete") => self.delete_contact(&id).map(Value::from),
            Some("select") => {
                self.contact = place;
                Ok(Value::Null)
            }
            Some("save_card") => Ok(json!({"file": self.save_card(&id)?})),
            Some(_) => Err("action must be set, delete, select or save_card".into()),
        }
    }

    fn logbook_command(&mut self, given: &Given, cx: &mut Context<Self>) -> Result<Value, String> {
        let done = match given.text("action")?.as_deref() {
            Some("import") => match (given.text("file")?, given.text("adif")?) {
                (Some(file), None) => self.import_file(std::path::Path::new(&file))?,
                (None, Some(text)) => self.import(text.as_bytes())?,
                _ => return Err("import needs either file or adif".into()),
            },
            // Always a new file in one folder: whoever can connect must not be able to replace other files.
            Some(action @ ("export" | "backup")) => {
                let name = if action == "export" {
                    "Logbook"
                } else {
                    "Logbook backup"
                };
                let own = given.text("own_callsign")?;
                let own = own.map(|c| c.trim().to_uppercase());
                if action == "backup" && own.is_some() {
                    return Err("A backup always has all contacts".into());
                }
                let (done, path) = self.backup(name, own.as_deref())?;
                return Ok(json!({"done": done, "file": path}));
            }
            Some("save_cards") => self.save_cards(cx)?,
            Some("print_cards") => self.print_cards(cx)?,
            Some("mark_cards") => self.mark_cards()?,
            _ => {
                return Err(
                    "action must be import, export, backup, save_cards, print_cards or mark_cards"
                        .into(),
                );
            }
        };
        Ok(json!({"done": done, "in_logbook": self.contacts.len()}))
    }

    fn memory_command(&mut self, given: &Given) -> Result<Value, String> {
        let action = given.text("action")?.unwrap_or_default();
        let name = given.text("name")?;
        let mode = match given.text("mode")? {
            Some(name) => Some(find("mode", &name, Mode::ALL, |m| m.label())?),
            None => None,
        };
        let group = match given.text("group")? {
            Some(name) => Some(find("group", &name, GROUPS.into_iter().skip(1), |g| g)?),
            None => None,
        };
        let frequency = given.number("frequency_hz")?;
        if frequency.is_some_and(|hz| !(1.0..=1e12).contains(&hz)) {
            return Err("frequency_hz is not possible".into());
        }
        if action == "add" {
            let tuned = self.receiver().map(|r| (r.frequency, r.mode));
            let frequency = frequency.or(tuned.map(|t| t.0));
            let mode = mode.or(tuned.map(|t| t.1));
            let (Some(frequency), Some(mode)) = (frequency, mode) else {
                return Err("There is no receiver, so frequency_hz and mode are needed".into());
            };
            let new = self.add_memory(name.as_deref(), frequency, mode, group.unwrap_or("Other"));
            return Ok(memory_json(&new?));
        }
        let id = given.text("id")?.ok_or("memory needs an id")?;
        let place = self.memories.iter().position(|m| m.id == id);
        let place = place.ok_or(format!("There is no memory with the id \"{id}\""))?;
        match action.as_str() {
            "set" => {
                let mut memory = self.memories[place].clone();
                memory.name = name.unwrap_or(memory.name);
                memory.frequency = frequency.unwrap_or(memory.frequency);
                memory.mode = mode.unwrap_or(memory.mode);
                memory.group = group.map_or(memory.group, String::from);
                self.change_memory(&memory)?;
                Ok(memory_json(&memory))
            }
            "tune" => {
                self.select_memory(place);
                Ok(Value::Null)
            }
            "delete" => self.delete_memory(&id).map(Value::from),
            _ => Err("action must be add, set, tune or delete".into()),
        }
    }

    /// Finds a connected radio by its id or address.
    pub fn connected(&self, wanted: Option<String>) -> Result<usize, String> {
        match wanted {
            None => self
                .current()
                .map(|r| r.device)
                .ok_or("No radio is connected".into()),
            Some(wanted) => self
                .radios
                .iter()
                .map(|r| r.device)
                .find(|d| {
                    d.to_string() == wanted
                        || config::is_same(self.address(*d), &wanted)
                        || (wanted == "usb" && usb::is_address(self.address(*d)))
                })
                .ok_or(format!("The radio \"{wanted}\" is not connected")),
        }
    }

    /// Whether there is a radio with this id. Those with made-up signals are only there if they were asked for.
    fn offered(&self, device: usize) -> bool {
        device != PLAYED
            && DEVICES
                .get(device)
                .is_some_and(|d| self.samples || d.sample.is_none())
    }

    fn radio_command(&mut self, given: &Given) -> Result<(), String> {
        let wanted = given.text("radio")?;
        let action = given.text("action")?;
        let address = given.text("address")?;
        if action.as_deref() == Some("connect") {
            let wanted = wanted.ok_or("connect needs a radio")?;
            let before = self.radios.len();
            if self.connected(Some(wanted.clone())).is_ok() {
                // Nothing to do.
            } else if let Some(device) = wanted.parse::<usize>().ok().filter(|d| self.offered(*d)) {
                if DEVICES[device].sample.is_none() && self.address(device).is_empty() {
                    return Err(format!("Radio {device} has no address yet"));
                }
                self.connect(device);
            } else if wanted.starts_with("http") && wanted.contains("://") {
                return Err(WEB_PAGE.into());
            } else if spyserver::is_address(&wanted) {
                self.connect_shared(&wanted);
            } else if wanted == "usb" || usb::is_address(&wanted) || wanted.contains(':') {
                self.look_for_sticks();
                let address = if wanted == "usb" {
                    let first = self.sticks.first().ok_or("No stick is plugged in")?;
                    first.address.clone()
                } else {
                    wanted
                };
                self.connect_address(&address);
            } else {
                return Err(format!(
                    "\"{wanted}\" is no id from state, no usb address, no host:port and no sdr://host:port"
                ));
            }
            // Connecting the first real radio removes the sample radios, so there may even be fewer than before.
            if self.radios.len() == before && self.notice.is_none() && before >= 4 {
                return Err("Four radios are connected already".into());
            }
            return Ok(());
        }
        if action.as_deref() == Some("change_address") {
            let new = address.ok_or("change_address needs an address")?;
            let wanted = wanted.ok_or("change_address needs a radio")?;
            let known = wanted.parse::<usize>().ok().filter(|d| self.offered(*d));
            let old = known.map_or(wanted, |d| self.address(d).to_string());
            return Ok(self.change_address(&old, &new)?);
        }
        let device = self.connected(wanted)?;
        let correction = (
            given.number("correction_ppm")?,
            given.number("calibrate_hz")?,
        );
        if correction != (None, None)
            && self
                .radio(device)
                .is_some_and(|r| r.is_sample() || r.is_recording())
        {
            return Err("Only a real radio can be corrected".into());
        }
        if let Some(ppm) = correction.0 {
            if ppm.abs() > MAX_CORRECTION {
                return Err("correction_ppm must be -200 to 200".into());
            }
            self.set_correction(device, ppm);
        }
        if let Some(known) = correction.1 {
            if self.receiver().is_none_or(|r| r.device != device) {
                return Err("The selected receiver is on another radio".into());
            }
            self.calibrate(known)?;
        }
        match action.as_deref() {
            None => {}
            Some("disconnect") => {
                self.disconnect(device);
                return Ok(());
            }
            Some("start") => self.set_running(device, true),
            Some("stop") => self.set_running(device, false),
            Some(_) => {
                return Err(
                    "action must be connect, disconnect, start, stop or change_address".into(),
                );
            }
        }
        let (gain, center, span) = (
            given.percent("gain")?,
            given.number("center_hz")?,
            given.number("span_hz")?,
        );
        if gain.is_some() && self.radio(device).is_some_and(Radio::is_led_by_others) {
            return Err(
                "The gain of this radio is in the hands of its owner or of another listener".into(),
            );
        }
        if let Some(radio) = self.radio_mut(device) {
            radio.gain = gain.unwrap_or(radio.gain);
            if let Some(span) = span {
                radio.span = span.clamp(SPANS[0], radio.rate());
            }
            radio.fit();
        }
        if let Some(center) = center {
            if self.is_on("Center lock") {
                return Err("The center is locked, see the switch Center lock".into());
            }
            let range = self.radio(device).and_then(|r| r.range());
            if let Some((low, high)) = range.filter(|(low, high)| !(*low..=*high).contains(&center))
            {
                return Err(format!(
                    "This radio receives {} to {} MHz",
                    low / 1e6,
                    high / 1e6
                ));
            }
            self.show_center(device, center, 1.0);
        }
        self.sync();
        Ok(())
    }

    fn receiver_command(&mut self, given: &Given) -> Result<(), String> {
        let action = given.text("action")?;
        let frequency = given.number("frequency_hz")?;
        let frequency = frequency.map(|hz| self.at_radio(hz));
        let mode = match given.text("mode")? {
            Some(name) => Some(find("mode", &name, Mode::ALL, |m| m.label())?),
            None => None,
        };
        let output = match given.text("output")? {
            Some(name) => Some(find("output", &name, OUTPUTS.into_iter().enumerate(), |o| o.1)?.0),
            None => None,
        };
        let (width, volume, squelch, muted) = (
            given.number("width_khz")?,
            given.percent("volume")?,
            given.percent("squelch")?,
            given.truth("muted")?,
        );
        match action.as_deref() {
            None | Some("set" | "close") => {
                let index = match given.whole("receiver")? {
                    Some(number) => number.wrapping_sub(1),
                    None => self.selected(),
                };
                if index >= self.receivers.len() {
                    return Err(format!("There are {} receivers", self.receivers.len()));
                }
                if action.as_deref() == Some("close") {
                    self.close_receiver(index);
                    return Ok(());
                }
                self.select(index);
            }
            Some("add") => {
                let device = self.connected(given.text("radio")?)?;
                if self.receivers.len() >= MAX_RECEIVERS {
                    return Err(format!("There are {MAX_RECEIVERS} receivers already"));
                }
                let frequency = frequency
                    .or(self.radio(device).map(|r| r.center))
                    .unwrap_or_default();
                self.add_receiver(device, frequency);
            }
            Some(_) => return Err("action must be add, close or set".into()),
        }
        // First, because leaving QO-100 brings back the mode from before.
        if let Some(frequency) = frequency {
            self.tune(frequency);
            if self
                .receiver()
                .is_some_and(|r| r.frequency != frequency.round())
            {
                let reason = self.notice.as_ref().map(|n| n.0.clone());
                return Err(reason.unwrap_or("The frequency was not set".into()));
            }
        }
        if let Some(mode) = mode {
            self.set_mode(mode);
        }
        if let Some(rx) = self.receiver_mut() {
            if let Some(width) = width {
                rx.width = width.clamp(0.2, rx.mode.widest());
            }
            rx.volume = volume.unwrap_or(rx.volume);
            rx.squelch = squelch.unwrap_or(rx.squelch);
            if let Some(muted) = muted {
                rx.set_muted(muted);
            }
        }
        if let Some(output) = output {
            self.set_output(self.selected(), output);
        }
        self.sync();
        Ok(())
    }

    fn set_by_name(&mut self, name: &str, value: &Value) -> Result<(), String> {
        let same = |known: &&'static str| known.eq_ignore_ascii_case(name);
        let options: Vec<&'static str> = self.options.keys().copied().collect();
        if let Some(switch) = switches().find(same) {
            let on = value
                .as_bool()
                .ok_or_else(|| format!("{switch} must be true or false"))?;
            if self.is_on(switch) != on {
                self.toggle(switch);
            }
            if self.is_on(switch) != on {
                let reason = self.notice.as_ref().map(|n| n.0.clone());
                return Err(reason.unwrap_or(format!("{switch} did not change")));
            }
        } else if let Some(option) = options.into_iter().chain(["Colors"]).find(same) {
            let wanted = value
                .as_str()
                .ok_or_else(|| format!("{option} must be text"))?;
            let choices = Self::entries(option).into_iter();
            let chosen = find(&format!("choice of {option}"), wanted, choices, |c| c)?;
            self.set_option(option, chosen);
        } else if let Some((name, slider)) =
            SLIDERS.into_iter().find(|s| s.0.eq_ignore_ascii_case(name))
        {
            let value = value
                .as_f64()
                .filter(|v| (0.0..=100.0).contains(v))
                .ok_or_else(|| format!("{name} must be a number from 0 to 100"))?;
            self.set_value(slider, value as f32);
        } else if let Some((name, labels)) = CHOICES.iter().find(|c| c.0.eq_ignore_ascii_case(name))
        {
            let wanted = value
                .as_str()
                .ok_or_else(|| format!("{name} must be text"))?;
            let labels = labels.iter().enumerate();
            let chosen = find(&format!("choice of {name}"), wanted, labels, |l| l.1)?;
            self.choices.insert(name, chosen.0);
            self.unsaved = true;
            self.sync();
        } else if name.eq_ignore_ascii_case("Step, kHz") {
            self.unsaved = true;
            self.step = value
                .as_f64()
                .filter(|v| (0.01..=1000.0).contains(v))
                .ok_or("The step must be 0.01 to 1000 kHz")?
                * 1e3;
        } else if let Some(kind) = [sound::SPEAKER, sound::MICROPHONE].into_iter().find(same) {
            let wanted = value
                .as_str()
                .ok_or_else(|| format!("{kind} must be text"))?;
            self.choose_by_name(kind, wanted)?;
        } else if let Some(field) = self.texts.keys().copied().find(same) {
            if cards::TYPED.contains(&field) {
                return Err("Use card_design for what is on a card".into());
            }
            if [own::NEW, own::OF_CONTACT].contains(&field) {
                return Err(
                    "Use own_callsign to add one, and contact for that of a contact".into(),
                );
            }
            if [sound::SPEAKER_NAME, sound::MICROPHONE_NAME].contains(&field) {
                return Err("Set Speaker or Microphone instead".into());
            }
            if ADDRESSES.contains(&field) {
                return Err("Use radio with action=connect for addresses".into());
            }
            let text = value
                .as_str()
                .ok_or_else(|| format!("{field} must be text"))?;
            if field == "Grid locator" && !text.is_empty() && Location::from_grid(text).is_none() {
                return Err(format!(
                    "{text} is no grid locator, which looks like JO40 or JO40ab"
                ));
            }
            let text = match field {
                "Callsign" | "Grid locator" => text.to_uppercase(),
                qo100::LNB if qo100::lnb(text).is_none() => {
                    return Err("The LNB must be 4500 to 10488 MHz, usually 9750".into());
                }
                _ => text.to_string(),
            };
            self.texts.insert(field, text);
            self.unsaved = true;
        } else {
            return Err(format!(
                "There is nothing named \"{name}\"; state with all=true lists the names"
            ));
        }
        Ok(())
    }

    fn card_command(&mut self, given: &Given) -> Result<Value, String> {
        let problems = self.reload_cards();
        let used = self.card_design();
        let name = given.text("name")?.unwrap_or(used.name.clone());
        let (new, text) = (given.text("new_name")?, given.text("design")?);
        let from = given.text("from")?;
        let named = |name: &str| find("card design", name, card::designs(), |d| d.name.as_str());
        match given.text("action")?.as_deref() {
            None | Some("list") => {
                let designs: Vec<Value> = card::designs()
                    .iter()
                    .map(|d| json!({"name": d.name, "own": !d.is_built_in()}))
                    .collect();
                let fields: Vec<&str> = card::FIELDS.iter().map(|f| f.0).collect();
                let fonts: Vec<&str> = card::FONTS.iter().map(|f| f.0).collect();
                return Ok(json!({
                    "chosen": used.name,
                    "designs": designs,
                    "fields": fields,
                    "fonts": fonts,
                    "folder": card::folder(),
                    "problems": problems,
                }));
            }
            Some("get") => {
                let design = named(&name)?;
                return Ok(json!({"name": design.name, "design": design.write_short()}));
            }
            Some("save") => {
                let text = text.ok_or("save needs design")?;
                let from = from.map(|name| named(&name)).transpose()?;
                let design = Design::read_with_pictures(&text, from.as_deref())?;
                self.take_design(design)?;
            }
            Some("rename") => {
                let new = new.ok_or("rename needs new_name")?;
                self.choose_card(&named(&name)?.name);
                self.rename_design(&new)?;
                self.fill_card_fields();
            }
            Some("delete") => {
                let name = named(&name)?.name.clone();
                self.delete_design(&name)?;
            }
            Some(_) => return Err("action must be list, get, save, rename or delete".into()),
        }
        Ok(json!({"chosen": self.card_design().name}))
    }

    fn show_command(&mut self, given: &Given) -> Result<(), String> {
        if let Some(name) = given.text("screen")? {
            self.show(find("screen", &name, Screen::ALL, |s| s.label())?);
        }
        if let Some(name) = given.text("page")? {
            self.open_settings(find("page", &name, PAGES, |p| p)?);
        }
        let window = given.text("window")?;
        let edits = window.as_deref() == Some("card editor");
        if edits {
            self.show(Screen::Cards);
            self.open_card_editor();
        }
        if let Some(name) = window.filter(|_| !edits) {
            let all = [
                ("radios", Some(Dialog::Radios)),
                ("settings", Some(Dialog::Settings)),
                ("recordings", Some(Dialog::Recordings)),
                ("schedule", Some(Dialog::Schedule)),
                ("layouts", Some(Dialog::Layouts)),
                ("reports", Some(Dialog::Reports)),
                ("none", None),
            ];
            self.dialog = find("window", &name, all, |w| w.0)?.1;
            self.close_card_editor();
            if self.dialog.is_none() {
                self.tablet.leave();
            }
            self.menu = None;
            self.popup = None;
            if self.dialog == Some(Dialog::Schedule) {
                self.show_schedule();
            }
        }
        if let Some(name) = given.text("layout")? {
            if self.use_layout(&name).is_err() {
                self.arrange(find("layout", &name, LAYOUTS, |l| l.0)?.1);
            }
        }
        if let Some(name) = given.text("save_layout")? {
            self.save_layout(&name)?;
        }
        if let Some(name) = given.text("delete_layout")? {
            self.delete_layout(&name)?;
        }
        if let Some(wanted) = given.text("maximize")? {
            self.maximized = match wanted.as_str() {
                "none" => None,
                _ => Some(self.connected(Some(wanted))?),
            };
        }
        Ok(())
    }

    fn window_command(&mut self, given: &Given) -> Result<(), String> {
        let name = given.text("window")?.ok_or("window needs a window")?;
        let module = Module::from_key(&name.to_lowercase())
            .filter(|m| self.exists(*m))
            .ok_or("There is no such part")?;
        let monitor = match given.whole("monitor")? {
            Some(number) => {
                let all = self.monitors.len();
                let found = number.checked_sub(1).and_then(|n| self.monitors.get(n));
                Some(found.ok_or(format!("There are {all} monitors"))?.0.clone())
            }
            None => None,
        };
        let full = self
            .config
            .windows
            .get(&module.key())
            .is_some_and(|p| p.full);
        match given.text("action")?.as_deref() {
            Some("out") if monitor.is_some() => self.place_window(module, full, monitor),
            Some("out") => self.take_out(module),
            Some("back") => self.put_back(module),
            Some("full") if full && monitor.is_none() => {}
            Some("full") => self.place_window(module, true, monitor),
            Some("normal") if !full => {}
            Some("normal") => self.place_window(module, false, None),
            _ => return Err("action must be out, back, full or normal".into()),
        }
        Ok(())
    }

    /// What changes most: radios, receivers and what is on the screen.
    fn summary(&self) -> Value {
        let radios: Vec<Value> = self
            .radios
            .iter()
            .map(|r| {
                json!({
                    "id": r.device,
                    "name": r.name(),
                    "address": self.address(r.device),
                    "sample": r.is_sample(),
                    "running": r.running,
                    "status": r.info(),
                    "center_hz": r.center,
                    "span_hz": r.span,
                    "gain": r.gain,
                    "correction_ppm": self.correction(r.device),
                    "heard_seconds_ago": r.seconds_ago().map(f64::round),
                    "range_hz": r.range().map(|(low, high)| [low, high]),
                })
            })
            .collect();
        let receivers: Vec<Value> = self
            .receivers
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let level = self.level(r);
                json!({
                    "receiver": i + 1,
                    "selected": i == self.selected(),
                    "screens": self.screens_of(i),
                    "heard": self.is_audible(r),
                    "left_behind": self.left(r.device).is_some_and(|l| l.id == r.id),
                    "radio": r.device,
                    "frequency_hz": r.frequency,
                    "doppler_hz": r.shift,
                    "mode": r.mode.label(),
                    "width_khz": r.width,
                    "volume": r.volume,
                    "squelch": r.squelch,
                    "output": OUTPUTS[r.output],
                    "muted": r.muted,
                    "level_db": level.map(|l| tenth(l.0)),
                    "above_noise_db": level.map(|l| tenth(l.1)),
                })
            })
            .collect();
        let recordings: Vec<Value> = self
            .recordings()
            .map(|(what, radio, file)| {
                json!({
                    "what": what, "radio": radio, "file": file.path, "seconds": file.seconds.round(),
                    "parts_lost": file.lost,
                })
            })
            .collect();
        let layout = LAYOUTS.iter().find(|l| l.1 == self.layout).map(|l| l.0);
        json!({
            "version": crate::VERSION,
            "radios": radios,
            "receivers": receivers,
            "recordings": recordings,
            "playing": self.playback_state(),
            "schedule": self.schedule_state(),
            "sstv": self.picture_state(),
            "transceiver": self.transceiver_state(),
            "screen": self.screen.label(),
            "card_editor": self.cards.open,
            "window": self.opened().map(|d| match d {
                Dialog::Radios => "radios",
                Dialog::Settings => "settings",
                Dialog::Recordings => "recordings",
                Dialog::Schedule => "schedule",
                Dialog::Layouts => "layouts",
                Dialog::Question => "question",
                Dialog::Reports => "reports",
                Dialog::ReportsOff => "reports are off",
            }),
            "layout": layout,
            "saved_layouts": self.config.layouts.keys().collect::<Vec<_>>(),
            "maximized": self.maximized,
            "own_windows": self.config.windows.keys().collect::<Vec<_>>(),
            "question": self.question.as_ref().map(|_| self.question_text().0),
            "test_transmission": self.test_state(),
            "qo100": self.seen_at(At::On(Screen::Satellites), Self::transponder_state),
            "message": self.notice.as_ref().map(|n| n.0.as_str()),
            "sound": self.audio_error.as_deref().unwrap_or("ok"),
            "sound_output": self.sound_state(),
        })
    }

    fn details(&self) -> Value {
        let switches: Map<String, Value> = switches()
            .map(|name| (name.into(), self.is_on(name).into()))
            .collect();
        let options: Map<String, Value> = self
            .options
            .keys()
            .copied()
            .chain(["Colors"])
            .map(|name| {
                let choices = Self::entries(name);
                (
                    name.to_string(),
                    json!({"value": self.option(name), "choices": choices}),
                )
            })
            .chain(CHOICES.iter().map(|(name, labels)| {
                let value = labels[self.choice(name)];
                (name.to_string(), json!({"value": value, "choices": labels}))
            }))
            .collect();
        let sliders: Map<String, Value> = SLIDERS
            .into_iter()
            .map(|(name, slider)| (name.into(), self.value(slider).into()))
            .collect();
        let mut texts = self.texts.clone();
        texts.retain(|name, _| !cards::TYPED.contains(name));
        // Where somebody lives is nothing for a report.
        texts.remove(crate::address::FIND);
        for name in sync::SECRETS {
            if let Some(text) = texts.get_mut(name).filter(|t| !t.is_empty()) {
                *text = "(set)".into();
            }
        }
        let known: Vec<Value> = DEVICES
            .iter()
            .enumerate()
            .filter(|(i, d)| self.offered(*i) && (d.sample.is_some() || !self.address(*i).is_empty()))
            .map(|(i, d)| json!({"id": i, "name": d.name, "address": self.address(i), "sample": d.sample.is_some()}))
            .collect();
        let sticks: Vec<Value> = sticks()
            .into_iter()
            .map(|s| json!({"name": s.name, "address": s.address}))
            .collect();
        let memories: Vec<Value> = self.memories.iter().map(memory_json).collect();
        let contacts: Vec<Value> = self.contacts.iter().take(20).map(contact_json).collect();
        let now = now();
        let passes: Vec<Value> = self
            .sky
            .passes(now)
            .map(|p| {
                json!({
                    "pass": p.number, "satellite": p.satellite().name, "rises_utc": utc(p.rise), "starts_in_s": (p.rise - now).round(),
                    "ends_in_s": (p.set - now).round(), "highest_degrees": p.highest.round(),
                    "record": self.will_record(p),
                })
            })
            .collect();
        let satellites: Vec<Value> = SATELLITES
            .iter()
            .enumerate()
            .map(|(i, s)| self.satellite_state(i, s, now))
            .collect();
        let location = self.sky.home().map(
            |h| json!({"latitude": h.latitude, "longitude": h.longitude, "height_m": h.height}),
        );
        let parts: Vec<Value> = self
            .modules()
            .into_iter()
            .map(|m| {
                let place = self.config.windows.get(&m.key());
                let monitor = place.and_then(|p| {
                    let found = self.monitors.iter().position(|o| o.0 == p.monitor);
                    found.map(|i| i + 1)
                });
                json!({
                    "window": m.key(), "title": self.window_title(m), "own": place.is_some(),
                    "full": place.is_some_and(|p| p.full), "monitor": monitor,
                })
            })
            .collect();
        let monitors: Vec<Value> = self
            .monitors
            .iter()
            .enumerate()
            .map(|(i, (_, b))| {
                let [x, y, w, h] =
                    [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from);
                json!({"monitor": i + 1, "x": x, "y": y, "width": w, "height": h})
            })
            .collect();
        json!({
            "parts": parts,
            "monitors": monitors,
            "switches": switches,
            "options": options,
            "sliders": sliders,
            "step_khz": self.step / 1e3,
            "texts": texts,
            "known_radios": known,
            "plugged_in": sticks,
            "settings_pages": PAGES,
            "history_hz": self.history.iter().map(|h| h.0).collect::<Vec<_>>(),
            "memories": memories,
            "own_callsigns": self.callsigns_state(),
            "contacts_in_logbook": self.contacts.len(),
            "latest_contacts": contacts,
            "saved_pictures": self.saved_pictures(),
            "logbook_problem": self.records.problem(),
            "passes": passes,
            "satellites": satellites,
            "location": location,
            "loading_orbits": self.sky.is_loading(),
            "followed_satellite": SATELLITES[self.tracked].name,
        })
    }

    fn propagation_state(&self) -> Value {
        let now = now();
        let p = &self.propagation;
        let (title, text) = self.conditions(now);
        let openings = p.openings(now);
        let bands: Vec<Value> = openings.map_or(Vec::new(), |o| {
            let bands = BANDS.iter().zip(&o.bands);
            bands
                .map(|(band, o)| {
                    json!({
                        "band": band.name, "condition": o.condition().label(), "reports": o.count,
                        "farthest_km": o.farthest(), "fields_reached": o.heard.len(),
                    })
                })
                .collect()
        });
        let broadcast: Vec<Value> = openings.map_or(Vec::new(), |o| {
            let state = |b: &(&str, f64, f64, usize)| {
                let condition = o.bands[b.3].condition().label();
                json!({"band": b.0, "from_mhz": b.1, "to_mhz": b.2, "condition": condition})
            };
            BROADCAST.iter().map(state).collect()
        });
        let beacons: Vec<Value> = FREQUENCIES
            .iter()
            .enumerate()
            .map(|(i, (band, hz))| {
                let b = beacons::sending(i, now);
                json!({
                    "band": band, "frequency_hz": hz, "call": b.call, "place": b.place, "on_the_air": b.active,
                    "radio_reaches_it": self.reaches(*hz),
                })
            })
            .collect();
        let (flux, spots) = p.sun_now(now);
        let kp = p.kp_now(now);
        let scales = p.scales(now);
        let [reports, noaa] = p.times();
        json!({
            "verdict": title,
            "explanation": text,
            "around": openings.map(|o| o.name()),
            "bands": bands,
            "broadcast_bands": broadcast,
            "beacons_now": beacons,
            "next_beacon_in_s": beacons::remaining(now).round(),
            "solar_flux": flux,
            "sunspots": spots,
            "kp": kp,
            "magnetic_field": kp.map(space::field),
            "highest_kp_next_24_h": p.kp_ahead(now),
            "radio_blackout_0_to_5": scales.map(|s| s.blackout),
            "radiation_storm_0_to_5": scales.map(|s| s.radiation),
            "magnetic_storm_0_to_5": scales.map(|s| s.storm),
            "reports_loaded_utc": reports.map(utc),
            "noaa_loaded_utc": noaa.map(utc),
            "loading": p.is_loading(),
        })
    }

    /// A satellite of the whole list.
    fn entry_of(&self, number: usize) -> Result<Arc<catalog::Entry>, String> {
        let found = self.all_satellites(&number.to_string(), Only::All);
        let entry = found.into_iter().find(|e| e.number == number as u64);
        entry.ok_or("Nothing is known about this number. Look with find first".into())
    }

    fn satellite_state(&self, index: usize, satellite: &Satellite, now: f64) -> Value {
        let at = self.sky.at(index, now);
        let view = self.sky.view(index, now);
        let outlook = match self.sky.outlook(index, now) {
            Outlook::NoData => "no orbit data",
            Outlook::NoLocation => "the location of the station is missing",
            Outlook::Fixed(true) => "always in view",
            Outlook::Fixed(false) => "never in view",
            Outlook::Pass(p) if p.rise <= now => "in view",
            Outlook::Pass(_) => "rises later, see passes",
            Outlook::Never => "no pass within ten days",
        };
        let converter = match index == self.tracked {
            true => self.converter(),
            false => 0.0,
        };
        let channels: Vec<Value> = satellite
            .channels
            .iter()
            .map(|c| {
                let hz = (c.down * 1e6).round();
                json!({
                    "name": c.name, "down_hz": hz, "tune_to_hz": (hz - converter).round(), "up_mhz": c.up, "mode": c.mode, "kind": c.purpose().label(),
                    "doppler_hz": view.map(|v| v.doppler(hz).round()),
                })
            })
            .collect();
        json!({
            "satellite": satellite.name,
            "number": satellite.number,
            "favorite": self.has_satellite(index),
            "outlook": outlook,
            "latitude": at.map(|p| p.latitude),
            "longitude": at.map(|p| p.longitude),
            "height_km": at.map(|p| p.height),
            "azimuth": view.map(|v| v.azimuth),
            "elevation": view.map(|v| v.elevation),
            "distance_km": view.map(|v| v.distance),
            "orbit_data_utc": self.sky.epoch(index, now).map(|e| utc(e.0)),
            "send_on_hz": (index == self.tracked).then(|| self.send_frequency().map(f64::round)).flatten(),
            "channels": channels,
        })
    }

    fn signals(&self, given: &Given) -> Result<Value, String> {
        let device = self.connected(given.text("radio")?)?;
        let count = given.whole("count")?.unwrap_or(10).clamp(1, 100);
        let radio = self.radio(device).ok_or("The radio is gone")?;
        let peaks: Vec<Value> = radio
            .scope
            .borrow()
            .peaks(count)
            .into_iter()
            .map(|(hz, level, above)| {
                json!({"frequency_hz": hz.round(), "level_db": tenth(level), "above_noise_db": tenth(above)})
            })
            .collect();
        Ok(
            json!({"radio": device, "status": radio.info(), "sample": radio.is_sample(), "signals": peaks}),
        )
    }
}

fn contact_json(c: &Contact) -> Value {
    json!({
        "id": c.id, "date": c.date, "time": c.time, "call": c.call, "name": c.name, "band": c.band,
        "mhz": c.mhz, "mode": c.mode, "sent": c.sent, "received": c.received, "grid": c.grid,
        "satellite": c.satellite, "comment": c.comment, "card": c.card, "own_callsign": c.own,
    })
}

fn memory_json(m: &Memory) -> Value {
    json!({
        "id": m.id, "name": m.name, "frequency_hz": m.frequency, "mode": m.mode.label(), "group": m.group,
    })
}

/// Sets what was given in a contact. Nothing is saved if one of the values is wrong.
fn fill(entry: &mut Entry, given: &Given) -> Result<(), String> {
    // First, so that the named arguments count more.
    let others = given.get("fields", "an object of texts", |v| {
        let texts = v.as_object()?.iter();
        texts
            .map(|(name, text)| Some((name.trim().to_uppercase(), text.as_str()?.to_string())))
            .collect::<Option<Vec<_>>>()
    })?;
    for (name, text) in others.unwrap_or_default() {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("\"{name}\" is no name of an ADIF field"));
        }
        entry.set(&name, &text);
    }
    for (argument, name) in [
        ("name", "NAME"),
        ("sent", "RST_SENT"),
        ("received", "RST_RCVD"),
        ("grid", "GRIDSQUARE"),
        ("comment", "COMMENT"),
    ] {
        if let Some(text) = given.text(argument)? {
            entry.set(name, &text);
        }
    }
    if let Some(call) = given.text("call")? {
        entry.set("CALL", &call.to_uppercase());
    }
    if let Some(date) = given.text("date")? {
        entry.set_date(&date)?;
    }
    if let Some(time) = given.text("time")? {
        entry.set_time(&time)?;
    }
    if let Some(satellite) = given.text("satellite")? {
        entry.set_satellite(&satellite);
    }
    if let Some(hz) = given.number("frequency_hz")? {
        if hz <= 0.0 {
            return Err("frequency_hz must be more than 0".into());
        }
        entry.set_frequency(hz);
    }
    if let Some(mode) = given.text("mode")? {
        entry.set_mode(&mode);
    }
    if let Some(card) = given.text("card")? {
        let card = find("card", &card, Card::ALL, |c| c.label())?;
        entry.set_card(card, &date().replace('-', ""));
    }
    Ok(())
}

pub const LAYOUTS: [(&str, Layout); 4] = [
    ("stacked", Layout::Stacked),
    ("side by side", Layout::SideBySide),
    ("one", Layout::One),
    ("grid", Layout::Grid),
];

fn utc(time: f64) -> String {
    format!("{}T{}Z", date_at(time), clock_at(time))
}

fn tenth(x: f32) -> f64 {
    (x as f64 * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every switch and option on the screen must be known here, so that a new one is not forgotten.
    #[test]
    fn knows_every_switch_and_option() {
        let sources = [
            include_str!("ribbon.rs"),
            include_str!("dialogs.rs"),
            include_str!("controls.rs"),
            include_str!("panels.rs"),
            include_str!("scan.rs"),
            include_str!("sstv.rs"),
            include_str!("talk.rs"),
        ]
        .concat();
        let quoted = |before: &'static str| {
            sources
                .split(before)
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
        };
        let mut switches_found: Vec<&str> = ["Switch(\"", "toggle(\"", "switched(\""]
            .into_iter()
            .flat_map(quoted)
            .collect();
        let checks = sources.split("\", Check)").collect::<Vec<_>>();
        switches_found.extend(
            checks[..checks.len() - 1]
                .iter()
                .filter_map(|text| text.rsplit('"').next()),
        );
        assert!(switches_found.len() > 40, "{switches_found:?}");
        for name in switches_found {
            assert!(
                switches().any(|s| s == name),
                "the switch {name} is missing"
            );
        }
        let options = sources.split("\", Options)").collect::<Vec<_>>();
        let settings = options[..options.len() - 1]
            .iter()
            .filter_map(|text| text.rsplit('"').next())
            .map(|name| match name {
                "Waterfall colors" => "Colors",
                _ => name,
            });
        for name in settings
            .chain(quoted("List(\""))
            .filter(|n| *n != "History")
        {
            assert!(!Station::entries(name).is_empty(), "no choices for {name}");
        }
    }

    #[test]
    fn finds_names_and_explains() {
        let all = ["Hann", "Flat top"];
        assert_eq!(find("window", " flat TOP", all, |n| n), Ok("Flat top"));
        let error = find("window", "Round", all, |n| n).unwrap_err();
        assert!(error.contains("Hann, Flat top"), "{error}");
    }

    #[test]
    fn fills_in_a_contact() {
        let mut entry = Entry::default();
        let mut set = |arguments: Value| fill(&mut entry, &Given(arguments.as_object().unwrap()));
        set(json!({
            "call": "ta0abc", "date": "2026-12-23", "time": "21:47", "frequency_hz": 436795000,
            "satellite": "SO-50", "mode": "nfm", "card": "sent", "fields": {"tx_pwr": "5"},
        }))
        .unwrap();
        assert!(set(json!({"date": "yesterday"})).is_err());
        assert!(set(json!({"fields": {"A>B": "x"}})).is_err());
        assert!(set(json!({"card": "lost"})).is_err());
        set(json!({"mode": "USB", "sent": ""})).unwrap();
        assert_eq!(
            (entry.get("CALL"), entry.date()),
            ("TA0ABC", "2026-12-23".into())
        );
        assert_eq!((entry.get("FREQ_RX"), entry.mode()), ("436.795", "USB"));
        assert_eq!((entry.get("TX_PWR"), entry.card()), ("5", Card::Sent));
    }

    #[test]
    fn refuses_wrong_arguments() {
        let arguments = json!({"volume": 120, "frequency_hz": "high", "radio": 3, "muted": null});
        let given = Given(arguments.as_object().unwrap());
        assert!(given.percent("volume").is_err());
        assert!(given.number("frequency_hz").is_err());
        assert_eq!(given.text("radio"), Ok(Some("3".into())));
        assert_eq!(given.truth("muted"), Ok(None));
    }
}

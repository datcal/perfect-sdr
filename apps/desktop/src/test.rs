// SPDX-License-Identifier: MPL-2.0

//! Opens the whole app without a screen and uses it like a person or an assistant would.
//!
//! Every test has a home folder of its own, reaches nothing but this computer and sees no USB sticks, so it can run on
//! a computer where the real app is in use. The radios are those that make up their signals.

mod cards;
mod everywhere;
mod own;
mod radio;
mod shared;
mod sync;
mod tools;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use gpui::{Entity, Modifiers, Pixels, Size, TestAppContext, VisualTestContext, point, px, size};
use perfect_sdr_engine::use_no_devices;
use serde_json::{Value, json};

use crate::commands::{self, Outcome};
use crate::config;
use crate::mcp;
use crate::station::{Start, Station, date_at, now};

/// Two contacts.
const ADIF: &str = "<EOH><CALL:6>TA0ABC<QSO_DATE:8>20261220<TIME_ON:4>1200<BAND:2>2m<MODE:2>FM<EOR>\
    <CALL:6>DL0XYZ<QSO_DATE:8>20261221<TIME_ON:4>1300<BAND:3>20m<MODE:3>SSB<EOR>";

thread_local! {
    static HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static IPAD: Cell<bool> = const { Cell::new(false) };
}

/// The home folder of the test in this thread. Threads that the app starts share another one.
pub fn home() -> PathBuf {
    let own = HOME.with_borrow(Clone::clone);
    own.unwrap_or_else(|| folder("threads"))
}

pub fn is_ipad() -> bool {
    IPAD.get()
}

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("perfect-sdr-test-{}-{name}", std::process::id()))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Device {
    Computer,
    Ipad,
    IpadUpright,
    Iphone,
    IphoneOnItsSide,
}

impl Device {
    const ALL: [Self; 5] = [
        Self::Computer,
        Self::Ipad,
        Self::IpadUpright,
        Self::Iphone,
        Self::IphoneOnItsSide,
    ];

    fn size(self) -> Size<Pixels> {
        let (width, height) = match self {
            Self::Computer => (1440.0, 900.0),
            Self::Ipad => (1366.0, 1024.0),
            Self::IpadUpright => (1024.0, 1366.0),
            Self::Iphone => (428.0, 926.0),
            Self::IphoneOnItsSide => (926.0, 428.0),
        };
        size(px(width), px(height))
    }
}

/// Puts files into the home folder as if they had just been loaded from the internet.
fn load() {
    let folder = config::folder().unwrap();
    let write = |name: &str, text: &str| {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("orbits/25544.csv", &iss());
    write(
        "orbits/43700.csv",
        "QO-100\n1 43700U 18090A   26357.28890353  .00000160  00000-0  00000+0 0  9999\n\
         2 43700   0.0156 324.9935 0002578 351.2843 265.3598  1.00270353 29573",
    );
    let today = date_at(now());
    let kp = |hour: u32, observed| {
        let time = format!("{today}T{hour:02}:00:00");
        json!({"time_tag": time, "kp": hour as f32 / 4.0, "observed": observed, "noaa_scale": null})
    };
    let kp: Vec<Value> = (0..8)
        .map(|i| kp(i * 3, if i < 4 { "observed" } else { "predicted" }))
        .collect();
    write("propagation/kp.json", &json!(kp).to_string());
    let scale = |scale: &str| json!({"Scale": scale});
    let scales = json!({"0": {"R": scale("1"), "S": scale("0"), "G": scale("2")}});
    write("propagation/scales.json", &scales.to_string());
    let day = today.replace('-', " ");
    write(
        "propagation/sun.txt",
        &format!("{day}   88   36   170   1\n"),
    );
    write(
        "propagation/reports.tsv",
        "14\tKN\tFN\t400\t7800\t41.0\t29.0\t41.0\t-74.0\n\
         14\tJO\tKN\t90\t1900\t51.0\t9.0\t41.0\t29.0\n\
         7\tJN\tKN\t60\t1500\t47.0\t9.0\t41.0\t29.0\n",
    );
    let hour = |i: u64| {
        let time = now() as u64 - i * 3600;
        format!("{time}\t14\tKN\t{}\n", 10 + i)
    };
    write(
        "propagation/history.tsv",
        &(1..24).map(hour).collect::<String>(),
    );
}

/// The orbit of the ISS, as if it had been measured this morning. An old one would lead nowhere some day.
fn iss() -> String {
    let today = (now() / 86_400.0).floor() * 86_400.0;
    let year = date_at(today)[..4].to_string();
    let first = (1..=366)
        .find(|n| date_at(today - *n as f64 * 86_400.0)[..4] != year)
        .unwrap();
    let mut line = format!(
        "1 25544U 98067A   {}{first:03}.25000000  .00004839  00000-0  92815-4 0  999",
        &year[2..]
    );
    let sum: u32 = line
        .chars()
        .map(|c| c.to_digit(10).unwrap_or((c == '-').into()))
        .sum();
    line += &(sum % 10).to_string();
    format!("ISS\n{line}\n2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068")
}

/// The running app.
pub struct Running {
    station: Entity<Station>,
    cx: VisualTestContext,
    home: PathBuf,
    device: Device,
}

impl Running {
    /// With two radios that make up their signals.
    pub fn start(cx: &mut TestAppContext, device: Device) -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let home = folder(&NUMBER.fetch_add(1, Ordering::Relaxed).to_string());
        let _ = std::fs::remove_dir_all(&home);
        HOME.set(Some(home.clone()));
        load();
        use_no_devices();
        Self::open(cx, device, home)
    }

    fn open(cx: &mut TestAppContext, device: Device, home: PathBuf) -> Self {
        HOME.set(Some(home.clone()));
        IPAD.set(device != Device::Computer);
        let window = cx.open_window(device.size(), |window, cx| {
            let start = Start {
                config: config::load(),
                connect: Vec::new(),
                asked: false,
                mute: true,
                samples: true,
                mcp: None,
            };
            Station::new(start, window, cx)
        });
        let station = window.root(cx).unwrap();
        let cx = VisualTestContext::from_window(window.into(), cx);
        let mut app = Self {
            station,
            cx,
            home,
            device,
        };
        app.wait(0.1);
        app
    }

    /// Has to come before anything is done with an app if there are several in a test.
    fn enter(&self) {
        HOME.set(Some(self.home.clone()));
        IPAD.set(self.device != Device::Computer);
    }

    /// Lets the app go on for this long. It takes less, because the clock is moved.
    pub fn wait(&mut self, seconds: f32) {
        self.enter();
        for _ in 0..(seconds / 0.025).ceil() as u32 {
            self.cx.executor().advance_clock(Duration::from_millis(25));
            self.cx.run_until_parked();
        }
    }

    /// Fills the lists, so that there is more to press.
    pub fn fill(&mut self) {
        self.call("set", json!({"values": {"Grid locator": "KN41"}}));
        self.call("logbook", json!({"action": "import", "adif": ADIF}));
        let plan = json!({"action": "add", "date": "2090-01-02", "time": "10:00"});
        self.call("schedule", plan);
        let recordings = self.look(|s| s.recordings_folder());
        std::fs::create_dir_all(&recordings).unwrap();
        let sound = mcp::wav(&vec![[0.1, 0.1]; 48_000], 48_000);
        let name = "20261224_040506Z_145800000Hz_NFM.wav";
        std::fs::write(recordings.join(name), sound).unwrap();
    }

    /// Presses the whole window in a grid, and turns the wheel. Whatever that opens is pressed too; `back` leads to the
    /// place that is meant at the start of each row.
    pub fn press(&mut self, step: usize, back: impl Fn(&mut Station)) {
        let size = self.device.size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        for y in (5..height as usize).step_by(step) {
            self.look(&back);
            self.wait(0.05);
            for x in (5..width as usize).step_by(step) {
                let place = point(px(x as f32), px(y as f32));
                self.cx.simulate_click(place, Modifiers::default());
            }
            let wheel = json!({"action": "scroll", "x": width / 3.0, "y": y, "steps": -2});
            self.call("input", wheel);
            let right = json!({"action": "right_click", "x": width / 2.0, "y": y});
            self.call("input", right);
        }
    }

    pub fn look<T>(&mut self, look: impl FnOnce(&mut Station) -> T) -> T {
        self.station.update(&mut self.cx, |s, _| look(s))
    }

    /// Runs a tool like the MCP server does.
    fn run(&mut self, tool: &str, arguments: Value) -> Result<Outcome, String> {
        self.enter();
        let station = self.station.downgrade();
        let arguments = arguments.as_object().expect("arguments are an object");
        self.cx
            .update(|window, cx| commands::run(&station, tool, arguments, window, cx))
    }

    fn try_call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let result = match self.run(tool, arguments)? {
            Outcome::Done(value) | Outcome::Image(_, value) => value,
            _ => Value::Null,
        };
        self.wait(0.05);
        Ok(result)
    }

    #[track_caller]
    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let text = arguments.to_string();
        self.try_call(tool, arguments)
            .unwrap_or_else(|e| panic!("{tool} {text}: {e}"))
    }

    /// Waits for something that threads of the app do, and returns the state then.
    #[track_caller]
    fn until(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        let limit = Instant::now() + Duration::from_secs(240);
        loop {
            std::thread::sleep(Duration::from_millis(25));
            self.wait(0.1);
            let state = self.state();
            if done(&state) {
                return state;
            }
            assert!(Instant::now() < limit, "{what}: {state:#}");
        }
    }

    fn state(&mut self) -> Value {
        self.call("state", json!({"all": true}))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

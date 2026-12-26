// SPDX-License-Identifier: MPL-2.0

//! Perfect SDR, the app for computers, iPad, iPhone and Android. Android can only load a library, so everything is here.

mod address;
mod anonymous;
mod atlas;
mod borders;
mod card;
mod cards;
mod catalog;
mod choice;
mod commands;
mod config;
mod controls;
mod correct;
mod dialogs;
mod draw;
mod files;
mod help;
mod icons;
#[cfg(target_os = "ios")]
mod ios;
mod journal;
mod keep;
mod layouts;
mod logbook;
mod mcp;
mod measure;
mod menus;
mod orbit;
mod orbit_data;
mod own;
mod panels;
mod passes;
mod phone;
mod playback;
mod print;
mod propagation;
mod propagation_data;
mod qo100;
mod records;
mod report;
mod rewind;
mod ribbon;
mod sample;
mod satellites;
mod scan;
mod schedule;
mod scope;
mod screen;
mod scroll;
mod search;
mod shared;
mod sound;
mod sstv;
mod start;
mod station;
mod stay;
mod streets;
mod sync;
mod tablet;
mod talk;
#[cfg(test)]
mod test;
mod theme;
mod themes;
mod touch;
mod transceiver;
mod transmit;
mod update;
mod windows;

use std::borrow::Cow;

use gpui::{App, TitlebarOptions, WindowOptions, prelude::*, px, size};
use perfect_sdr_engine::usb;

/// With the commit, unless this is a release. Set by build.rs.
pub const VERSION: &str = env!("PERFECT_SDR_VERSION");

const HELP: &str = "Usage: perfect-sdr [options] [usb | host:port ...]

Receives with RTL-SDR sticks on USB and through rtl_tcp and SpyServer servers, up to four at once.
With addresses it connects to those: usb is the first stick, host:port an rtl_tcp
server and sdr://host:port a SpyServer.
Without one it connects to the radios that were connected when it was closed.

  --mute         start without sound
  --samples      show radios with made-up signals, to try the app without a radio
  --mcp[=PORT]   let programs on this computer control the app through MCP
  --version      show the version
  --help         show this text";

/// Every font the app brings along, for the screen and for pictures of cards.
pub const FONTS: [&[u8]; 20] = [
    include_bytes!("../assets/fonts/Roboto-Regular.ttf"),
    include_bytes!("../assets/fonts/Roboto-Medium.ttf"),
    include_bytes!("../assets/fonts/Roboto-Bold.ttf"),
    include_bytes!("../assets/fonts/Saira-Regular.ttf"),
    include_bytes!("../assets/fonts/Saira-Medium.ttf"),
    include_bytes!("../assets/fonts/Saira-Bold.ttf"),
    include_bytes!("../assets/fonts/SairaCondensed-Regular.ttf"),
    include_bytes!("../assets/fonts/SairaCondensed-Medium.ttf"),
    include_bytes!("../assets/fonts/SairaCondensed-Bold.ttf"),
    include_bytes!("../assets/fonts/WorkSans-Regular.ttf"),
    include_bytes!("../assets/fonts/WorkSans-Medium.ttf"),
    include_bytes!("../assets/fonts/WorkSans-Bold.ttf"),
    include_bytes!("../assets/fonts/BowlbyOne-Regular.ttf"),
    include_bytes!("../assets/fonts/Ultra-Regular.ttf"),
    include_bytes!("../assets/fonts/OldStandard-Regular.ttf"),
    include_bytes!("../assets/fonts/OldStandard-Bold.ttf"),
    include_bytes!("../assets/fonts/OldStandard-Italic.ttf"),
    include_bytes!("../assets/fonts/BebasNeue-Regular.ttf"),
    include_bytes!("../assets/fonts/SpecialElite-Regular.ttf"),
    include_bytes!("../assets/fonts/Limelight-Regular.ttf"),
];

/// Whether the app has one window that fills the screen, and is used with fingers.
pub const MOBILE: bool = cfg!(any(target_os = "ios", target_os = "android"));

#[cfg(not(target_os = "android"))]
fn application() -> gpui::Application {
    gpui_platform::application()
}

#[cfg(target_os = "android")]
static ANDROID: std::sync::OnceLock<perfect_sdr_android::AndroidApp> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn application() -> gpui::Application {
    let app = ANDROID.get().expect("android_main has set it");
    perfect_sdr_android::application(app.clone())
}

/// Android calls this instead of `main`.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: perfect_sdr_android::AndroidApp) {
    perfect_sdr_android::prepare(&app);
    if ANDROID.set(app).is_ok() {
        run();
    }
    // Android keeps the program for the next start, which has to begin anew.
    std::process::exit(0);
}

pub fn run() {
    let (mut mute, mut samples, mut mcp, mut addresses) = (false, false, None, Vec::new());
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--mute" => mute = true,
            "--samples" => samples = true,
            "--mcp" => mcp = Some(mcp::PORT),
            a if a
                .strip_prefix("--mcp=")
                .is_some_and(|p| p.parse::<u16>().is_ok()) =>
            {
                mcp = a[6..].parse().ok()
            }
            "--help" | "-h" => return println!("{HELP}"),
            "--version" | "-V" => return println!("perfect-sdr {VERSION}"),
            a if a.starts_with('-') => {
                eprintln!("unknown option {a}\n\n{HELP}");
                std::process::exit(2);
            }
            // Remembered under its own address, so that every stick keeps its settings.
            "usb" => match usb::list().into_iter().next() {
                Some(stick) => addresses.push(stick.address),
                None => {
                    eprintln!("no RTL-SDR stick is plugged in");
                    std::process::exit(1);
                }
            },
            a => addresses.push(a.to_string()),
        }
    }
    journal::start();
    let mut config = config::load();
    let asked = !addresses.is_empty();
    let connect = if !asked && !samples {
        let wanted = |i: &usize| config.radios[*i].connected;
        (0..config::RADIOS).filter(wanted).collect()
    } else {
        config.place(&addresses)
    };

    application()
        .with_assets(icons::Icons)
        .run(move |cx: &mut App| {
            if let Err(e) = cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).into()) {
                log::error!(target: "app", "The fonts cannot be loaded: {e}");
            }
            #[cfg(target_os = "ios")]
            ios::prepare();
            themes::set_fonts(cx.text_system().all_font_names());
            let (bounds, display) = windows::main_window(config.main.as_ref(), cx);
            let options = WindowOptions {
                window_bounds: Some(bounds),
                display_id: display,
                window_min_size: Some(size(px(1280.0), px(720.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Perfect SDR".into()),
                    ..Default::default()
                }),
                app_id: Some("perfect-sdr".into()),
                icon: windows::app_icon(),
                ..Default::default()
            };
            let opened = cx.open_window(options, move |window, cx| {
                cx.new(|cx| {
                    station::Station::new(
                        station::Start {
                            config,
                            connect,
                            asked,
                            mute,
                            samples,
                            mcp,
                        },
                        window,
                        cx,
                    )
                })
            });
            cx.spawn(async move |cx| match opened.await {
                // The windows of single parts go with the main one.
                Ok(main) => cx.update(|cx| {
                    menus::start(main, cx);
                    let main = main.window_id();
                    cx.on_window_closed(move |cx, id| {
                        if id == main {
                            cx.quit();
                        }
                    })
                    .detach();
                }),
                Err(e) => {
                    log::error!(target: "app", "Cannot open a window: {e}");
                    std::process::exit(1);
                }
            })
            .detach();
            cx.activate(true);
        });
}

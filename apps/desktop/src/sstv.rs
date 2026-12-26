// SPDX-License-Identifier: MPL-2.0

//! The SSTV screen: the picture that is being received, and those that were saved.
//!
//! The engines find the pictures in the sound of their radios, also while another screen is open. Every picture is
//! saved when it ends.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Div, ImageSource, ObjectFit, RenderImage, Stateful, div, img,
    prelude::*, px, relative, rgb, rgba,
};
use perfect_sdr_engine::{Picture, PictureMode, ReceivedPicture};
use serde_json::{Value, json};

use crate::borders::Part;
use crate::draw::Brush;
use crate::files::{self, Folder};
use crate::station::*;
use crate::theme::*;

/// What can be chosen for pictures whose beginning was missed. The others are only recognized by themselves.
pub const MODES: [&str; 9] = [
    "Auto",
    "PD120",
    "PD180",
    "Robot 36",
    "Robot 72",
    "Martin 1",
    "Martin 2",
    "Scottie 1",
    "Scottie 2",
];

/// So many saved pictures are shown.
const SHOWN: usize = 12;
/// Less than this part of a picture is not saved by itself.
const LEAST: f32 = 0.1;

/// A file in the folder of the pictures.
pub struct Saved {
    pub path: PathBuf,
    /// Small, in its colors on the screen. `None` until it was read, or if it cannot be read.
    pub image: Option<Arc<RenderImage>>,
    read: bool,
}

/// The newest picture of a radio.
struct Live {
    received: ReceivedPicture,
    image: Arc<RenderImage>,
    /// Where it was saved, and how many rows it had then.
    saved: Option<(PathBuf, usize)>,
}

#[derive(Default)]
pub struct Pictures {
    /// By device.
    live: HashMap<usize, Live>,
    /// The newest first.
    pub saved: Vec<Saved>,
    /// The saved picture that is shown large.
    pub open: Option<(PathBuf, Arc<RenderImage>)>,
    /// A click asked for it, or for the present picture.
    pub wanted: Option<Option<PathBuf>>,
    /// The folder has to be looked at again.
    changed: bool,
    /// Files that were written once more since then, because their picture has grown.
    grown: Vec<PathBuf>,
}

/// Takes what is known about a file out of the list, unless the file is another one by now.
fn take_known(saved: &mut Vec<Saved>, grown: &[PathBuf], path: &Path) -> Option<Saved> {
    let place = saved.iter().position(|s| s.path == path)?;
    (!grown.iter().any(|g| g == path)).then(|| saved.remove(place))
}

/// Where pictures are saved.
pub fn folder() -> Result<PathBuf, String> {
    Ok(files::folder(Folder::Pictures)?.join("SSTV"))
}

pub fn mode_from_label(label: &str) -> Option<PictureMode> {
    PictureMode::ALL.into_iter().find(|m| m.label() == label)
}

pub fn name(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

/// The name says when it was received, in UTC, on which frequency and in which mode.
fn file_name(received: &ReceivedPicture, now: f64) -> String {
    let picture = &received.picture;
    let part = picture.rows as f64 / picture.height as f64;
    let start = now - picture.mode.seconds() * part;
    format!(
        "{}_{}Z_{:.0}Hz_{}",
        date_at(start).replace('-', ""),
        clock_at(start).replace(':', ""),
        received.frequency,
        picture.mode.label().replace(' ', "")
    )
}

/// The time in the name of a file, as `21:04`, with the date if it is not `today`. Other names stay as they are.
pub fn time_label(name: &str, today: &str) -> String {
    let digits = |from: usize, to: usize| {
        name.get(from..to)
            .filter(|t| t.bytes().all(|b| b.is_ascii_digit()))
    };
    let parts = (
        digits(0, 4),
        digits(4, 6),
        digits(6, 8),
        digits(9, 11),
        digits(11, 13),
    );
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) = parts else {
        return name.trim_end_matches(".png").chars().take(12).collect();
    };
    if format!("{year}-{month}-{day}") == today {
        format!("{hour}:{minute}")
    } else {
        format!("{month}-{day} {hour}:{minute}")
    }
}

fn png(picture: &Picture) -> Result<Vec<u8>, String> {
    let (width, height) = (picture.width as u32, picture.height as u32);
    let mut file = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_raw(width, height, picture.pixels.to_vec())
        .ok_or("The picture is damaged")?
        .write_to(&mut file, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(file.into_inner())
}

/// For the screen, which wants blue first.
fn rendered(picture: image::RgbImage) -> Arc<RenderImage> {
    let (width, height) = picture.dimensions();
    let pixels = picture.pixels().flat_map(|p| [p[2], p[1], p[0], 255]);
    let image = image::RgbaImage::from_raw(width, height, pixels.collect()).expect("same size");
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}

fn read(path: &Path) -> Result<image::RgbImage, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png);
    image
        .map(|i| i.to_rgb8())
        .map_err(|e| format!("{}: {e}", path.display()))
}

impl Station {
    /// The radio whose picture the screen shows.
    fn picture_device(&self) -> Option<usize> {
        let rx = self.receivers.get(self.selected_on(self.picture_screen()));
        rx.map(|r| r.device)
    }

    /// What was chosen on the screen for pictures without a beginning.
    pub fn picture_mode(&self) -> Option<PictureMode> {
        mode_from_label(MODES[self.choice("Picture mode")])
    }

    /// Fetches new rows and saves pictures that are complete. Runs with every tick.
    pub fn follow_pictures(&mut self, cx: &mut App) {
        let mut finished = Vec::new();
        for radio in &self.radios {
            let Source::Live { engine, .. } = &radio.source else {
                continue;
            };
            let device = radio.device;
            finished.extend(engine.take_pictures().into_iter().map(|p| (device, p)));
            // A few times a second is enough to see it grow.
            if !self.ticks.is_multiple_of(8) {
                continue;
            }
            if let Some(new) = engine.picture() {
                self.pictures.take(device, new, cx);
            }
        }
        for (device, picture) in finished {
            self.pictures.take(device, picture, cx);
            self.keep_picture(device);
        }
        // What was drawn for radios that are gone.
        let gone: Vec<usize> = (self.pictures.live.keys().copied())
            .filter(|d| self.radio(*d).is_none())
            .collect();
        for device in gone {
            if let Some(live) = self.pictures.live.remove(&device) {
                cx.drop_image(live.image, None);
            }
        }
        if let Some(wanted) = self.pictures.wanted.take() {
            if let Some((_, old)) = self.pictures.open.take() {
                cx.drop_image(old, None);
            }
            match wanted.map(|path| (read(&path), path)) {
                Some((Ok(image), path)) => self.pictures.open = Some((path, rendered(image))),
                Some((Err(e), _)) => self.notice = Some((e, self.ticks)),
                None => {}
            }
        }
        let shown = self.screen == Screen::Sstv
            || self.picture_screen() != Screen::Sstv
            || self.is_out(crate::windows::Module::Picture);
        if shown && (self.pictures.changed || self.ticks.is_multiple_of(80)) {
            self.pictures.look(cx);
        }
        // One after the other, so that the window does not stop.
        if shown {
            self.pictures.read_next();
        }
    }

    /// Saves the picture of this radio if enough of it is there and it has grown since it was saved.
    pub fn keep_picture(&mut self, device: usize) {
        let enough = self.pictures.live.get(&device).is_some_and(|l| {
            let picture = &l.received.picture;
            picture.rows as f32 >= LEAST * picture.height as f32
        });
        if enough {
            match self.save_picture(device) {
                Ok(path) => self.say(format!("Picture saved: {}", name(&path))),
                Err(e) => self.complain("pictures", format!("The picture was not saved: {e}")),
            }
        }
    }

    /// Saves the picture that is shown, and says so.
    pub fn save_this_picture(&mut self) {
        let result = match self.picture_device() {
            _ if self.current().is_some_and(Radio::is_sample) => {
                Err("The sample picture cannot be saved".into())
            }
            Some(device) => self.save_picture(device),
            None => Err("There is no picture yet".into()),
        };
        self.say(match result {
            Ok(path) => format!("Picture saved: {}", name(&path)),
            Err(e) => e,
        });
    }

    /// Saves what is there of the picture of this radio. A picture that has grown replaces its earlier file.
    fn save_picture(&mut self, device: usize) -> Result<PathBuf, String> {
        let live = self.pictures.live.get_mut(&device);
        let live = live.ok_or("There is no picture yet")?;
        let rows = live.received.picture.rows;
        let path = match &live.saved {
            Some((path, saved)) if *saved == rows && live.received.picture.finished => {
                return Ok(path.clone());
            }
            Some((path, _)) => path.clone(),
            None => {
                let folder = folder()?;
                std::fs::create_dir_all(&folder)
                    .map_err(|e| format!("{}: {e}", folder.display()))?;
                files::free(&folder, &file_name(&live.received, now()), "png")
            }
        };
        std::fs::write(&path, png(&live.received.picture)?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        live.saved = Some((path.clone(), rows));
        self.pictures.changed = true;
        self.pictures.grown.push(path.clone());
        if (self.pictures.open.as_ref()).is_some_and(|open| open.0 == path) {
            self.pictures.wanted = Some(Some(path.clone()));
        }
        Ok(path)
    }

    /// Before the app ends or a radio goes: what was received of a picture is not lost.
    pub fn keep_unfinished_pictures(&mut self, only: Option<usize>) {
        let devices = self.radios.iter().map(|r| r.device);
        let devices: Vec<usize> = devices.filter(|d| only.is_none_or(|o| o == *d)).collect();
        for device in devices {
            if let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source)
                && let Some(new) = engine.picture()
            {
                match self.pictures.live.get_mut(&device) {
                    Some(live) if live.received.number == new.number => live.received = new,
                    Some(live) => (live.received, live.saved) = (new, None),
                    None => continue,
                }
                self.keep_picture(device);
            }
        }
    }

    /// The state of the picture for other programs.
    pub fn picture_state(&self) -> Value {
        self.picture_device()
            .map_or(Value::Null, |device| self.picture_state_of(device))
    }

    fn picture_state_of(&self, device: usize) -> Value {
        let Some(live) = self.pictures.live.get(&device) else {
            return json!({"radio": device, "receiving": false, "mode": null});
        };
        let p = &live.received.picture;
        json!({
            "radio": device,
            "receiving": !p.finished,
            "mode": p.mode.label(),
            "frequency_hz": live.received.frequency,
            "width": p.width,
            "height": p.height,
            "rows": p.rows,
            "from_start": p.from_start,
            "tones_off_hz": p.offset.round(),
            "slant_corrected_ppm": p.slant.round(),
            "above_noise_db": p.quality.round(),
            "file": live.saved.as_ref().map(|s| &s.0),
        })
    }

    /// The names of the saved pictures, the newest first.
    pub fn saved_pictures(&self) -> Vec<String> {
        let all = list().into_iter().take(100);
        all.map(|p| name(&p).to_string()).collect()
    }

    /// The picture as a file and what is known about it, for other programs.
    pub fn picture_file(
        &mut self,
        wanted: Option<&str>,
        radio: Option<String>,
        save: bool,
    ) -> Result<(Option<Vec<u8>>, Value), String> {
        if let Some(wanted) = wanted.filter(|w| *w != "current") {
            // Only what is in the folder of the pictures, whatever else is asked for.
            let path = list().into_iter().find(|p| name(p) == wanted);
            let path = path.ok_or(format!("There is no saved picture \"{wanted}\""))?;
            let file = std::fs::read(&path).map_err(|e| e.to_string())?;
            return Ok((Some(file), json!({"file": path})));
        }
        let device = self.connected(radio)?;
        if save {
            self.save_picture(device)?;
        }
        let live = self.pictures.live.get(&device);
        let file = live.map(|l| png(&l.received.picture)).transpose()?;
        Ok((file, self.picture_state_of(device)))
    }
}

/// The files in the folder, the newest first.
fn list() -> Vec<PathBuf> {
    let Some(files) = folder().ok().and_then(|f| std::fs::read_dir(f).ok()) else {
        return Vec::new();
    };
    let mut all: Vec<PathBuf> = files
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    all.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    all
}

impl Pictures {
    fn take(&mut self, device: usize, new: ReceivedPicture, cx: &mut App) {
        let old = self.live.get(&device);
        if old.is_some_and(|l| {
            l.received.number == new.number
                && Arc::ptr_eq(&l.received.picture.pixels, &new.picture.pixels)
                || l.received.number > new.number
                || (l.received.number == new.number && l.received.picture.finished)
        }) {
            return;
        }
        let p = &new.picture;
        let image = image::RgbImage::from_raw(p.width as u32, p.height as u32, p.pixels.to_vec());
        let Some(image) = image.map(rendered) else {
            return;
        };
        let old = self.live.remove(&device);
        let begins = old.as_ref().is_none_or(|l| l.received.number != new.number);
        let saved = match old {
            Some(old) => {
                cx.drop_image(old.image, None);
                old.saved.filter(|_| old.received.number == new.number)
            }
            None => None,
        };
        if begins && self.open.is_some() {
            // A new picture is more interesting than an old one.
            self.wanted = Some(None);
        }
        self.live.insert(
            device,
            Live {
                received: new,
                image,
                saved,
            },
        );
    }

    fn look(&mut self, cx: &mut App) {
        self.changed = false;
        let mut old = std::mem::take(&mut self.saved);
        let grown = std::mem::take(&mut self.grown);
        for path in list().into_iter().take(SHOWN) {
            let known = take_known(&mut old, &grown, &path);
            self.saved.push(known.unwrap_or(Saved {
                path,
                image: None,
                read: false,
            }));
        }
        for image in old.into_iter().filter_map(|s| s.image) {
            cx.drop_image(image, None);
        }
    }

    fn read_next(&mut self) {
        if let Some(next) = self.saved.iter_mut().find(|s| !s.read) {
            next.read = true;
            next.image = read(&next.path)
                .ok()
                .map(|image| rendered(image::imageops::thumbnail(&image, 240, 186)));
        }
    }
}

/// A picture as large as it fits.
pub fn fitted(image: Arc<RenderImage>) -> AnyElement {
    img(ImageSource::Render(image))
        .size_full()
        .object_fit(ObjectFit::Contain)
        .into_any_element()
}

/// What the screen says about the picture it shows.
pub struct Shown {
    pub note: String,
    pub title: String,
    pub lines: String,
    /// 0 to 1.
    pub progress: f32,
    pub picture: AnyElement,
}

impl Station {
    pub fn shown_picture(&self) -> Shown {
        let radio = self.current();
        if let Some((path, image)) = &self.pictures.open {
            let label = time_label(name(path), &date());
            return Shown {
                note: name(path).to_string(),
                title: "Saved picture".into(),
                lines: format!("{label} UTC"),
                progress: 1.0,
                picture: fitted(image.clone()),
            };
        }
        if radio.is_some_and(|r| r.is_sample()) {
            let line = 40 + (268 + self.ticks as usize / 5) % 456;
            let picture = div()
                .relative()
                .size_full()
                .child(crate::draw::section(
                    (0.0, 0.0, 640.0, 496.0),
                    true,
                    move |b| sample_picture(b, line as f32),
                ))
                .child(
                    div()
                        .absolute()
                        .left(px(19.0))
                        .top(px(16.0))
                        .text_size(px(25.0))
                        .line_height(px(30.0))
                        .font_weight(BOLD)
                        .child("SAMPLE PICTURE"),
                );
            return Shown {
                note: "Sample picture, not decoded from the signal".into(),
                title: "Receiving PD120".into(),
                lines: format!("Line {line} of 496"),
                progress: line as f32 / 496.0,
                picture: picture.into_any_element(),
            };
        }
        let live = radio.and_then(|r| self.pictures.live.get(&r.device));
        if let Some(live) = live {
            let p = &live.received.picture;
            let tones = match p.offset.round() as i32 {
                0 => String::new(),
                hz if hz > 0 => format!(", tones {hz} Hz too high"),
                hz => format!(", tones {} Hz too low", -hz),
            };
            let start = if p.from_start {
                ""
            } else {
                ", beginning missed"
            };
            return Shown {
                note: format!("{:.0} dB over the noise{tones}{start}", p.quality),
                title: format!(
                    "{} {}",
                    if p.finished { "Received" } else { "Receiving" },
                    p.mode.label()
                ),
                lines: format!("Line {} of {}", p.rows, p.height),
                progress: p.rows as f32 / p.height as f32,
                picture: fitted(live.image.clone()),
            };
        }
        let hears = self
            .receiver()
            .is_some_and(|r| !matches!(r.mode, Mode::Wfm | Mode::Cw));
        let away = |radio: &Radio| {
            self.receiver()
                .is_some_and(|r| !self.is_in_band(radio.device, r.received(), r.mode))
        };
        let hint = match radio {
            None => "Connect a radio first.",
            Some(r) if !r.running => "The radio is stopped.",
            Some(r) if away(r) => {
                "The radio receives another part of the band. Tune here to move it."
            }
            Some(_) if !hears => "Choose NFM for satellites and repeaters, or USB for shortwave.",
            Some(_) => "A picture appears here by itself, line by line.",
        };
        let picture = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .text_center()
            .text_color(rgb(hue().text_dim))
            .child(hint);
        Shown {
            note: "Pictures are saved by themselves".into(),
            title: "Waiting for a picture".into(),
            lines: String::new(),
            progress: 0.0,
            picture: picture.into_any_element(),
        }
    }

    /// Whether what is shown is already in the folder.
    pub fn is_picture_saved(&self) -> bool {
        let live = self
            .current()
            .and_then(|r| self.pictures.live.get(&r.device));
        self.pictures.open.is_some()
            || live
                .is_some_and(|l| (l.saved.as_ref()).is_some_and(|s| s.1 == l.received.picture.rows))
    }

    /// The file of the picture that is shown. A new picture is saved for it.
    pub fn picture_to_share(&mut self) -> Result<PathBuf, String> {
        if let Some((path, _)) = &self.pictures.open {
            return Ok(path.clone());
        }
        let device = self.picture_device().ok_or("There is no picture yet")?;
        self.save_picture(device)
    }

    pub fn sstv(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let inner = self.extent(Part::Picture) - 24.0;
        let shown = self.shown_picture();
        let picture = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(inner * 0.775))
            .overflow_hidden()
            .bg(rgb(hue().well))
            .child(shown.picture);
        let progress = div().flex_none().h(px(3.0)).bg(rgb(hue().well)).child(
            div()
                .h_full()
                .w(relative(shown.progress))
                .bg(rgb(hue().slider)),
        );
        let done = self.is_picture_saved();
        let today = date();
        // Three in a row, also if there are fewer.
        let rows: Vec<_> = self
            .pictures
            .saved
            .chunks(3)
            .map(|three| {
                let all = three.iter().map(|saved| {
                    let path = saved.path.clone();
                    let open = self.pictures.open.as_ref().is_some_and(|o| o.0 == path);
                    column()
                        .id(gpui::SharedString::from(format!("saved {}", name(&path))))
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .child(
                            div()
                                .w_full()
                                .h(px((inner - 12.0) / 3.0 * 0.764))
                                .bg(rgb(hue().well))
                                .overflow_hidden()
                                .children(saved.image.clone().map(fitted)),
                        )
                        .child(
                            dim(time_label(name(&saved.path), &today))
                                .when(open, |d| d.text_color(rgb(hue().text_strong))),
                        )
                        .on_click(Self::act(cx, move |s| {
                            // Once more goes back to the present picture.
                            s.pictures.wanted = Some((!open).then(|| path.clone()));
                        }))
                });
                row()
                    .flex_none()
                    .items_start()
                    .gap(px(6.0))
                    .children(all)
                    .children((three.len()..3).map(|_| div().flex_1()))
            })
            .collect();
        let empty = rows.is_empty();
        self.side("sstv", Part::Picture, shown.note, cx)
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(self.title(shown.title, "SSTV picture", cx))
                    .child(dim(shown.lines)),
            )
            .child(picture)
            .child(progress)
            .child(
                row()
                    .flex_none()
                    .gap(px(5.0))
                    .child(
                        button("save", if done { "Saved" } else { "Save picture" }, done).on_click(
                            Self::act(cx, move |s| {
                                if done {
                                    return;
                                }
                                s.save_this_picture();
                            }),
                        ),
                    )
                    .child(
                        button("add", "Add to logbook", false)
                            .on_click(Self::act(cx, |s| s.show_with_receiver(Screen::Logbook))),
                    ),
            )
            .child(rule())
            .child(self.title("Picture mode", "Picture mode", cx))
            .child(self.choose("Picture mode", cx))
            .child(rule())
            .child(self.title("Saved pictures", "Saved pictures", cx))
            .children(rows)
            .when(empty, |d| d.child(dim("None yet")))
    }
}

/// A picture as it could come from the space station, 640 by 496, received down to `line`.
fn sample_picture(b: &mut Brush, line: f32) {
    b.rect(0.0, 0.0, 640.0, 496.0, rgb(0x060a18));
    for i in 0..90 {
        let light = 0.3 + (i % 7) as f32 / 10.0;
        b.rect(
            (i * 197 % 640) as f32,
            (i * 83 % 330) as f32,
            2.0,
            2.0,
            gpui::white().opacity(light),
        );
    }
    for r in 0..13 {
        let light = 0.5 - r as f32 * 0.038;
        let radius = 762.0 + r as f32 * 6.0;
        b.ellipse(
            (320.0, 1130.0),
            (radius, radius),
            0.0,
            Some(6.0 * b.scale),
            gpui::Hsla::from(rgb(0x5ab4ff)).opacity(light),
        );
    }
    b.ellipse((320.0, 1130.0), (760.0, 760.0), 0.0, None, rgb(0x1d5f9e));
    b.ellipse((190.0, 440.0), (130.0, 34.0), -0.2, None, rgb(0x3d8a5a));
    b.ellipse((440.0, 420.0), (120.0, 12.0), 0.1, None, rgb(0xe8eef4));
    b.ellipse((330.0, 470.0), (160.0, 10.0), 0.0, None, rgb(0xe8eef4));
    let (sin, cos) = (-0.25f32).sin_cos();
    let mut part = |x: f32, y: f32, w: f32, h: f32, color: u32| {
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
        b.shape(
            &corners.map(|(x, y)| (330.0 + x * cos - y * sin, 190.0 + x * sin + y * cos)),
            None,
            rgb(color),
        );
    };
    for x in [-190.0, -140.0, 100.0, 150.0] {
        part(x, -86.0, 40.0, 76.0, 0xc98a2e);
        part(x, 10.0, 40.0, 76.0, 0xc98a2e);
    }
    part(-195.0, -6.0, 390.0, 12.0, 0xd6dce3);
    part(-46.0, -20.0, 92.0, 40.0, 0xd6dce3);
    part(-14.0, -60.0, 28.0, 120.0, 0xd6dce3);
    for i in 0..150 {
        b.rect(
            (i * 271 % 640) as f32,
            (i * 113) as f32 % line,
            10.0,
            1.0,
            rgba(0xffffff33),
        );
    }
    b.rect(0.0, line, 640.0, 500.0 - line, rgb(0x0c0c0c));
    b.rect(0.0, line, 640.0, 2.0, rgb(0xffffff));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn received(rows: usize) -> ReceivedPicture {
        let mode = PictureMode::Pd120;
        let (width, height) = mode.size();
        let mut pixels = vec![0; width * height * 3];
        pixels[..3].copy_from_slice(&[250, 120, 10]);
        ReceivedPicture {
            number: 1,
            frequency: 145.8e6,
            picture: Picture {
                mode,
                width,
                height,
                pixels: Arc::new(pixels),
                rows,
                finished: true,
                from_start: true,
                offset: 0.0,
                slant: 0.0,
                quality: 20.0,
            },
        }
    }

    #[test]
    fn every_choice_is_a_mode() {
        assert_eq!(mode_from_label(MODES[0]), None);
        for label in &MODES[1..] {
            assert!(mode_from_label(label).is_some(), "{label}");
        }
    }

    #[test]
    fn names_files_after_the_beginning_of_the_picture() {
        // 2026-12-24 04:07:06 UTC, when a picture of 126 seconds is complete.
        let name = file_name(&received(496), 1_798_085_226.0);
        assert_eq!(name, "20261224_040459Z_145800000Hz_PD120");
        assert_eq!(time_label(&name, "2026-12-24"), "04:04");
        assert_eq!(time_label(&name, "2026-12-25"), "12-24 04:04");
        assert_eq!(time_label("holiday.png", "2026-12-25"), "holiday");
        assert_eq!(
            time_label("\u{fc}\u{fc}\u{fc}\u{fc}\u{fc}.png", ""),
            "\u{fc}\u{fc}\u{fc}\u{fc}\u{fc}"
        );
    }

    #[test]
    fn a_picture_that_has_grown_is_read_again() {
        let saved = |name: &str| Saved {
            path: name.into(),
            image: None,
            read: true,
        };
        let mut list = vec![saved("new.png"), saved("old.png")];
        let grown = ["new.png".into()];
        assert!(take_known(&mut list, &grown, Path::new("old.png")).is_some());
        assert!(take_known(&mut list, &grown, Path::new("new.png")).is_none());
        // Its old image is still there to be dropped.
        assert_eq!(list.len(), 1);
        assert!(take_known(&mut list, &[], Path::new("other.png")).is_none());
    }

    #[test]
    fn writes_pictures_with_the_right_colors() {
        let picture = received(496).picture;
        let file = image::load_from_memory(&png(&picture).unwrap()).unwrap();
        let file = file.to_rgb8();
        assert_eq!(file.dimensions(), (640, 496));
        assert_eq!(file.get_pixel(0, 0).0, [250, 120, 10]);
        assert_eq!(
            rendered(file).as_bytes(0).unwrap()[..4],
            [10, 120, 250, 255]
        );
    }
}

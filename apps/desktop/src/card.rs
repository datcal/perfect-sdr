// SPDX-License-Identifier: MPL-2.0

//! The QSL card as a picture file. The Logbook screen draws the same card with GPUI; what both need is here.

use std::sync::{Arc, OnceLock};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree, fontdb};

use crate::records::Contact;

/// Size of the card in the design. A picture has [`SCALE`] times as many dots, enough to print 14 by 9 cm.
pub const SIZE: (f32, f32) = (420.0, 270.0);
const SCALE: f32 = 4.0;
/// Height of the picture above the details.
pub const TOP: f32 = 186.0;

pub struct Colors {
    pub back: u32,
    pub ink: u32,
    pub sub: u32,
    pub foot: u32,
}

/// The colors of a design by its position among the choices.
pub fn colors(design: usize) -> Colors {
    let (back, ink, sub, foot) = match design {
        0 => (0x0b0605, 0xffffff, 0xd8d8d8, 0xf1f1f1),
        1 => (0x1b1b1b, 0xffffff, 0xd8d8d8, 0xf1f1f1),
        _ => (0xf1f1f1, 0x111111, 0x444444, 0xdcdcdc),
    };
    Colors {
        back,
        ink,
        sub,
        foot,
    }
}

/// Colors of the columns of the waterfall design, each 7 wide.
pub fn columns() -> impl Iterator<Item = (f32, u32)> {
    (0..60).map(|i| {
        let peak = |middle: f32, width: f32| (-((i as f32 - middle) / width).powi(2)).exp();
        let level =
            peak(50.0, 2.6) + 0.35 * peak(41.0, 1.0) + 0.06 * ((i as f32 * 2.3).sin() + 1.0);
        let color = match level {
            l if l > 0.8 => 0xffd76a,
            l if l > 0.5 => 0xee8a1e,
            l if l > 0.25 => 0xa33a0e,
            l if l > 0.1 => 0x2a0d06,
            _ => 0x0b0605,
        };
        (i as f32 * 7.0, color)
    })
}

/// Height of the letters of the own callsign, smaller for a long one.
pub fn call_size(call: &str) -> f32 {
    (372.0 / (0.68 * call.chars().count().max(1) as f32)).min(60.0)
}

pub fn sentence(c: &Contact) -> String {
    match c.satellite.as_str() {
        "" => format!("confirms the contact with {}", c.call),
        satellite => format!("confirms the contact with {} via {satellite}", c.call),
    }
}

/// Name, text and place of what stands at the bottom.
pub fn facts(c: &Contact) -> [(&'static str, &str, f32); 5] {
    [
        ("Date", &c.date, 26.0),
        ("UTC", &c.time, 136.0),
        ("Band", &c.band, 202.0),
        ("Mode", &c.mode, 268.0),
        ("Report", &c.sent, 338.0),
    ]
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&apos;".into(),
            c => c.to_string(),
        })
        .collect()
}

fn svg(design: usize, own: &str, font: &str, c: &Contact) -> String {
    let (width, height) = SIZE;
    let Colors {
        back,
        ink,
        sub,
        foot,
    } = colors(design);
    let mut text = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
         font-family=\"'{}', Roboto\"><rect width=\"{width}\" height=\"{height}\" fill=\"#{back:06x}\"/>",
        escape(&font.replace('\'', ""))
    );
    match design {
        0 => {
            for (x, color) in columns() {
                text += &format!(
                    "<rect x=\"{x}\" width=\"7.2\" height=\"{TOP}\" fill=\"#{color:06x}\"/>"
                );
            }
        }
        1 => {
            for i in 0..8 {
                text += &format!(
                    "<circle cx=\"330\" cy=\"186\" r=\"{}\" fill=\"none\" stroke=\"#6a6a6a\"/>",
                    60 + i * 48
                );
            }
            text += "<path d=\"M170 186Q250 20 420 60\" fill=\"none\" stroke=\"#fff\" stroke-width=\"2\"/>";
        }
        _ => {}
    }
    text += &format!(
        "<rect y=\"{TOP}\" width=\"{width}\" height=\"{}\" fill=\"#{foot:06x}\"/>",
        height - TOP
    );
    let mut write = |x: f32, y: f32, size: f32, weight: u32, color: u32, words: &str| {
        text += &format!(
            "<text x=\"{x}\" y=\"{y}\" font-size=\"{size}\" font-weight=\"{weight}\" fill=\"#{color:06x}\">{}</text>",
            escape(words)
        );
    };
    write(24.0, 97.5, call_size(own), 700, ink, own);
    write(26.0, 123.0, 15.0, 400, sub, &sentence(c));
    for (name, value, x) in facts(c) {
        write(x, 212.5, 13.0, 400, 0x5a5a5a, name);
        write(x, 237.0, 17.0, 500, 0x111111, value);
    }
    text + "</svg>"
}

/// The card as a PNG file. `font` is a family of the app; another one is replaced by Roboto.
pub fn png(design: usize, own: &str, font: &str, c: &Contact) -> Result<Vec<u8>, String> {
    static FONTS: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let mut fonts = fontdb::Database::new();
        for font in crate::FONTS {
            fonts.load_font_data(font.to_vec());
        }
        Arc::new(fonts)
    });
    let options = Options {
        fontdb: fonts.clone(),
        font_family: "Roboto".into(),
        ..Default::default()
    };
    let tree = Tree::from_str(&svg(design, own, font, c), &options).map_err(|e| e.to_string())?;
    let (width, height) = ((SIZE.0 * SCALE) as u32, (SIZE.1 * SCALE) as u32);
    let mut picture = Pixmap::new(width, height).ok_or("The picture is too large")?;
    resvg::render(
        &tree,
        Transform::from_scale(SCALE, SCALE),
        &mut picture.as_mut(),
    );
    // Nothing on the card is transparent, so the colors need no conversion.
    let image = image::RgbaImage::from_raw(width, height, picture.take())
        .ok_or("The picture is damaged")?;
    let mut file = std::io::Cursor::new(Vec::new());
    image::DynamicImage::from(image)
        .to_rgb8()
        .write_to(&mut file, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(file.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_every_design() {
        let contact = Contact {
            date: "2026-12-23".into(),
            time: "21:47".into(),
            call: "<TA0&ABC>".into(),
            band: "70 cm".into(),
            mode: "FM".into(),
            sent: "59".into(),
            satellite: "SO-50".into(),
            ..Default::default()
        };
        for design in 0..3 {
            let file = png(design, "DL0ABC", "Saira", &contact).unwrap();
            // To look at them: PERFECT_SDR_CARDS=/tmp cargo test -p perfect-sdr draws_every
            if let Some(folder) = std::env::var_os("PERFECT_SDR_CARDS") {
                let path = std::path::PathBuf::from(folder).join(format!("card {design}.png"));
                std::fs::write(path, &file).unwrap();
            }
            let image = image::load_from_memory(&file).unwrap().to_rgb8();
            assert_eq!(image.dimensions(), (1680, 1080));
            // The own callsign is there: its letters have the color for them.
            let ink = colors(design).ink.to_be_bytes();
            let letters = image
                .enumerate_pixels()
                .filter(|(x, y, p)| {
                    (96..900).contains(x) && (200..400).contains(y) && p.0 == ink[1..]
                })
                .count();
            assert!(letters > 5000, "design {design}: {letters}");
        }
    }

    #[test]
    fn long_callsigns_fit() {
        assert_eq!(call_size("DL0ABC"), 60.0);
        assert!(call_size("TA0/DL0ABC/P") < 47.0);
    }
}

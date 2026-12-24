// SPDX-License-Identifier: MPL-2.0

//! A PDF file with QSL cards, four in their real size on each A4 page, to print and cut.

/// Points per millimetre.
const MM: f32 = 72.0 / 25.4;
/// A4 across.
const PAGE: (f32, f32) = (297.0 * MM, 210.0 * MM);
const CARD: (f32, f32) = (140.0 * MM, 90.0 * MM);
const PER_PAGE: usize = 4;

/// The compressed picture inside a PNG file, which PDF can use as it is: 8 bits of red, green and blue, not interlaced.
fn inside(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut rest = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let (mut size, mut data) = (None, Vec::new());
    while rest.len() >= 12 {
        let length = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        let body = rest.get(8..8 + length)?;
        match &rest[4..8] {
            b"IHDR" => {
                let number =
                    |at: usize| Some(u32::from_be_bytes(body.get(at..at + 4)?.try_into().ok()?));
                if body.get(8..13)? != [8, 2, 0, 0, 0] {
                    return None;
                }
                size = Some((number(0)?, number(4)?));
            }
            b"IDAT" => data.extend(body),
            _ => {}
        }
        rest = rest.get(12 + length..)?;
    }
    size.map(|(w, h)| (w, h, data))
}

/// `cards` are PNG files.
pub fn pdf(cards: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let pictures: Option<Vec<_>> = cards.iter().map(|c| inside(c)).collect();
    let pictures = pictures.ok_or("A card is damaged")?;
    let pages = pictures.chunks(PER_PAGE).count();
    // Objects: the catalog, the list of pages, then page and contents of each page, then the pictures.
    let page_object = |page: usize| 3 + 2 * page;
    let picture_object = |picture: usize| 3 + 2 * pages + picture;
    let mut file = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut places = Vec::new();
    let mut add = |file: &mut Vec<u8>, head: &str, stream: Option<&[u8]>| {
        places.push(file.len());
        file.extend(format!("{} 0 obj\n{head}\n", places.len()).bytes());
        if let Some(stream) = stream {
            file.extend(b"stream\n");
            file.extend(stream);
            file.extend(b"\nendstream\n");
        }
        file.extend(b"endobj\n");
    };
    add(&mut file, "<< /Type /Catalog /Pages 2 0 R >>", None);
    let kids: Vec<String> = (0..pages)
        .map(|p| format!("{} 0 R", page_object(p)))
        .collect();
    let kids = kids.join(" ");
    add(
        &mut file,
        &format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>"),
        None,
    );
    let left = (PAGE.0 - 2.0 * CARD.0) / 2.0;
    let bottom = (PAGE.1 - 2.0 * CARD.1) / 2.0;
    for (page, shown) in pictures.chunks(PER_PAGE).enumerate() {
        let first = page * PER_PAGE;
        let names: String = (0..shown.len())
            .map(|i| format!("/C{i} {} 0 R ", picture_object(first + i)))
            .collect();
        let (width, height) = PAGE;
        add(
            &mut file,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] /Contents {} 0 R \
                 /Resources << /XObject << {names}>> >> >>",
                page_object(page) + 1
            ),
            None,
        );
        let mut contents = String::new();
        for i in 0..shown.len() {
            let x = left + (i % 2) as f32 * CARD.0;
            let y = bottom + (1 - i / 2) as f32 * CARD.1;
            contents += &format!(
                "q {:.2} 0 0 {:.2} {x:.2} {y:.2} cm /C{i} Do Q\n",
                CARD.0, CARD.1
            );
        }
        // Where to cut, outside the cards.
        contents += "0.3 w 0.5 G\n";
        for column in 0..3 {
            let x = left + column as f32 * CARD.0;
            let top = PAGE.1 - bottom;
            contents += &format!(
                "{x:.2} {:.2} m {x:.2} {:.2} l S\n",
                bottom - 4.0,
                bottom - 16.0
            );
            contents += &format!("{x:.2} {:.2} m {x:.2} {:.2} l S\n", top + 4.0, top + 16.0);
        }
        for line in 0..3 {
            let y = bottom + line as f32 * CARD.1;
            let right = PAGE.0 - left;
            contents += &format!("{:.2} {y:.2} m {:.2} {y:.2} l S\n", left - 4.0, left - 16.0);
            contents += &format!(
                "{:.2} {y:.2} m {:.2} {y:.2} l S\n",
                right + 4.0,
                right + 16.0
            );
        }
        let head = format!("<< /Length {} >>", contents.len());
        add(&mut file, &head, Some(contents.as_bytes()));
    }
    for (width, height, data) in &pictures {
        let head = format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 \
             /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns {width} >> \
             /Length {} >>",
            data.len()
        );
        add(&mut file, &head, Some(data));
    }
    let table = file.len();
    let count = places.len() + 1;
    file.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
    for place in places {
        file.extend(format!("{place:010} 00000 n \n").bytes());
    }
    file.extend(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n").bytes(),
    );
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(gray: u8) -> Vec<u8> {
        let mut file = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(28, 18, image::Rgb([gray; 3]))
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        file.into_inner()
    }

    #[test]
    fn puts_four_cards_on_a_page() {
        let cards: Vec<_> = (0..5).map(|i| card(i * 40)).collect();
        let file = pdf(&cards).unwrap();
        let text = String::from_utf8_lossy(&file);
        assert!(text.contains("/Count 2 "));
        assert_eq!(text.matches("/Subtype /Image").count(), 5);
        assert!(text.contains("/C3 10 0 R"), "{text}");
        // Every entry of the table points at its object.
        let table = file.windows(5).rposition(|w| w == b"xref\n").unwrap();
        let start = file[..table].windows(5).rposition(|w| w == b"xref\n");
        let start = start.unwrap_or(table);
        let table = String::from_utf8_lossy(&file[start..]).into_owned();
        for (i, line) in table.lines().skip(3).take(11).enumerate() {
            let place: usize = line[..10].parse().unwrap();
            let wanted = format!("{} 0 obj", i + 1);
            assert!(file[place..].starts_with(wanted.as_bytes()), "{wanted}");
        }
        assert!(pdf(&[b"no picture".to_vec()]).is_err());
    }
}

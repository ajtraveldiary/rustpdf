//! Reads just enough of a JPEG to put it in a PDF as it is.

const START: [u8; 2] = [0xFF, 0xD8];
const END: u8 = 0xD9;
const SCAN: u8 = 0xDA;
/// Baseline, extended and progressive: the kinds a PDF can hold.
const FRAMES: std::ops::RangeInclusive<u8> = 0xC0..=0xC2;
const JFIF: u8 = 0xE0;
const ADOBE: u8 = 0xEE;
const APPLICATIONS: std::ops::RangeInclusive<u8> = 0xE0..=0xEF;
const COMMENT: u8 = 0xFE;

pub struct Jpeg {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub is_gray: bool,
}

/// The same picture without what cameras store beside it, such as where it was taken. `None` if a PDF
/// can't hold this kind of JPEG, or if it is damaged.
pub fn without_metadata(original: &[u8]) -> Option<Jpeg> {
    if !original.starts_with(&START) {
        return None;
    }
    let mut data = START.to_vec();
    let mut frame = None;
    let mut at = START.len();
    loop {
        let marker = *original.get(at + 1)?;
        if original[at] != 0xFF {
            return None;
        }
        match marker {
            // Any number of these may come before a marker.
            0xFF => {
                at += 1;
                continue;
            }
            END => {
                data.extend([0xFF, END]);
                let (width, height, is_gray) = frame?;
                return Some(Jpeg { data, width, height, is_gray });
            }
            _ => {}
        }
        let length = u16::from_be_bytes([*original.get(at + 2)?, *original.get(at + 3)?]);
        let segment = original.get(at..at + 2 + usize::from(length))?;
        if FRAMES.contains(&marker) {
            frame = Some(read_frame(segment)?);
        }
        match marker {
            JFIF => data.extend(without_thumbnail(segment).into_iter().flatten()),
            // It says how the colours are stored.
            ADOBE if segment[4..].starts_with(b"Adobe") => data.extend(segment),
            COMMENT => {}
            _ if APPLICATIONS.contains(&marker) => {}
            _ => data.extend(segment),
        }
        at += segment.len();
        if marker == SCAN {
            let scan = &original[at..at + scan_length(&original[at..])?];
            data.extend(scan);
            at += scan.len();
        }
    }
}

/// The start of a usual JPEG. It may hold a small copy of the picture, which can show more than the
/// picture itself. Cameras also use the same marker for data of their own, which gives `None`.
fn without_thumbnail(segment: &[u8]) -> Option<[u8; 18]> {
    let mut start: [u8; 18] = *segment.first_chunk()?;
    if start[4..9] != *b"JFIF\0" {
        return None;
    }
    // The length without a small copy, and the width and height of that copy.
    start[2..4].copy_from_slice(&[0, 16]);
    start[16..].fill(0);
    Some(start)
}

/// Width, height and whether it is gray.
fn read_frame(segment: &[u8]) -> Option<(u32, u32, bool)> {
    let &[_, _, _, _, bits, height_1, height_2, width_1, width_2, colors, ref parts @ ..] = segment else {
        return None;
    };
    let (width, height) = (u16::from_be_bytes([width_1, width_2]), u16::from_be_bytes([height_1, height_2]));
    // Colours stored as plain red, green and blue have no sign of it that a PDF would show.
    let is_plain_rgb = parts.iter().step_by(3).eq(b"RGB");
    let fits = bits == 8 && width > 0 && height > 0 && !is_plain_rgb && [1, 3].contains(&colors);
    fits.then(|| (width.into(), height.into(), colors == 1))
}

/// How far the picture data goes before the next marker.
fn scan_length(data: &[u8]) -> Option<usize> {
    // In picture data, 0xFF is followed by zero or by one of eight restart marks.
    data.windows(2).position(|pair| pair[0] == 0xFF && !matches!(pair[1], 0x00 | 0xD0..=0xD7 | 0xFF))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_copies_and_camera_data_are_dropped() {
        let segment = |marker: u8, contents: &[u8]| {
            let mut segment = vec![0xFF, marker, 0, contents.len() as u8 + 2];
            segment.extend(contents);
            segment
        };
        let frame = segment(0xC0, &[8, 0, 2, 0, 3, 1, 1, 0x11, 0]);
        let original = [
            START.to_vec(),
            segment(JFIF, b"JFIF\0\x01\x02\0\0\x01\0\x01\x01\x01SECRET"),
            segment(JFIF, b"JFXX\0SECRET"),
            segment(ADOBE, b"SECRET"),
            segment(0xE1, b"Exif\0\0SECRET"),
            segment(COMMENT, b"SECRET"),
            frame.clone(),
            segment(SCAN, &[1, 1, 0, 0, 63, 0]),
            vec![1, 2, 0xFF, 0, 3, 0xFF, END],
            b"SECRET".to_vec(),
        ]
        .concat();

        let jpeg = without_metadata(&original).unwrap();

        assert_eq!((jpeg.width, jpeg.height, jpeg.is_gray), (3, 2, true));
        assert!(!jpeg.data.windows(6).any(|part| part == b"SECRET"));
        assert!(jpeg.data[2..].starts_with(b"\xFF\xE0\0\x10JFIF\0\x01\x02\0\0\x01\0\x01\0\0"));
        assert!(jpeg.data.windows(frame.len()).any(|part| part == frame));
    }

    #[test]
    fn a_jpeg_that_is_cut_off_is_refused() {
        assert!(without_metadata(&[0xFF, 0xD8, 0xFF]).is_none());
        assert!(without_metadata(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]).is_none());
        assert!(without_metadata(b"not a picture").is_none());
    }
}

//! Synthetic coverage-atlas accounting. Glyph rectangles are modeled, not rasterized.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

const PAGE_SIDE: u32 = 512;
const PAGE_LIMIT: usize = 4;
const PADDING: u32 = 1;
const PPEM: [u32; 18] = [
    8, 10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 128,
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Key {
    face: u8,
    glyph: u16,
    ppem: u32,
}

fn bucket(target: f64) -> Option<u32> {
    if !target.is_finite() || target <= 0.0 {
        return None;
    }
    Some(
        PPEM.into_iter()
            .find(|&value| f64::from(value) >= target)
            .unwrap_or(128),
    )
}

fn rectangle(key: Key) -> [u32; 2] {
    // An intentionally uneven mix spanning widths 40–80% and heights
    // 55–95% of the em. These ratios are inputs, independent of any real font.
    let id = u32::from(key.glyph);
    let width = (key.ppem * (40 + id % 41)).div_ceil(100);
    let height = (key.ppem * (55 + (id * 7) % 41)).div_ceil(100);
    [width + PADDING * 2, height + PADDING * 2]
}

#[derive(Default)]
struct ShelfPage {
    x: u32,
    y: u32,
    row_height: u32,
}

impl ShelfPage {
    fn insert(&mut self, [width, height]: [u32; 2]) -> bool {
        let (x, y, row_height) = if self.x + width > PAGE_SIDE {
            (0, self.y + self.row_height, 0)
        } else {
            (self.x, self.y, self.row_height)
        };
        if y + height > PAGE_SIDE {
            return false;
        }
        *self = Self {
            x: x + width,
            y,
            row_height: row_height.max(height),
        };
        true
    }
}

#[derive(Default)]
struct Atlas {
    pages: Vec<ShelfPage>,
    keys: BTreeSet<Key>,
    padded_pixels: u32,
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Counts {
    hits: u32,
    inserted: u32,
    rejected: u32,
    uploaded_bytes: u32,
}

impl Atlas {
    fn request(&mut self, key: Key, counts: &mut Counts) {
        if self.keys.contains(&key) {
            counts.hits += 1;
            return;
        }
        let bounds = rectangle(key);
        if !self.pages.iter_mut().any(|page| page.insert(bounds)) {
            if self.pages.len() == PAGE_LIMIT {
                counts.rejected += 1;
                return;
            }
            let mut page = ShelfPage::default();
            assert!(page.insert(bounds));
            self.pages.push(page);
        }
        self.keys.insert(key);
        counts.inserted += 1;
        let bytes = bounds[0] * bounds[1]; // One R8 byte per texel, including the guard.
        self.padded_pixels += bytes;
        counts.uploaded_bytes += bytes;
    }

    fn text(&mut self, label: &str, ppem: u32, counts: &mut Counts) {
        // The fixture uses a distinct synthetic glyph ID for each nonspace
        // scalar. Production inputs would be positioned glyph IDs from shaping.
        for scalar in label.chars().filter(|&ch| ch != ' ') {
            self.request(
                Key {
                    face: 0,
                    glyph: u16::try_from(u32::from(scalar)).unwrap(),
                    ppem,
                },
                counts,
            );
        }
    }

    fn report(&self, stage: &str, counts: &Counts) {
        let bytes = self.pages.len() as u32 * PAGE_SIDE * PAGE_SIDE;
        let occupancy = 100.0 * f64::from(self.padded_pixels) / f64::from(bytes);
        println!(
            "{stage},{},{},{},{},{},{},{occupancy:.3}",
            counts.hits,
            counts.inserted,
            counts.rejected,
            counts.uploaded_bytes,
            self.pages.len(),
            bytes,
        );
    }
}

fn main() {
    println!(
        "stage,hits,new,rejected,padded_upload_bytes,pages,allocated_r8_bytes,padded_occupancy_percent"
    );
    let mut atlas = Atlas::default();
    let hud = "Penger: 0";
    let mut counts = Counts::default();
    atlas.text(hud, bucket(18.0).unwrap(), &mut counts);
    atlas.report("hud_cold", &counts);

    let mut counts = Counts::default();
    for _ in 0..120 {
        atlas.text(hud, 18, &mut counts);
    }
    atlas.report("hud_repeated_120", &counts);

    let mut counts = Counts::default();
    for sec in 0..120 {
        atlas.text(
            &format!("Tid {:02}:{:02}", sec / 60, sec % 60),
            18,
            &mut counts,
        );
    }
    atlas.report("timer_120_seconds", &counts);

    let mut counts = Counts::default();
    for label in ["Spill", "Kjøp", "Æ Ø Å", "Avslutt"] {
        atlas.text(label, bucket(18.0 * 1.25).unwrap(), &mut counts);
    }
    atlas.report("menu_dpi_125", &counts);

    let mut counts = Counts::default();
    for label in [hud, "Tid 02:00", "Spill", "Kjøp", "Æ Ø Å", "Avslutt"] {
        atlas.text(label, bucket(18.0 * 2.0).unwrap(), &mut counts);
    }
    atlas.report("hud_and_menu_dpi_200", &counts);

    let mut counts = Counts::default();
    for ppem in [24, 40, 80, 128] {
        for glyph in 1000..1256 {
            atlas.request(
                Key {
                    face: 1,
                    glyph,
                    ppem,
                },
                &mut counts,
            );
        }
    }
    atlas.report("bounded_distinct_ids", &counts);

    let mut counts = Counts::default();
    atlas.text(hud, 18, &mut counts);
    atlas.report("hud_after_exhaustion", &counts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_bounded_size_and_rejects_invalid_targets() {
        assert_eq!(bucket(18.0 * 1.25), Some(24));
        assert_eq!(bucket(18.0 * 2.0), Some(40));
        assert_eq!(bucket(18.0), Some(18));
        assert_eq!(bucket(18.0001), Some(20));
        assert_eq!(bucket(1.0), Some(8));
        assert_eq!(bucket(1000.0), Some(128));
        assert_eq!(bucket(f64::NAN), None);
        assert_eq!(bucket(0.0), None);
    }

    #[test]
    fn face_and_size_are_part_of_identity_and_hits_upload_nothing() {
        let mut atlas = Atlas::default();
        let mut counts = Counts::default();
        let key = Key {
            face: 0,
            glyph: 65,
            ppem: 18,
        };
        atlas.request(key, &mut counts);
        atlas.request(key, &mut counts);
        atlas.request(Key { face: 1, ..key }, &mut counts);
        atlas.request(Key { ppem: 24, ..key }, &mut counts);
        assert_eq!((counts.hits, counts.inserted, counts.rejected), (1, 3, 0));
        let [w, h] = rectangle(key);
        let [w2, h2] = rectangle(Key { ppem: 24, ..key });
        assert_eq!(counts.uploaded_bytes, 2 * w * h + w2 * h2);
    }

    #[test]
    fn allocation_failure_keeps_old_keys_and_page_bound() {
        let mut atlas = Atlas::default();
        let mut counts = Counts::default();
        for glyph in 0..1024 {
            atlas.request(
                Key {
                    face: 0,
                    glyph,
                    ppem: 128,
                },
                &mut counts,
            );
        }
        assert_eq!(counts.inserted + counts.rejected, 1024);
        assert!(counts.rejected > 0);
        assert_eq!(atlas.pages.len(), PAGE_LIMIT);
        assert!(atlas.padded_pixels <= PAGE_LIMIT as u32 * PAGE_SIDE * PAGE_SIDE);
        let mut reuse = Counts::default();
        atlas.request(
            Key {
                face: 0,
                glyph: 0,
                ppem: 128,
            },
            &mut reuse,
        );
        assert_eq!(
            reuse,
            Counts {
                hits: 1,
                ..Counts::default()
            }
        );
    }
}

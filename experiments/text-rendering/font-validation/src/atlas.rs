//! The 011D.1 shelf model, adapted to use actual mask dimensions.

use std::collections::BTreeSet;
use std::io::{self, Write};

use swash::shape::ShapeContext;

use crate::face::{Face, Raster, shape};
use crate::layout::bucket;

const SIDE: u32 = 512;
const PAGE_LIMIT: usize = 4;
const KEY_LIMIT: usize = 4096;

#[derive(Default)]
struct Page {
    x: u32,
    y: u32,
    row_height: u32,
}

impl Page {
    fn insert(&mut self, [width, height]: [u32; 2]) -> bool {
        let (x, y, row_height) = if self.x + width > SIDE {
            (0, self.y + self.row_height, 0)
        } else {
            (self.x, self.y, self.row_height)
        };
        if y + height > SIDE {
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
struct Model {
    pages: Vec<Page>,
    keys: BTreeSet<(u16, u32)>,
    empty: usize,
    occupied: u32,
}

#[derive(Default)]
struct Counts {
    hits: u32,
    masks: u32,
    empty: u32,
    rejected: u32,
    bytes: u32,
}

impl Model {
    fn line(
        &mut self,
        face: &Face,
        shaper: &mut ShapeContext,
        raster: &mut Raster,
        text: &str,
        ppem: u32,
        counts: &mut Counts,
    ) -> io::Result<()> {
        let (mut attempted, mut uploaded) = (0, 0);
        let glyphs = shape(shaper, face.font(), text, 18.0, &[]);
        assert!(glyphs.len() <= 8192);
        for glyph in glyphs {
            let key = (glyph.id, ppem);
            if self.keys.contains(&key) {
                counts.hits += 1;
                continue;
            }
            if self.keys.len() == KEY_LIMIT || attempted == 64 {
                counts.rejected += 1;
                continue;
            }
            attempted += 1;
            let Some((placement, _)) = raster
                .mask(face.font(), glyph.id, ppem, false)
                .map_err(io::Error::other)?
            else {
                self.keys.insert(key);
                self.empty += 1;
                counts.empty += 1;
                continue;
            };
            let size = [placement.width + 2, placement.height + 2];
            let bytes = size[0] * size[1];
            if uploaded + bytes > 256 * 1024 {
                counts.rejected += 1;
                continue;
            }
            if !self.pages.iter_mut().any(|page| page.insert(size)) {
                if self.pages.len() == PAGE_LIMIT {
                    counts.rejected += 1;
                    continue;
                }
                let mut page = Page::default();
                assert!(page.insert(size));
                self.pages.push(page);
            }
            self.keys.insert(key);
            self.occupied += bytes;
            uploaded += bytes;
            counts.bytes += bytes;
            counts.masks += 1;
        }
        Ok(())
    }
}

pub fn report(out: &mut impl Write, face: &Face) -> io::Result<()> {
    let mut atlas = Model::default();
    let mut shaper = ShapeContext::new();
    let mut raster = Raster::default();
    writeln!(
        out,
        "stage,hits,misses,new_masks,new_empty,rejected,unique_keys,empty_keys,padded_upload_bytes,pages,allocated_r8_bytes,occupancy_percent"
    )?;
    let hud = "Survival time: 00:00";
    let menu = ["Play", "Kjøp", "Coins: 123", "Vær så god!", "æ ø å Æ Ø Å"];
    let timer = (0..120)
        .map(|s| format!("Survival time: {:02}:{:02}", s / 60, s % 60))
        .collect::<Vec<_>>();
    let coins = (0..120)
        .map(|value| format!("Coins: {}", value * 3))
        .collect::<Vec<_>>();
    let timer_refs = timer.iter().map(String::as_str).collect::<Vec<_>>();
    let coin_refs = coins.iter().map(String::as_str).collect::<Vec<_>>();
    let stages = [
        ("hud_cold", &[hud][..], 18, 1),
        ("hud_repeated", &[hud][..], 18, 120),
        ("timer_120_values", &timer_refs, 18, 1),
        ("coins_120_values", &coin_refs, 18, 1),
        ("menu_100", &menu, 18, 1),
        ("menu_125", &menu, bucket(18.0, 1.25).unwrap(), 1),
        ("menu_150", &menu, bucket(18.0, 1.5).unwrap(), 1),
        ("menu_200", &menu, bucket(18.0, 2.0).unwrap(), 1),
        ("menu_world_zoom", &menu, bucket(18.0, 3.25).unwrap(), 1),
    ];
    for (stage, labels, ppem, repeats) in stages {
        let mut counts = Counts::default();
        for _ in 0..repeats {
            for label in labels {
                atlas.line(face, &mut shaper, &mut raster, label, ppem, &mut counts)?;
            }
        }
        let bytes = atlas.pages.len() as u32 * SIDE * SIDE;
        writeln!(
            out,
            "{stage},{},{},{},{},{},{},{},{},{},{},{:.3}",
            counts.hits,
            counts.masks + counts.empty + counts.rejected,
            counts.masks,
            counts.empty,
            counts.rejected,
            atlas.keys.len(),
            atlas.empty,
            counts.bytes,
            atlas.pages.len(),
            bytes,
            f64::from(atlas.occupied) * 100.0 / f64::from(bytes)
        )?;
    }
    Ok(())
}

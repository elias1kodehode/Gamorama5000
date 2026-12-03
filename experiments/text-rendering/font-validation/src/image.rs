use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use crate::face::{Face, Raster};
use crate::layout::Layout;

pub struct Canvas {
    width: usize,
    height: usize,
    rgb: Vec<[u8; 3]>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            rgb: vec![[250, 249, 245]; width * height],
        }
    }

    fn pixel(&mut self, x: i32, y: i32, color: [u8; 3], coverage: u8) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let pixel = &mut self.rgb[y as usize * self.width + x as usize];
        for (target, source) in pixel.iter_mut().zip(color) {
            let alpha = u16::from(coverage);
            *target = ((u16::from(*target) * (255 - alpha) + u16::from(source) * alpha + 127) / 255)
                as u8;
        }
    }

    pub fn baseline(&mut self, from: i32, to: i32, y: i32) {
        for x in from..to {
            if (x / 4) % 2 == 0 {
                self.pixel(x, y, [0, 118, 133], 145);
            }
        }
        for k in -4..=4 {
            self.pixel(from, y + k, [0, 118, 133], 255);
        }
    }

    pub fn text(
        &mut self,
        layout: &Layout,
        face: &Face,
        raster: &mut Raster,
        ppem: u32,
        first_baseline: [i32; 2],
        magnify: u32,
    ) -> io::Result<()> {
        let ratio = ppem as f32 / layout.size_em;
        let baseline = layout.lines.first().map_or(0.0, |line| line.baseline);
        for glyph in &layout.glyphs {
            let [x, y] = glyph.origin;
            let x = first_baseline[0] + (x * ratio).round() as i32 * magnify as i32;
            let y = first_baseline[1] + ((y - baseline) * ratio).round() as i32 * magnify as i32;
            let Some((p, bytes)) = raster
                .mask(face.font(), glyph.shaped.id, ppem, false)
                .map_err(io::Error::other)?
            else {
                continue;
            };
            for (i, coverage) in bytes.iter().enumerate() {
                let dx = p.left + (i % p.width as usize) as i32;
                let dy = -p.top + (i / p.width as usize) as i32;
                for dy2 in 0..magnify as i32 {
                    for dx2 in 0..magnify as i32 {
                        self.pixel(
                            x + dx * magnify as i32 + dx2,
                            y + dy * magnify as i32 + dy2,
                            [28, 31, 38],
                            *coverage,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    pub fn write(&self, path: &Path) -> io::Result<()> {
        let mut out = io::BufWriter::new(File::create(path)?);
        write!(out, "P6\n{} {}\n255\n", self.width, self.height)?;
        out.write_all(self.rgb.as_flattened())
    }
}

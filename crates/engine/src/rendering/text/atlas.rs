use std::collections::HashMap;

use super::Bucket;
use crate::text::{FontHandle, MaskInfo, RasterError};

pub(in crate::rendering) const PAGE_SIZE: u16 = 512;
pub(in crate::rendering) const MAX_PAGES: usize = 4;
const MAX_ENTRIES: usize = 4096;
const MAX_ATTEMPTS: u32 = 64;
const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Key {
    pub face: FontHandle,
    pub id: u16,
    // Static single-face TrueType, alpha, unhinted, zero phase are invariant.
    pub bucket: Bucket,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::rendering) struct Tile {
    pub page: u8,
    pub origin: [u16; 2],
    pub mask: MaskInfo,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::rendering) enum Rejection {
    EntriesFull,
    PagesFull,
    Raster(RasterError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Entry {
    Resident(Tile),
    Empty,
    Rejected(Rejection),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Shelf {
    x: u16,
    y: u16,
    height: u16,
}

impl Shelf {
    // Work on a copy. An unsuccessful wrap or upload leaves this page intact.
    fn place(mut self, [w, h]: [u16; 2]) -> Option<([u16; 2], Self)> {
        if self.x + w > PAGE_SIZE {
            self.y += self.height;
            self.x = 0;
            self.height = 0;
        }
        if self.y + h > PAGE_SIZE {
            return None;
        }
        let origin = [self.x, self.y];
        self.x += w;
        self.height = self.height.max(h);
        Some((origin, self))
    }
}

#[derive(Default)]
pub(super) struct Redraw {
    pub hits: u32,
    pub misses: u32,
    pub attempts: u32,
    pub new_residents: u32,
    pub accepted_bytes: usize,
}

#[derive(Default)]
pub(super) struct Atlas {
    entries: HashMap<Key, Entry>,
    pages: [Shelf; MAX_PAGES],
    pub page_count: usize,
    pub occupied: usize,
    pub redraw: Redraw,
}

impl Atlas {
    #[cfg(feature = "profiling")]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub fn begin_redraw(&mut self) {
        self.redraw = Redraw::default();
    }

    /// None means temporary budget/allocation deferral. An upload error aborts
    /// preparation; neither the proposed shelf cursor nor the cache entry is published.
    pub fn resolve<'a, E>(
        &mut self,
        key: Key,
        known_empty: bool,
        raster: impl FnOnce() -> Result<(MaskInfo, &'a [u8]), RasterError>,
        upload: impl FnOnce(Tile, &[u8]) -> Result<(), E>,
    ) -> Result<Option<Entry>, E> {
        if let Some(&entry) = self.entries.get(&key) {
            self.redraw.hits = self.redraw.hits.saturating_add(1);
            return Ok(Some(entry));
        }
        self.redraw.misses = self.redraw.misses.saturating_add(1);
        if self.entries.len() == MAX_ENTRIES {
            return Ok(Some(Entry::Rejected(Rejection::EntriesFull)));
        }
        if self.entries.try_reserve(1).is_err() {
            return Ok(None);
        }
        let entry = if known_empty {
            Entry::Empty
        } else if self.occupied == MAX_PAGES * usize::from(PAGE_SIZE).pow(2) {
            return Ok(Some(Entry::Rejected(Rejection::PagesFull)));
        } else {
            if self.redraw.attempts == MAX_ATTEMPTS || self.redraw.accepted_bytes == MAX_BYTES {
                return Ok(None);
            }
            self.redraw.attempts += 1;
            match raster() {
                Ok((mask, bytes)) => {
                    let Some((tile, next_shelf)) = self.placement(mask) else {
                        let rejected = Entry::Rejected(Rejection::PagesFull);
                        self.entries.insert(key, rejected);
                        return Ok(Some(rejected));
                    };
                    if bytes.len() > MAX_BYTES - self.redraw.accepted_bytes {
                        return Ok(None);
                    }
                    upload(tile, bytes)?;
                    let page = usize::from(tile.page);
                    self.pages[page] = next_shelf;
                    self.page_count = self.page_count.max(page + 1);
                    self.occupied += bytes.len();
                    self.redraw.accepted_bytes += bytes.len();
                    self.redraw.new_residents += 1;
                    Entry::Resident(tile)
                }
                Err(RasterError::Allocation) => return Ok(None),
                Err(error) => Entry::Rejected(Rejection::Raster(error)),
            }
        };
        self.entries.insert(key, entry);
        Ok(Some(entry))
    }

    fn placement(&self, mask: MaskInfo) -> Option<(Tile, Shelf)> {
        let candidates = (self.page_count + 1).min(MAX_PAGES);
        self.pages[..candidates]
            .iter()
            .enumerate()
            .find_map(|(page, shelf)| {
                let (origin, next) = shelf.place(mask.size)?;
                Some((
                    Tile {
                        page: page as u8,
                        origin,
                        mask,
                    },
                    next,
                ))
            })
    }
}

#[cfg(test)]
mod tests;

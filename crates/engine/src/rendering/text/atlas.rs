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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CacheEntry {
    entry: Entry,
    last_used: u64,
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum RedrawBudget {
    #[default]
    Bounded,
    Unbounded,
}

#[derive(Default)]
pub(super) struct Redraw {
    pub hits: u32,
    pub misses: u32,
    pub attempts: u32,
    pub new_residents: u32,
    pub accepted_bytes: usize,
}

pub(super) struct Atlas {
    entries: HashMap<Key, CacheEntry>,
    pages: [Shelf; MAX_PAGES],
    page_last_used: [u64; MAX_PAGES],
    page_occupied: [usize; MAX_PAGES],
    redraw_epoch: u64,
    has_transient_rejections: bool,
    budget: RedrawBudget,
    pub page_count: usize,
    pub occupied: usize,
    pub redraw: Redraw,
}

impl Default for Atlas {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            pages: [Shelf::default(); MAX_PAGES],
            page_last_used: [0; MAX_PAGES],
            page_occupied: [0; MAX_PAGES],
            redraw_epoch: 1,
            has_transient_rejections: false,
            budget: RedrawBudget::Bounded,
            page_count: 0,
            occupied: 0,
            redraw: Redraw::default(),
        }
    }
}

impl Atlas {
    #[cfg(feature = "profiling")]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub fn begin_redraw(&mut self) {
        self.begin_redraw_with_budget(RedrawBudget::Bounded);
    }

    pub fn begin_redraw_with_budget(&mut self, budget: RedrawBudget) {
        self.redraw = Redraw::default();
        self.budget = budget;
        self.redraw_epoch = self.redraw_epoch.saturating_add(1);
        if self.has_transient_rejections {
            self.clear_transient_rejections();
        }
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
        if let Some(cached) = self.entries.get_mut(&key) {
            cached.last_used = self.redraw_epoch;
            if let Entry::Resident(tile) = cached.entry {
                self.page_last_used[usize::from(tile.page)] = self.redraw_epoch;
            }
            self.redraw.hits = self.redraw.hits.saturating_add(1);
            return Ok(Some(cached.entry));
        }
        self.redraw.misses = self.redraw.misses.saturating_add(1);
        if self.entries.len() == MAX_ENTRIES && !self.reclaim_entry_slot() {
            return Ok(Some(Entry::Rejected(Rejection::EntriesFull)));
        }
        if self.entries.try_reserve(1).is_err() {
            return Ok(None);
        }
        let entry = if known_empty {
            Entry::Empty
        } else if self.occupied == MAX_PAGES * usize::from(PAGE_SIZE).pow(2)
            && self.lru_reclaimable_page().is_none()
        {
            return Ok(Some(Entry::Rejected(Rejection::PagesFull)));
        } else {
            if self.budget == RedrawBudget::Bounded
                && (self.redraw.attempts == MAX_ATTEMPTS || self.redraw.accepted_bytes == MAX_BYTES)
            {
                return Ok(None);
            }
            self.redraw.attempts += 1;
            match raster() {
                Ok((mask, bytes)) => {
                    if self.budget == RedrawBudget::Bounded
                        && bytes.len() > MAX_BYTES - self.redraw.accepted_bytes
                    {
                        return Ok(None);
                    }
                    let (tile, next_shelf, reclaimed_page) =
                        if let Some((tile, next_shelf)) = self.placement(mask) {
                            (tile, next_shelf, None)
                        } else if let Some(victim) = self.lru_reclaimable_page()
                            && let Some((origin, next_shelf)) = Shelf::default().place(mask.size)
                        {
                            (
                                Tile {
                                    page: victim as u8,
                                    origin,
                                    mask,
                                },
                                next_shelf,
                                Some(victim),
                            )
                        } else {
                            let rejected = Entry::Rejected(Rejection::PagesFull);
                            self.entries.insert(
                                key,
                                CacheEntry {
                                    entry: rejected,
                                    last_used: self.redraw_epoch,
                                },
                            );
                            self.has_transient_rejections = true;
                            return Ok(Some(rejected));
                        };
                    upload(tile, bytes)?;
                    if let Some(victim) = reclaimed_page {
                        self.reclaim_page(victim);
                    }
                    let page = usize::from(tile.page);
                    self.pages[page] = next_shelf;
                    self.page_count = self.page_count.max(page + 1);
                    self.page_occupied[page] += bytes.len();
                    self.occupied += bytes.len();
                    self.page_last_used[page] = self.redraw_epoch;
                    self.redraw.accepted_bytes += bytes.len();
                    self.redraw.new_residents += 1;
                    Entry::Resident(tile)
                }
                Err(RasterError::Allocation) => return Ok(None),
                Err(error) => Entry::Rejected(Rejection::Raster(error)),
            }
        };
        self.entries.insert(
            key,
            CacheEntry {
                entry,
                last_used: self.redraw_epoch,
            },
        );
        Ok(Some(entry))
    }

    fn clear_transient_rejections(&mut self) {
        self.entries.retain(|_, cached| {
            !matches!(
                cached.entry,
                Entry::Rejected(Rejection::PagesFull | Rejection::EntriesFull)
            )
        });
        self.has_transient_rejections = false;
    }

    fn lru_reclaimable_page(&self) -> Option<usize> {
        (0..self.page_count)
            .filter(|&page| self.page_last_used[page] < self.redraw_epoch)
            .min_by_key(|&page| (self.page_last_used[page], page))
    }

    fn reclaim_page(&mut self, page: usize) {
        let target = page as u8;
        self.entries.retain(|_, cached| {
            !matches!(cached.entry, Entry::Resident(tile) if tile.page == target)
                && !matches!(
                    cached.entry,
                    Entry::Rejected(Rejection::PagesFull | Rejection::EntriesFull)
                )
        });
        self.has_transient_rejections = false;
        self.occupied -= self.page_occupied[page];
        self.page_occupied[page] = 0;
        self.pages[page] = Shelf::default();
        self.page_last_used[page] = 0;
    }

    fn reclaim_entry_slot(&mut self) -> bool {
        if self.has_transient_rejections {
            self.entries.retain(|_, cached| {
                cached.last_used == self.redraw_epoch
                    || !matches!(
                        cached.entry,
                        Entry::Rejected(Rejection::PagesFull | Rejection::EntriesFull)
                    )
            });
            self.has_transient_rejections = self.entries.values().any(|cached| {
                matches!(
                    cached.entry,
                    Entry::Rejected(Rejection::PagesFull | Rejection::EntriesFull)
                )
            });
            if self.entries.len() < MAX_ENTRIES {
                return true;
            }
        }
        let inactive_non_resident = self
            .entries
            .iter()
            .filter(|(_, cached)| {
                cached.last_used < self.redraw_epoch && !matches!(cached.entry, Entry::Resident(_))
            })
            .min_by_key(|(_, cached)| cached.last_used)
            .map(|(&key, _)| key);
        if let Some(victim) = inactive_non_resident {
            self.entries.remove(&victim);
            return true;
        }
        if let Some(victim_page) = self.lru_reclaimable_page() {
            self.reclaim_page(victim_page);
            return self.entries.len() < MAX_ENTRIES;
        }
        false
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

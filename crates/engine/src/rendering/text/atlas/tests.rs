use super::*;
use crate::text::tests::catalog;

fn key(face: FontHandle, id: u16) -> Key {
    Key {
        face,
        id,
        bucket: Bucket(18),
    }
}

fn admit(atlas: &mut Atlas, key: Key, size: [u16; 2]) -> Option<Entry> {
    let bytes = vec![0; usize::from(size[0]) * usize::from(size[1])];
    atlas
        .resolve(
            key,
            false,
            || {
                Ok((
                    MaskInfo {
                        size,
                        left: 0,
                        top: 0,
                    },
                    &bytes,
                ))
            },
            |_, _| Ok::<_, ()>(()),
        )
        .unwrap()
}

fn cached(atlas: &mut Atlas, key: Key) -> Option<Entry> {
    atlas
        .resolve::<()>(
            key,
            false,
            || panic!("unexpected raster"),
            |_, _| panic!("unexpected upload"),
        )
        .unwrap()
}

#[test]
fn empty_entries_exhaust_metadata_without_pages() {
    let (_, face) = catalog();
    let mut atlas = Atlas::default();
    for id in 0..4096 {
        let entry = atlas
            .resolve::<()>(key(face, id), true, || panic!(), |_, _| panic!())
            .unwrap();
        assert_eq!(entry, Some(Entry::Empty));
    }
    assert_eq!(
        cached(&mut atlas, key(face, 4096)),
        Some(Entry::Rejected(Rejection::EntriesFull))
    );
    assert_eq!(cached(&mut atlas, key(face, 42)), Some(Entry::Empty));
    assert_eq!(
        (
            atlas.entries.len(),
            atlas.page_count,
            atlas.occupied,
            atlas.redraw.attempts
        ),
        (4096, 0, 0, 0)
    );
}

#[test]
fn failed_rasters_spend_attempts_and_permanent_failures_are_memoized() {
    let (_, face) = catalog();
    let mut atlas = Atlas::default();
    let failed = Some(Entry::Rejected(Rejection::Raster(
        RasterError::InvalidOutline,
    )));
    for id in 0..64 {
        let result = atlas
            .resolve::<()>(
                key(face, id),
                false,
                || Err(RasterError::InvalidOutline),
                |_, _| panic!(),
            )
            .unwrap();
        assert_eq!(result, failed);
    }
    assert_eq!(cached(&mut atlas, key(face, 64)), None);
    assert_eq!(atlas.redraw.attempts, 64);
    atlas.begin_redraw();
    assert_eq!(cached(&mut atlas, key(face, 0)), failed);
    assert!(matches!(
        admit(&mut atlas, key(face, 64), [3, 3]),
        Some(Entry::Resident(_))
    ));
    assert_eq!(atlas.redraw.attempts, 1);
}

#[test]
fn upload_budget_defers_without_moving_shelves() {
    let (_, face) = catalog();
    let mut atlas = Atlas::default();
    for id in 0..3 {
        admit(&mut atlas, key(face, id), [256, 256]);
    }
    admit(&mut atlas, key(face, 3), [255, 256]);
    let before = (atlas.pages, atlas.entries.len(), atlas.occupied);
    assert_eq!(admit(&mut atlas, key(face, 4), [17, 17]), None);
    assert_eq!(before, (atlas.pages, atlas.entries.len(), atlas.occupied));
    assert_eq!(atlas.redraw.accepted_bytes, MAX_BYTES - 256);
    atlas.begin_redraw();
    assert!(matches!(
        admit(&mut atlas, key(face, 4), [17, 17]),
        Some(Entry::Resident(_))
    ));
}

#[test]
fn exact_page_and_payload_limits_preserve_every_placement() {
    let (_, face) = catalog();
    let mut atlas = Atlas::default();
    let mut saved = Vec::new();
    for id in 0..16 {
        if id % 4 == 0 {
            atlas.begin_redraw();
        }
        let entry = admit(&mut atlas, key(face, id), [256, 256]);
        let Some(Entry::Resident(tile)) = entry else {
            panic!()
        };
        assert_eq!(tile.page, (id / 4) as u8);
        assert_eq!(tile.origin, [(id % 2) * 256, ((id % 4) / 2) * 256]);
        saved.push(entry);
        if id == 3 {
            assert_eq!(atlas.redraw.accepted_bytes, MAX_BYTES);
            assert_eq!(cached(&mut atlas, key(face, 20)), None);
        }
    }
    atlas.begin_redraw();
    assert_eq!(
        cached(&mut atlas, key(face, 16)),
        Some(Entry::Rejected(Rejection::PagesFull))
    );
    for (id, expected) in saved.into_iter().enumerate() {
        assert_eq!(cached(&mut atlas, key(face, id as u16)), expected);
    }
    assert_eq!(
        (atlas.page_count, atlas.occupied, atlas.redraw.attempts),
        (4, 1_048_576, 0)
    );
    println!(
        "atlas_full pages={} padded_texels={} hits={} attempts={} accepted_bytes={}",
        atlas.page_count,
        atlas.occupied,
        atlas.redraw.hits,
        atlas.redraw.attempts,
        atlas.redraw.accepted_bytes
    );
}

#[test]
fn fragmented_exhaustion_rejects_one_size_and_a_smaller_tile_still_fits() {
    let (_, face) = catalog();
    let mut atlas = Atlas::default();
    for id in 0..16 {
        if id % 4 == 0 {
            atlas.begin_redraw();
        }
        admit(&mut atlas, key(face, id), [250, 250]);
    }
    atlas.begin_redraw();
    let was = atlas.pages;
    let failed = Some(Entry::Rejected(Rejection::PagesFull));
    assert_eq!(admit(&mut atlas, key(face, 16), [13, 13]), failed);
    assert_eq!(cached(&mut atlas, key(face, 16)), failed);
    assert_eq!(atlas.pages, was);
    assert_eq!(atlas.redraw.attempts, 1);
    let Some(Entry::Resident(tile)) = admit(&mut atlas, key(face, 17), [8, 8]) else {
        panic!()
    };
    assert_eq!((tile.page, tile.origin), (0, [500, 250]));
}

#[test]
fn failed_upload_publishes_nothing_and_retry_reuses_space() {
    let (_, face) = catalog();
    let mut atlas = Atlas::default();
    let result = atlas.resolve(
        key(face, 0),
        false,
        || {
            Ok((
                MaskInfo {
                    size: [4, 4],
                    left: 0,
                    top: 0,
                },
                &[0; 16],
            ))
        },
        |tile, _| {
            assert_eq!(tile.origin, [0, 0]);
            Err("upload failed")
        },
    );
    assert_eq!(result, Err("upload failed"));
    assert_eq!(
        (
            atlas.entries.len(),
            atlas.page_count,
            atlas.occupied,
            atlas.redraw.accepted_bytes
        ),
        (0, 0, 0, 0)
    );
    atlas.begin_redraw();
    let Some(Entry::Resident(tile)) = admit(&mut atlas, key(face, 0), [4, 4]) else {
        panic!()
    };
    assert_eq!(tile.origin, [0, 0]);
}

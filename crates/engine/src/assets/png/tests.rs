use super::*;
use crate::assets::tests::Fixture;
use std::fs;

const RGB: &[u8] = include_bytes!("../../../tests/fixtures/assets/rgb.png");

#[test]
fn exact_color_conversion_preserves_order_and_alpha() {
    for (fixture, expected) in [
        (
            RGB,
            &[
                7, 17, 27, 255, 37, 47, 57, 255, 67, 77, 87, 255, 97, 107, 117, 255,
            ][..],
        ),
        (
            include_bytes!("../../../tests/fixtures/assets/rgba.png"),
            &[4, 8, 12, 16, 32, 64, 128, 255],
        ),
        (
            include_bytes!("../../../tests/fixtures/assets/gray.png"),
            &[
                0, 0, 0, 255, 85, 85, 85, 255, 170, 170, 170, 255, 255, 255, 255, 255,
            ],
        ),
        (
            include_bytes!("../../../tests/fixtures/assets/gray-alpha.png"),
            &[13, 13, 13, 99, 17, 17, 17, 0],
        ),
        (
            include_bytes!("../../../tests/fixtures/assets/rgb-key.png"),
            &[1, 2, 3, 0, 9, 8, 7, 255],
        ),
        (
            include_bytes!("../../../tests/fixtures/assets/palette.png"),
            &[10, 20, 30, 0, 40, 50, 60, 127],
        ),
    ] {
        assert_eq!(decode_png(fixture).unwrap().rgba(), expected);
    }
}

#[test]
fn adam7_preserves_top_down_pixels() {
    let image = decode_png(include_bytes!("../../../tests/fixtures/assets/adam7.png")).unwrap();
    assert_eq!(image.size(), [9, 9]);
    for y in 0..9 {
        for x in 0..9 {
            let value = (11 * x + 17 * y) as u8;
            let start = 4 * (9 * y + x);
            assert_eq!(image.rgba()[start..start + 4], [value, value, value, 255]);
        }
    }
}

#[test]
fn input_and_decoded_resource_limits() {
    assert!(matches!(
        decode_png(&vec![0; ENCODED_LIMIT + 1]).unwrap_err().kind,
        AssetErrorKind::Limit("encoded PNG bytes")
    ));
    assert!(matches!(
        decode_png(include_bytes!(
            "../../../tests/fixtures/assets/oversize.png"
        ))
        .unwrap_err()
        .kind,
        AssetErrorKind::Limit("PNG dimensions")
    ));
    assert!(matches!(
        decode(RGB, None, 1).unwrap_err().kind,
        AssetErrorKind::Limit("PNG dimensions")
    ));
    assert_eq!(rgba_layout([4096, 4096], 4096).unwrap().1, 64 * 1024 * 1024);
    assert!(rgba_layout([0, 1], 4096).is_err());
    assert!(rgba_layout([u32::MAX, u32::MAX], u32::MAX).is_err());
}

#[test]
fn unsupported_and_incomplete_files_do_not_decode() {
    assert!(matches!(
        decode_png(b"JPEG").unwrap_err().kind,
        AssetErrorKind::UnsupportedFormat
    ));
    assert!(matches!(
        decode_png(include_bytes!("../../../tests/fixtures/assets/sixteen.png"))
            .unwrap_err()
            .kind,
        AssetErrorKind::UnsupportedLayout("16-bit samples")
    ));
    let mut unknown = RGB.to_vec();
    unknown.splice(33..33, *b"\x00\x00\x00\x00XXXX\x00\x00\x00\x00");
    assert!(matches!(
        decode_png(&unknown).unwrap_err().kind,
        AssetErrorKind::UnsupportedLayout(_)
    ));
    let mut animated = RGB.to_vec();
    animated.splice(
        33..33,
        *b"\x00\x00\x00\x08acTL\x00\x00\x00\x01\x00\x00\x00\x00\xb4\x2d\xe9\xa0",
    );
    assert!(matches!(
        decode_png(&animated).unwrap_err().kind,
        AssetErrorKind::UnsupportedLayout("animated PNG")
    ));
    for end in [12, 35, RGB.len() - 12, RGB.len() - 1] {
        assert!(decode_png(&RGB[..end]).is_err());
    }
    let mut trailing = RGB.to_vec();
    trailing.push(0);
    assert!(decode_png(&trailing).is_err());
}

#[test]
fn decoder_completion_checks_critical_crcs() {
    for index in [
        RGB.windows(4).position(|chunk| chunk == b"IDAT").unwrap() + 5,
        RGB.len() - 1, // IEND CRC, after the decoded image
    ] {
        let mut bad = RGB.to_vec();
        bad[index] ^= 0x80;
        assert!(matches!(
            decode_png(&bad).unwrap_err().kind,
            AssetErrorKind::Decode(_)
        ));
    }
    assert!(decode_png(RGB).is_ok());
}

#[test]
fn cache_publishes_only_successful_uploads_in_the_right_owner() {
    let fixture = Fixture::new();
    let path = fixture.0.join("sprite.png");
    let broken = fixture.0.join("broken.png");
    fs::write(&path, RGB).unwrap();
    fs::write(&broken, b"bad").unwrap();
    let mut cache = TextureAssets::new(AssetRoot::open(&fixture.0).unwrap());
    let key = AssetPath::new("sprite.png").unwrap();
    let bad_key = AssetPath::new("broken.png").unwrap();
    use TextureFilter::{Linear, Nearest};

    let fail_upload = |_: &DecodedPng| Err(TextureError::Capacity);
    assert!(matches!(
        cache
            .load(70, 4096, key, Nearest, fail_upload)
            .unwrap_err()
            .kind,
        AssetErrorKind::Capacity
    ));
    assert_eq!(cache.uploads(), 0);
    let (first, stats) = cache
        .load(1, 4096, key, Nearest, |image| {
            Ok(TextureHandle::test(1, 0, image.size()))
        })
        .unwrap();
    assert!(!stats.cache_hit);
    assert!(stats.staging_bytes >= RGB.len() + 16);
    assert!(matches!(
        cache
            .load(70, 4096, key, Nearest, |_| panic!("foreign upload"))
            .unwrap_err()
            .kind,
        AssetErrorKind::ForeignOwner
    ));
    let (hit, stats) = cache
        .load(1, 4096, key, Nearest, |_| panic!("duplicate upload"))
        .unwrap();
    assert_eq!(hit, first);
    assert!(stats.cache_hit);
    let (linear, _) = cache
        .load(1, 4096, key, Linear, |image| {
            Ok(TextureHandle::test(1, 1, image.size()))
        })
        .unwrap();
    assert_ne!(first, linear);
    assert!(
        cache
            .load(1, 4096, bad_key, Nearest, |_| panic!("invalid upload"))
            .is_err()
    );
    assert_eq!(cache.uploads(), 2);
    let info = cache
        .metadata()
        .find(|&(handle, _)| handle == first)
        .unwrap()
        .1;
    assert_eq!(info.logical_path, "sprite.png");
    assert_eq!(info.filter, Nearest);
    assert_eq!(info.size, [2, 2]);
    assert_eq!(info.encoded_bytes, RGB.len());
    assert_eq!(info.rgba_bytes, 16);
    fs::write(broken, RGB).unwrap();
    assert!(
        cache
            .load(1, 4096, bad_key, Nearest, |image| {
                Ok(TextureHandle::test(1, 2, image.size()))
            })
            .is_ok()
    );
    assert_eq!(cache.uploads(), 3);
    assert_eq!(
        cache
            .load(1, 4096, key, Nearest, |_| panic!("lost existing asset"))
            .unwrap()
            .0,
        first
    );
}

#[cfg(any(unix, windows))]
#[test]
fn canonical_alias_reuses_the_texture() {
    let fixture = Fixture::new();
    let original = fixture.0.join("original");
    fs::create_dir(&original).unwrap();
    fs::write(original.join("sprite.png"), RGB).unwrap();
    crate::assets::tests::directory_link(&original, &fixture.0.join("alias"));
    let mut cache = TextureAssets::new(AssetRoot::open(&fixture.0).unwrap());
    let filter = TextureFilter::Nearest;
    let (handle, _) = cache
        .load(
            1,
            4096,
            AssetPath::new("original/sprite.png").unwrap(),
            filter,
            |image| Ok(TextureHandle::test(1, 0, image.size())),
        )
        .unwrap();
    let reused = cache
        .load(
            1,
            4096,
            AssetPath::new("alias/sprite.png").unwrap(),
            filter,
            |_| panic!("uploaded canonical alias"),
        )
        .unwrap()
        .0;
    assert_eq!(handle, reused);
    assert_eq!(cache.uploads(), 1);
}

use super::*;
use crate::viewport::{PhysicalPoint, Pick2d};

const PANEL: PhysicalRect = PhysicalRect {
    origin: [31, 37],
    size: [656, 603],
};

fn fixed(placement: CompositePlacement, sampling: CompositeSampling) -> WorldRenderMode {
    WorldRenderMode::Fixed(
        FixedWorldTarget::new([400, 300], sampling, placement, Color::WHITE).unwrap(),
    )
}

#[test]
fn panel_default_and_explicit_full_client_are_equivalent_and_resettable() {
    let mut frame = frame([1031, 731], FIT);
    for mode in [
        WorldRenderMode::Direct,
        fixed(CompositePlacement::IntegerFit, CompositeSampling::Nearest),
    ] {
        frame.set_world_rendering(mode).unwrap();
        let full = frame.prepare().unwrap();
        frame.set_world_panel(Some(frame.metrics().unwrap().full_panel()));
        let explicit = frame.prepare().unwrap();
        assert_eq!(explicit.mapping, full.mapping);
        assert_eq!(explicit.viewport.scissor, full.viewport.scissor);
        frame.start_redraw(None).set_world_panel(Some(PANEL));
        frame.begin_frame(None);
        assert_eq!(frame.prepare().unwrap().mapping.panel(), PANEL);
        frame.start_redraw(None).set_world_panel(None);
        assert_eq!(frame.prepare().unwrap().mapping, full.mapping);
    }
}

#[test]
fn panel_direct_visibility_resolves_fractional_fit_and_logical_extent() {
    let mut frame = frame([1031, 731], FIT);
    frame.set_world_panel(Some(PANEL));
    for dpi in [1.0, 1.25, 1.5, 2.0] {
        frame.observe([1031, 731], dpi, true);
        frame.set_view(FIT, config(FIT).camera);
        let fit = frame.prepare().unwrap();
        assert_eq!(fit.mapping.content().min().0, [31.0, 92.5]);
        assert_eq!(fit.mapping.content().max().0, [687.0, 584.5]);
        assert_eq!(fit.world_viewport.origin, [31.0, 92.5]);
        assert_eq!(
            fit.world_viewport.scissor,
            PhysicalRect {
                origin: [31, 92],
                size: [656, 492]
            }
        );
        assert_eq!(
            fit.mapping.pick(PhysicalPoint([30.99, 100.0])),
            Pick2d::OutsidePanel
        );
        assert_eq!(fit.mapping.pick(PhysicalPoint([31.0, 92.49])), Pick2d::Bar);
        assert_eq!(
            fit.mapping.pick(PhysicalPoint([31.0, 92.5])),
            Pick2d::Inside { world: [0.0, 0.0] }
        );
        assert_eq!(fit.mapping.pick(PhysicalPoint([31.0, 584.5])), Pick2d::Bar);
        assert_eq!(
            fit.mapping
                .physical_to_world_unrestricted(PhysicalPoint([14.6, 92.5]))
                .unwrap()[0]
                .round(),
            -20.0
        );

        frame.set_view(
            Visibility2d::FixedHeight { height: 603.0 },
            fit.mapping.camera(),
        );
        let height = frame.prepare().unwrap();
        assert_eq!(height.mapping.reference_extent(), [656.0, 603.0]);
        assert_eq!(height.world_viewport.scissor, PANEL);
        frame.set_view(Visibility2d::LegacyLogical, fit.mapping.camera());
        let logical = frame.prepare().unwrap();
        assert_eq!(
            logical.mapping.reference_extent(),
            [656.0, 603.0].map(|n| f64::from((n / dpi) as f32))
        );
        assert_eq!(logical.world_viewport.scissor, PANEL);
    }
}

#[test]
fn panel_mapping_uses_pan_zoom_and_rotation_about_its_center() {
    let mut frame = frame([1031, 731], FIT);
    frame.set_world_panel(Some(PANEL));
    frame.set_view(
        FIT,
        Camera2d::new([50.0, -20.0], std::f64::consts::FRAC_PI_2, 2.0).unwrap(),
    );
    let view = frame.prepare().unwrap().mapping;
    // Center (359, 338.5), scale .82 x 2. The inverse camera rotation takes (10, -20) to (-20, -10).
    let mapped = view.world_to_physical([60.0, -40.0]).unwrap();
    assert!((mapped.0[0] - 326.2).abs() < 1e-10 && (mapped.0[1] - 322.1).abs() < 1e-10);
    let Pick2d::Inside { world } = view.pick(mapped) else {
        panic!("inside the offset panel")
    };
    assert!((world[0] - 60.0).abs() < 1e-10 && (world[1] + 40.0).abs() < 1e-10);
}

#[test]
fn panel_fixed_placement_preserves_target_and_odd_remainders() {
    let mut frame = frame([1201, 901], FIT);
    let panel = PhysicalRect {
        origin: [51, 71],
        size: [901, 703],
    };
    frame.set_world_panel(Some(panel));
    let direct = frame.prepare().unwrap();
    for sampling in [CompositeSampling::Nearest, CompositeSampling::Linear] {
        frame
            .set_world_rendering(fixed(CompositePlacement::ContinuousFit, sampling))
            .unwrap();
        let ready = frame.prepare().unwrap();
        assert_eq!(ready.mapping, direct.mapping);
        assert_eq!(
            ready.world_viewport.scissor,
            PhysicalRect {
                origin: [0, 0],
                size: [400, 300]
            }
        );
    }
    frame
        .set_world_rendering(fixed(
            CompositePlacement::IntegerFit,
            CompositeSampling::Nearest,
        ))
        .unwrap();
    let first = frame.prepare().unwrap();
    assert_eq!(first.mapping.panel(), panel);
    assert_eq!(
        first.viewport.scissor,
        PhysicalRect {
            origin: [101, 122],
            size: [800, 600]
        }
    );
    assert_eq!(
        first.mapping.pick(PhysicalPoint([901.0, 400.0])),
        Pick2d::Bar
    );
    assert_eq!(
        first.mapping.pick(PhysicalPoint([952.0, 400.0])),
        Pick2d::OutsidePanel
    );
    frame.set_world_panel(Some(PhysicalRect {
        origin: [71, 91],
        ..panel
    }));
    let moved = frame.prepare().unwrap();
    assert_eq!(moved.mode, first.mode);
    assert_eq!(moved.world_viewport.scissor, first.world_viewport.scissor);
    assert_eq!(moved.viewport.scissor.origin, [121, 142]);
    frame.set_world_panel(Some(PhysicalRect {
        origin: [11, 13],
        size: [399, 603],
    }));
    assert_eq!(
        frame.prepare_world().err().unwrap().0,
        WorldRenderIssue::TooSmall
    );
}

#[test]
fn panel_invalid_and_empty_preparation_preserves_successful_snapshot() {
    let mut frame = frame([1201, 901], FIT);
    frame.did_present(frame.prepare().unwrap());
    let old = frame.last_presented();
    for mode in [
        WorldRenderMode::Direct,
        fixed(CompositePlacement::IntegerFit, CompositeSampling::Nearest),
    ] {
        frame.set_world_rendering(mode).unwrap();
        for panel in [
            PhysicalRect {
                origin: [500, 120],
                size: [0, 400],
            },
            PhysicalRect {
                origin: [1100, 101],
                size: [201, 601],
            },
            PhysicalRect {
                origin: [u32::MAX - 2, 80],
                size: [900, 700],
            },
        ] {
            frame.set_world_panel(Some(panel));
            assert_eq!(
                frame.prepare_world().err(),
                Some((WorldRenderIssue::InvalidDestination, None))
            );
            assert_eq!(frame.last_presented(), old);
        }
    }
    frame.set_world_rendering(WorldRenderMode::Direct).unwrap();
    frame.set_world_panel(Some(PhysicalRect {
        origin: [41, 51],
        size: [100, 100],
    }));
    frame.set_view(
        Visibility2d::Fit {
            reference: [800.0, 0.1],
        },
        config(FIT).camera,
    );
    assert_eq!(
        frame.prepare_world().err(),
        Some((WorldRenderIssue::InvalidDestination, None))
    );
    assert_eq!(frame.last_presented(), old);
    frame.set_view(FIT, config(FIT).camera);
    frame.set_world_panel(Some(PANEL));
    let prepared = frame.prepare().unwrap();
    frame.observe([501, 501], 1.5, true);
    assert!(frame.last_presented().is_none());
    assert_eq!(
        frame.prepare_world().err().unwrap().0,
        WorldRenderIssue::InvalidDestination
    );
    frame.did_present(prepared);
    assert!(frame.last_presented().is_none());
    frame.observe([0, 0], 1.5, false);
    assert_eq!(
        frame.prepare_world().err().unwrap().0,
        WorldRenderIssue::DrawableUnavailable
    );
    frame.observe([1201, 901], 1.0, true);
    assert_eq!(frame.prepare().unwrap().mapping.panel(), PANEL);
}

#[test]
#[ignore = "run separately in release to measure CPU preparation"]
fn panel_preparation_cpu_comparison() {
    use std::{hint::black_box, time::Instant};
    const N: usize = 100_000;
    for (name, mode) in [
        ("direct", WorldRenderMode::Direct),
        (
            "fixed",
            fixed(CompositePlacement::IntegerFit, CompositeSampling::Nearest),
        ),
    ] {
        let mut frame = frame([1201, 901], FIT);
        frame.set_world_rendering(mode).unwrap();
        let panel = frame.metrics().unwrap().full_panel();
        for round in 0..10 {
            for explicit in [round % 2 == 0, round % 2 != 0] {
                for _ in 0..10_000 {
                    frame.set_world_panel(explicit.then_some(panel));
                    black_box(black_box(&frame).prepare_world()).unwrap();
                }
                let start = Instant::now();
                for _ in 0..N {
                    frame.set_world_panel(black_box(explicit.then_some(panel)));
                    black_box(black_box(&frame).prepare_world()).unwrap();
                }
                println!(
                    "panel_cpu|{name}|{round}|{explicit}|{N}|{}",
                    start.elapsed().as_nanos()
                );
            }
        }
    }
}

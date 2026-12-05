use super::*;
use std::cell::RefCell;

const LARGE: [u32; 2] = [4096; 2];
const LARGE_BYTES: u64 = 64 * 1024 * 1024;

#[test]
fn offscreen_panel_moves_keep_the_prepared_target_key_and_reuse_allocation() {
    use crate::presentation::{
        CompositePlacement, CompositeSampling, FixedWorldTarget, PresentationConfig,
        PresentationFrame, WorldRenderMode,
    };
    use crate::viewport::{PhysicalRect, Visibility2d};
    let mut frame = PresentationFrame::new(PresentationConfig {
        visibility: Visibility2d::Fit {
            reference: [800.0, 600.0],
        },
        ..Default::default()
    });
    frame.observe([1301, 901], 1.0, true);
    frame.begin_frame(None);
    let target = FixedWorldTarget::new(
        [400, 300],
        CompositeSampling::Nearest,
        CompositePlacement::IntegerFit,
        crate::Color::WHITE,
    )
    .unwrap();
    frame
        .set_world_rendering(WorldRenderMode::Fixed(target))
        .unwrap();
    let mut pool = Pool::default();
    pool.replace(target.size(), 4096, || Ok(42), |_| panic!("no retirement"))
        .unwrap();
    for x in 1..40 {
        frame.set_world_panel(Some(PhysicalRect {
            origin: [x, 150],
            size: [889, 702],
        }));
        let ready = frame.prepare_world().unwrap();
        assert_eq!(ready.mapping.panel().origin[0], x);
        assert!(pool.matches(ready.world_viewport.scissor.size));
        pool.reuse();
    }
    assert_eq!(pool.active(), Some(&42));
    let stats = pool.stats();
    assert_eq!(
        (stats.allocations, stats.reuses, stats.retirements),
        (1, 39, 0)
    );
}

#[test]
fn offscreen_payload_checks_device_and_exact_budget_boundaries() {
    assert_eq!(payload(LARGE, 4096), Ok(LARGE_BYTES));
    assert_eq!(payload(LARGE, 2048), Err(Issue::DeviceDimensions));
    assert_eq!(payload([0, 400], 4096), Err(Issue::DeviceDimensions));
    assert_eq!(
        payload([u32::MAX; 2], u32::MAX),
        Err(Issue::DeviceDimensions)
    );
    assert_eq!(reserve(LARGE_BYTES, LARGE_BYTES, 0), Ok(BUDGET));
    assert_eq!(reserve(LARGE_BYTES, 0, LARGE_BYTES), Ok(BUDGET));
    assert_eq!(
        reserve(LARGE_BYTES, LARGE_BYTES, 1),
        Err(Issue::PayloadBudget)
    );
    assert_eq!(reserve(u64::MAX, 1, 0), Err(Issue::PayloadBudget));
}

#[test]
fn offscreen_failed_candidate_preserves_the_last_submitted_target() {
    let mut pool = Pool::default();
    pool.replace(
        LARGE,
        4096,
        || Ok("initial"),
        |_| panic!("initial target has no predecessor"),
    )
    .unwrap();
    pool.note_submitted();
    assert_eq!(
        pool.replace(
            [4095, 4096],
            4096,
            || Err(Issue::AllocationFailed),
            |_| panic!("rollback preserves active")
        ),
        Err(Issue::AllocationFailed)
    );
    assert_eq!(pool.active(), Some(&"initial"));
    assert_eq!(pool.stats.active_bytes, LARGE_BYTES);
    assert_eq!(pool.stats.allocations, 1);
    assert_eq!(
        pool.stats.peak_reserved_bytes,
        LARGE_BYTES + 4095 * 4096 * 4
    );
    assert!(!pool.has_retirement());
}

#[test]
fn offscreen_rapid_switches_preserve_a_free_slot_only_after_observed_completion() {
    let mut pool = Pool::default();
    let pending = RefCell::new(None);
    let fence = |token| {
        assert!(pending.borrow_mut().replace(token).is_none());
    };
    pool.replace(LARGE, 4096, || Ok(0), fence).unwrap();
    for i in 1..=32 {
        let size = [4096 - i, 4096];
        pool.note_submitted();
        pool.note_submitted();
        pool.replace(size, 4096, || Ok(i), fence).unwrap();
        let before = pool.stats();
        assert_eq!(before.retired_last_use, u64::from(i) * 2);
        assert!(before.active_bytes + before.retired_bytes <= BUDGET);
        assert!(before.retired_bytes > 0);
        assert!(pool.matches(size)); // Sampling and surface size are deliberately absent.
        pool.reuse();
        assert_eq!(
            pool.replace(LARGE, 4096, || panic!("third resource"), fence),
            Err(Issue::RetirementPending)
        );
        // Returning to Direct can stop drawing immediately. Keep both slots charged.
        pool.retire(fence);
        pool.collect_completed();
        assert_eq!(pool.stats.retired_bytes, before.retired_bytes);
        pending
            .borrow_mut()
            .take()
            .unwrap()
            .store(true, Ordering::Release);
        assert_eq!(pool.stats.retired_bytes, before.retired_bytes);
        pool.collect_completed();
        assert_eq!(pool.stats.completed_last_use, before.retired_last_use);
        assert_eq!(pool.stats.retired_bytes, 0);
        assert_eq!(pool.active(), Some(&i));
    }
    pool.note_submitted();
    pool.retire(fence);
    assert!(pool.active().is_none());
    assert!(pool.stats.retired_bytes > 0);
    assert_eq!(
        pool.replace(LARGE, 4096, || panic!("retirement still charged"), fence),
        Err(Issue::RetirementPending)
    );
    pending
        .borrow_mut()
        .take()
        .unwrap()
        .store(true, Ordering::Release);
    pool.collect_completed();
    pool.replace(LARGE, 4096, || Ok(40), fence).unwrap();
    assert_eq!(pool.stats.retirements, 33);
    assert_eq!(pool.stats.retirement_completions, 33);
    assert!(pool.stats.peak_reserved_bytes <= BUDGET);
}

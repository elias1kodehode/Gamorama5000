# STUDIO-002 checkpoint

## Final handover

Branch `feature/physics-materials-and-impulses`, baseline Git revision `ba41455ad7da9e9aaec9d607729e70d36aaca4b0` plus the verified uncommitted STUDIO-001 working tree. The STUDIO-001 archive and baseline binary identity were verified. The first STUDIO-002 playable source snapshots, screenshots and seal remain in `evidence/studio-002/interaction`.

The production release commits rotation, translation and resize on a captured pointer release within the viewport. Rejection identifies the blocker and preserves history. Escape, native focus loss, release outside the viewport or window, and stylesheet replacement during a drag cancel the preview. The earlier explicit Apply workflow remains available for inspector drafts. The rounded 16 and 20 px native fixtures show complete Add, Remove and Next pair labels with measured content sizing.

The retained UI now includes constrained flex redistribution, measured label sizes, transactional incremental GCSS updates, numerical angle editing, Unicode word editing, two-axis scrollbar support, flat popups and context invocation, tabs, tooltips, a hierarchy inspector and box-model highlighting. The owner-approved Unicode dependency's optional text edge and license notices are preserved.

Final validation reports all 15 gates and 676 all-feature tests and doctests. Pinned physics replays matched. The final release's automatic commit callbacks recorded 4, 0 and 0 physics ticks. Focused tests cover 0, 1, 4 and 5. The same executable passed the component, migration, GCSS reload and legacy input checks. The short resource run verified 46 popup cycles and six stylesheet changes. Data and native captures are under `evidence/studio-002/native`.

Run `cargo run --locked --release -p gamorama5000-sandbox --features text -- --studio` or replace `--studio` with `--ui-lab --watch`. See [REVIEW.md](REVIEW.md) for the evidence and reproduction commands, [Studio](docs/STUDIO.md) for API and owner checks, [GCSS](docs/GCSS.md) for the language reference and the [59-section acceptance audit](docs/STUDIO_002_ACCEPTANCE.md) for outstanding scope. Full assignment acceptance remains open for the advanced controls, layout and verification items recorded there. The consolidated archive and seal are under `evidence/studio-002`.

## Window management and responsive layout extension

The production Studio release starts maximized. `--windowed` requests a 1280 × 720 logical client. The viewport follows the client size, while control and text sizes stay stable. The toolbar wraps and the inspector resizes, scrolls, hides and opens as a compact drawer. Camera centre and logical zoom persist through layout changes. `--ui-scale` is independent of monitor DPI and camera zoom. Native window placement owns restoration. Cross-session persistence was investigated and deferred.

The final release presented at 800 × 600, 1280 × 720, 1920 × 1080, 2560 × 1440, 3840 × 2160 and wide/tall sizes. Screenshots cover the sizes that fit the physical displays. Native tests covered capture, scroll, minimize/restore, maximize, display transfer, paused world preservation, picking and rotation after resize, preview cancellation on resize, and retained name and close confirmation. Both monitors used 100% native DPI. Fractional native DPI passed synthetic coverage. The native 125% UI-scale launch preserved camera zoom.

All 15 current gates passed with 683 all-feature tests and doctests. The legacy native input test passed on the final release. See the [section 22 addendum](docs/STUDIO_002_WINDOW_LAYOUT.md), [Studio guide](docs/STUDIO.md) and `evidence/studio-002/responsive/final`. The previous seal, verification, and native evidence remain archived.

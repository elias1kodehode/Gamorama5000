# Pure viewport mapping and picking

011B implements window-free 2D presentation math in `gamorama5000_engine::viewport`. A `ViewportMapping` captures one validated `WindowMetrics`, one physical panel, the effective camera extent, a continuous content rectangle, its integer pixel coverage and one copy of `Camera2d`. All public mapping operations take shared access. An application can keep an older value while preparing a new one for changed metrics or a moved camera.

The native engine still uses its existing logical-window rendering and cursor handling. The mapping is available for mathematical queries. 011C is the proposed integration with native metrics, redraw, and event routing. [Architecture proposal](VIEWPORT_RENDERING_ARCHITECTURE.md) · [Implementation plan](VIEWPORT_RENDERING_IMPLEMENTATION_PLAN.md)

## API and example

- `WindowMetrics::new([u32; 2], f64) -> Result<WindowMetrics, ViewportError>` validates physical dimensions and the operating-system scale. It exposes physical and logical size, scale, `full_panel()`, and unrestricted `logical_to_physical` / `physical_to_logical` conversions.
- `ViewportMapping::new(WindowMetrics, PhysicalRect, Visibility2d, Camera2d) -> Result<ViewportMapping, ViewportError>` prepares a mapping. Accessors expose `metrics`, `panel`, `content`, `raster_coverage`, `reference_extent` and `camera`.
- `world_to_viewport` / `viewport_to_world`, `viewport_to_physical` / `physical_to_viewport`, and `world_to_physical` / `physical_to_world_unrestricted` are mathematical projections. The caller can use the unrestricted inverse for a captured drag outside the panel. These methods return `Option` to account for numerical failure at the requested point.
- `ViewportMapping::pick(&self, PhysicalPoint) -> Pick2d` tests continuous bounds first. The outcomes are `Inside { world }`, `Bar`, `OutsidePanel` and `Unavailable`. Use `Unavailable` when a caller has no matching mapping or a coordinate cannot be represented. A world coordinate can be passed to a separate object selection query.
- `PresentationIdentity` pairs a `WindowMetricsGeneration` with a distinct `PresentationFrameId`. The caller assigns the two values within one window. A camera may change in a new frame while the metrics generation stays constant. Identity is deliberately supplied outside the map. The pure API has no publication, retention or stale-ID routing.

```rust
use gamorama5000_engine::Camera2d;
use gamorama5000_engine::viewport::{
    PhysicalPoint, Pick2d, ViewportMapping, Visibility2d, WindowMetrics,
};

let metrics = WindowMetrics::new([1280, 720], 1.25)?;
let camera = Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap();
let view = ViewportMapping::new(
    metrics,
    metrics.full_panel(),
    Visibility2d::Fit { reference: [800.0, 600.0] },
    camera,
)?;
assert_eq!(view.pick(PhysicalPoint([100.0, 360.0])), Pick2d::Bar);
assert_eq!(
    view.pick(PhysicalPoint([640.0, 360.0])),
    Pick2d::Inside { world: [400.0, 300.0] },
);

// An application holding a validated mapping can mark an unavailable match.
let presented = Some(&view);
let world_pick = presented.map_or(Pick2d::Unavailable, |map| {
    map.pick(PhysicalPoint::pixel_center([639, 359]))
});
# Ok::<(), gamorama5000_engine::viewport::ViewportError>(())
```

An inset panel can be passed explicitly as a `PhysicalRect { origin, size }`. Both fields are integer physical pixels. Point wrappers are concrete Rust tuple structs and distinguish physical client, logical client and virtual viewport coordinates at compile time. World points use the existing camera interface's `[f64; 2]`. Logical and physical client coordinates share the top-left client origin. The virtual origin is the content's top-left corner. All three use positive X right and positive Y down.

## Visibility and mathematical contract

| Policy | Effective extent and content |
| --- | --- |
| `LegacyLogical` | Uses the entire panel. Effective extent equals panel size divided by OS scale, rounded to the camera's existing f32 viewport precision and widened for calculations. The full client panel matches the legacy camera and viewport projection. |
| `Fit { reference }` | Uniformly fits the positive reference image within the panel and centers it. The whole effective reference rectangle is visible before rotating and zooming the camera. Content outside the result remains a bar. |
| `FixedHeight { height }` | Uses the entire panel, with reference width equal to height times the physical aspect ratio. Resizing changes visible width while the camera's world center and vertical reference extent stay fixed. |

Let **E** be the effective reference extent in virtual units, **C** the camera center in world units, **a** the clockwise camera angle, **z** the positive zoom, **O** the physical content's lower edges, and **S** the per-axis content size divided by E. Array arithmetic is component-wise except rotation.

```text
virtual v = E/2 + z × R(−a) × (world − C)
physical p = O + S × v
virtual v = (p − O)/S
world = C + R(a) × ((v − E/2)/z)
logical l = p / OS_scale
physical p = l × OS_scale
```

For fit, the scale used to prepare the rectangle is the smaller of the two panel-to-reference ratios. The map derives the final axis scales from the stored continuous edges. This keeps the inverse and containment anchored to the same rectangle, with any aspect error limited by the floating-point precision of those edges. DPI changes logical size but leaves fit and fixed-height geometry unchanged for a given physical panel. The new camera operations share the existing rotation, zoom and inverse code, and use a validated f64 center internally. Existing public camera functions still accept an f32 viewport and use the original center calculation and projection operations.

## Coverage and precision

The continuous content rectangle includes its lower edges and excludes its upper edges. A physical position can be any continuous f64 client coordinate. Integer pixel indices are addresses, with center `index + 0.5`. For each content interval `[a,b)`, the covered integer indices form `[ceil(a−0.5), ceil(b−0.5))`, clamped to the client extent. A future GPU pass can use that rectangle as its scissor and the continuous extent for viewport placement. The pixel-index rectangle affects clipping. Picking uses the same continuous bounds, and picking at a covered pixel center agrees with the CPU coverage rule.

On a 1281 × 720 client with an 800 × 600 fit view, X runs from 160.5 to 1120.5. Pixel 160 is covered and pixel 1120 is outside the content. The left bar has 160 pixel centers and the right bar has 161. A positive panel can still cover none, such as a 2 × 1 panel with a 1:4 reference. Construction reports `NoRasterCoverage`.

Construction accepts nonzero u32 client dimensions and finite, positive DPI with a finite positive logical extent. Panel sums are checked before conversion. Reference extents, scale and reciprocal must be representable in the selected policy. A camera valid in isolation may overflow or collapse an axis at a large world offset. Construction unprojects and reprojects all four viewport corners. On each axis it multiplies the absolute viewport residual by the physical pixels per viewport unit and allows at most the smaller of **0.25 physical pixels** and **one eighth of the content extent** on that axis. The relative cap covers subpixel content dimensions. The check uses the selected view scale, camera and extent, so the usable world-coordinate range depends on their combination.

This corner check bounds the construction test samples. Precision elsewhere still depends on floating-point resolution at the queried world point. Runtime conversion returns `None` for nonfinite values or overflow. Legacy's effective extent follows the original f32 domain. A future GPU viewport may also narrow to f32 and shift a fractional edge on large client coordinates. 011C needs to test or reject viewport/scissor pairs where GPU rounding would change the covered centers.

## Deferred integration

011C needs to capture physical cursor positions and frame identities at event time, bound snapshot retention, publish confirmed application-side presentations and invalidate mismatched metrics. It also needs to feed the renderer from the same mapping on resize and recovery. Alternate policies such as fill, stretch, fixed-width expansion, integer pixel-art placement, offscreen target coordinates and UI layout remain separate proposals.

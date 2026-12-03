# 011D.1 synthetic atlas feasibility probe

The model uses deterministic rectangles and a small shelf allocator to answer how cache reuse, size buckets and exhaustion affect bounded storage. It has no dependencies and creates no window. The lowercase and Norwegian strings label synthetic IDs. They provide no evidence of font coverage or shaping. Each rectangle's width is 40–80% and height 55–95% of its requested em, rounded up, with one texel of padding on all sides. The fixture models padded uploads for an R8 texture. No bitmap, real upload, timing benchmark or GPU behavior is represented.

## Reproduce

From the repository root using the same Rust toolchain as production:

```powershell
New-Item -ItemType Directory -Force target/011d1 | Out-Null
rustfmt --edition 2024 --check experiments/text-rendering/atlas_model.rs
clippy-driver --edition=2024 --test --emit=metadata -D warnings -o target/011d1/atlas.rmeta experiments/text-rendering/atlas_model.rs
rustc --edition=2024 --test -D warnings -o target/011d1/atlas-tests.exe experiments/text-rendering/atlas_model.rs
target/011d1/atlas-tests.exe
rustc --edition=2024 -O -D warnings -o target/011d1/atlas.exe experiments/text-rendering/atlas_model.rs
target/011d1/atlas.exe
```

## Actual model output

| Stage | Hits | Inserted | Rejected | Padded upload bytes | Pages | Padded occupancy |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold HUD | 1 | 7 | 0 | 1,603 | 1 | 0.611% |
| Same HUD, 120 repeats | 960 | 0 | 0 | 0 | 1 | 0.611% |
| Timer, 120 distinct seconds | 948 | 12 | 0 | 2,294 | 1 | 1.487% |
| Four menu labels, 125% DPI | 4 | 15 | 0 | 5,733 | 1 | 3.674% |
| HUD and menu, 200% DPI | 10 | 25 | 0 | 22,796 | 1 | 12.370% |
| Four sets of 256 fresh IDs across size buckets | 0 | 664 | 360 | 781,959 | 4 | 77.666% |
| Same HUD after exhaustion | 8 | 0 | 0 | 0 | 4 | 77.666% |

The stages reuse one atlas. The 18-unit label maps to 18, 24 and 40 ppem across the three DPI factors. The last stage still hits the original masks. Occupancy totals padded rectangle area divided by allocated area. A shelf can exhaust available placement with unused area. Pages span 262,144 to 1,048,576 logical R8 payload bytes. The exhaustion stage intentionally submits more distinct requests over many hypothetical redraws than the production per-redraw budget. Three unit tests cover identity and upload accounting, bucketing and capped allocation. [Raw output and nested manifest](../../evidence/011d1/atlas-model/)

Experiments A and B with actual font processing were deferred pending the exact dependency and font approvals. A source review supports API and module selection. Font-specific metrics, corpus robustness, phase/size rendering quality and timings require the proposed 011D.2A probe. [Implementation checkpoints](../../docs/TEXT_RENDERING_IMPLEMENTATION_PLAN.md)

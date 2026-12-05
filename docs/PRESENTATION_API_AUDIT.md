# Milestone 011 application API audit

011G.1 closes the configured native panel gap recorded in 011G. The
application owns the logical layout, then selects a physical destination
with `set_world_panel`. The engine validates and publishes the panel,
the content rectangle and the sampled camera together. Texture resources,
pose history, UI capture and authoritative queries retain their owners.
Endpoint binding, fixed simulation and gameplay decisions remain in the
application update. The draw callback records the sampled view and paints
already resolved UI responses. [011G audit](../evidence/011g/api-audit.md) ·
[Current integration](PRESENTATION_LAB.md)

The full native client, selected panel, actual content and internal
fixed target are distinct. The selected panel can change under unchanged
metrics. Historical button events keep their mappings. Native controls
outside the panel retain full-client logical coordinates. Layout changes
that alter controls or screen identity still cancel old UI capture.
[Presentation contract](NATIVE_VIEWPORT_PRESENTATION.md) · [UI validity](NATIVE_UI.md#validity-and-limits)

Redraw rates remain a startup setting. Runtime rate editing and multiple
simultaneous views remain deferred. The engine exposes current physics
queries and independent presentation sampling. Applications comparing a
picked physical body to its drawn shape should account for that distinction.
Mixed-monitor DPI transitions were not exercised in this campaign.
[011G.1 validation](../evidence/011g1/report.md)

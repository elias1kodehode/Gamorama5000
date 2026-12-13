# Gamorama Cascading Style Sheets

A GCSS stylesheet controls a retained widget tree in client-logical design units. The sandbox loads a palette followed by shared component rules. Edit the files under `sandbox/assets/studio` and launch with `--watch` to see changes in the open window.

```css
:root { --ink: #e6eceb; --button: #34454f; color: var(--ink); }
panel.toolbar { flex-direction: row; gap: 6px; padding: 8px; }
.toolbar > button, tab { background: var(--button); border-radius: 4px; }
#apply:focus-visible { outline: 2px solid #daa65c; }
button:disabled { opacity: 0.45; }
label.caption { white-space: normal; line-height: 18px; }
```

## Parsing and matching

UTF-8 files accept block comments, grouped selectors and semicolon-separated declarations with an optional final semicolon. Identifiers use case-sensitive ASCII alphanumerics, hyphens and underscores. Widget text can contain Unicode. A diagnostic identifies its file, one-based line and character column. Limits per file are 256 KiB, 1,024 expanded selectors, 512 bytes per selector, 16 compounds per selector, 128 declarations per block and 1,024 bytes per value. Combined stylesheets share a 1,024-rule limit.

| Form | Matches |
| --- | --- |
| `*`, `button`, `#apply`, `.primary` | Any widget, type, application name or class |
| `button.primary:focus` | All conditions on the same widget |
| `panel button`, `panel > button` | Descendant or immediate child |
| `:root` | The tree root |
| `:hover`, `:active` | Hovered target or pressed/captured target |
| `:focus`, `:focus-visible` | Focused widget or keyboard-visible focus |
| `:disabled`, `:checked`, `:selected` | Explicit flags on the widget |

For each property, compare the counts of IDs, then classes and pseudo-classes, then types. Equal ranks retain source order across appended sheets. Later declarations win ties. Inline declarations have the highest priority. Foreground color, font size, line height, wrapping, text alignment and custom properties inherit. Children of a hidden or disabled parent become unavailable for interaction.

A custom property starts with `--`. A declaration can use a whole-value reference such as `var(--spacing, 6px)`. Fallbacks apply to missing names. Recursive references have a depth limit of 16. A consumed cycle or unresolved name produces a diagnostic. Reference syntax and literal fallback values are checked during parsing. Values dependent on custom-property scope are resolved when the selector matches. A failed interaction restyle keeps the last fully published style and geometry, reports its diagnostic and retries on a subsequent layout. An inactive scoped variable is allowed until an actual widget needs it. The cascade is deliberately smaller than the browser CSS language. [CSS specificity reference](https://developer.mozilla.org/en-US/docs/Web/CSS/CSS_cascade/Specificity)

## Properties

| Group | Accepted declarations |
| --- | --- |
| Paint | `color`, `background`, `border-color` with `transparent`, `#rrggbb` or `#rrggbbaa`. Hex RGB is sRGB and converts to the engine's linear color space. `border-width` and `border-radius` take pixels. `opacity` is 0 through 1 and applies to the widget's paint. `outline` takes width, `solid` and color. |
| Size | `width`, `height` take `auto`, pixels or percentages of parent content. `min-width`, `max-width`, `min-height`, `max-height` take pixels. Inline `Widget::at` fixes an explicit rectangle. |
| Position | `position: relative` participates in flow. `position: absolute` places a child at `left` and `top` relative to parent content. These offsets accept pixels and percentages. |
| Spacing | `padding` and `margin` take one through four nonnegative pixel lengths in top/right/bottom/left order. `gap` separates flow children. Unitless zero is valid. |
| Flow | `display: flex`, `flex-direction: row/column`, nonnegative `flex-grow` and `flex-shrink`, `align-items: start/end/center/stretch`, `justify-content: start/end/center/space-between`. |
| Visibility and scroll | `visibility: hidden/visible`. Hidden children leave flow. `overflow` and `overflow-y` accept `auto/scroll/hidden`. Both names resolve to the same two-axis property before cascade precedence is applied. `pointer-events: none` removes the widget's own surface from hit testing. Descendants can remain interactive. Descendants are clipped to parent content. |
| Text | `font-family: default/sans-serif` names the painter's configured face. `font-weight: normal/400`, `font-size` and `line-height` in pixels, `text-align: start/center/end` and `vertical-align: start/center/end`. Labels support `white-space: normal/nowrap` and `text-overflow: clip/ellipsis`. Multiline editors use explicit newlines and follow the caret. |

Numeric lengths are finite and nonnegative. Width and height allocate the border box. Padding and border are inside that allocation, margin and parent gap are outside. A measured auto-sized label adds padding and border to the configured font's dimensions and ink bounds. Explicit insufficient boxes clip to content. Layout uses a single flex line and redistributes available space when a child reaches its minimum or maximum. If limits prevent all remaining growth or shrink, justification or overflow handles the remainder. Intrinsic paragraph reflow into an auto-height parent, multi-line flex, grid, negative margins, media queries, animations, transformations, gradients, font file imports and arbitrary CSS functions are outside this implementation. Corners have a tessellated fill and border. Child clipping and outlines use rectangular bounds.

## Loading, inspecting and overriding

`Stylesheet::parse(name, bytes)` builds one sheet. Append in precedence order and call `WidgetTree::stylesheet`. It computes a complete candidate for the current tree before publishing it. `ThemeFiles::reload(tree, true)` loads at startup or theme switch. Development polling uses `false` and checks at most once every 350 ms. An unreadable file, parse failure or currently matched invalid value preserves the active stylesheet. Production applications can omit polling.

`Widget::style` accepts a declaration. `Widget::property` validates typed width, height, padding, gap, radius and visibility overrides using the same value rules. Update widget classes or flags with `WidgetTree::edit`. Ancestor changes invalidate descendant matching. `computed`, `matched`, `bounds`, `clipped` and `cascade_trace(id, property)` expose the resolved values, layout and ordered direct declaration origins. The last trace entry wins. Inherited values are available on the computed style of each ancestor.

Try changing the toolbar class, or append `button { border-radius: 12px; }` to `studio.gcss`. Inspect a focused button, then leave a declaration unfinished and save. Both native labs keep the previous valid theme until the file is repaired.

## Studio integration

Direct hover, pointer focus, activation and capture are independent. A passive panel can block hits and scroll without taking focus or highlighting. See the [interaction contract](STUDIO_004.md#bug-ui-001).

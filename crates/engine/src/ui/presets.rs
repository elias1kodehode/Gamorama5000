//! Built-in GCSS stylesheet presets harmonized with [`crate::OverlayTheme`].

#![forbid(unsafe_code)]

use super::gcss::Stylesheet;

/// Built-in dark-mode GCSS preset harmonized with [`crate::OverlayTheme::dark`].
///
/// Key utility classes:
/// - `.scrim`: full-viewport translucent modal backdrop (`pointer-events: auto`)
/// - `.card`: centered dark panel (`400px x 340px` by default)
/// - `.panel`: bordered surface container
/// - `.column`, `.row`: flex layout helpers
/// - `.title`, `.label`, `.subtitle`: typography styles (`14px`–`22px`)
/// - `.btn`, `.btn-primary`, `.btn-danger`: interactive buttons with `:hover`, `:active`, `:focus`, `:disabled`
/// - `.field`: single/multi-line text input with focus ring
/// - `.toggle` / `checkbox`: toggleable option with emerald `:checked` styling
/// - `.scroll-list`, `.list-item`: scrollable vertical list container and selectable rows
///
/// `:root` sets `pointer-events: none` so clicks outside floating panels/cards
/// pass through to world gameplay unless a `.scrim` or modal subtree is active.
pub const DARK_THEME_GCSS: &str = r#"
:root {
    --scrim: #080a10b4;
    --bg-panel: #181c28f2;
    --bg-surface: #202636ff;
    --bg-field: #111520ff;
    --bg-btn: #2a3246ff;
    --bg-btn-hover: #404e6cff;
    --bg-btn-active: #1e2434ff;
    --bg-primary: #2cb27eff;
    --bg-primary-hover: #3cc992ff;
    --bg-primary-active: #208a60ff;
    --bg-danger: #cc4848ff;
    --bg-danger-hover: #df6060ff;
    --bg-danger-active: #9e3232ff;
    --bg-checked: #1b4a3aff;
    --bg-checked-hover: #24604bff;
    --border: #4e5c7aff;
    --border-strong: #6e80a4ff;
    --accent: #2cb27eff;
    --danger-border: #eb8484ff;
    --focus-ring: #68b8ffff;
    --text: #f0f4fcff;
    --text-muted: #9aa8c4ff;
    --text-disabled: #647088ff;

    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    background: transparent;
    color: var(--text);
    font-size: 16px;
    pointer-events: none;
}

.scrim {
    position: absolute;
    left: 0px;
    top: 0px;
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    background: var(--scrim);
    pointer-events: auto;
}

.card {
    width: 400px;
    height: 340px;
    padding: 20px;
    gap: 10px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    background: var(--bg-panel);
    border-width: 2px;
    border-color: var(--border);
    border-radius: 8px;
    pointer-events: auto;
}

.panel {
    padding: 12px;
    gap: 8px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    background: var(--bg-surface);
    border-width: 1px;
    border-color: var(--border);
    border-radius: 6px;
    pointer-events: auto;
}

.column {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
    pointer-events: none;
}

.row {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 10px;
    height: 38px;
    flex-shrink: 0;
    pointer-events: none;
}

.title {
    height: 32px;
    flex-shrink: 0;
    font-size: 22px;
    color: var(--text);
    text-align: center;
    vertical-align: center;
    pointer-events: none;
}

label, .label {
    height: 22px;
    flex-shrink: 0;
    font-size: 14px;
    color: var(--text);
    vertical-align: center;
    pointer-events: none;
}

.subtitle {
    height: 20px;
    flex-shrink: 0;
    font-size: 13px;
    color: var(--text-muted);
    vertical-align: center;
    pointer-events: none;
}

button, .btn {
    height: 38px;
    flex-grow: 1;
    flex-shrink: 0;
    padding: 0px 14px;
    background: var(--bg-btn);
    color: var(--text);
    border-width: 2px;
    border-color: var(--border-strong);
    border-radius: 6px;
    font-size: 15px;
    text-align: center;
    vertical-align: center;
    pointer-events: auto;
}

button:hover, .btn:hover {
    background: var(--bg-btn-hover);
}

button:active, .btn:active {
    background: var(--bg-btn-active);
}

button:focus, .btn:focus {
    border-color: var(--focus-ring);
    outline: 2px solid #68b8ff;
}

button:disabled, .btn:disabled {
    opacity: 0.5;
    color: var(--text-disabled);
}

.btn-primary {
    background: var(--bg-primary);
    border-color: #7ee3bcff;
    color: #f8faffff;
}

.btn-primary:hover {
    background: var(--bg-primary-hover);
}

.btn-primary:active {
    background: var(--bg-primary-active);
}

.btn-danger {
    background: var(--bg-danger);
    border-color: var(--danger-border);
    color: #f8faffff;
}

.btn-danger:hover {
    background: var(--bg-danger-hover);
}

.btn-danger:active {
    background: var(--bg-danger-active);
}

field, .field {
    height: 36px;
    flex-shrink: 0;
    padding: 6px 10px;
    background: var(--bg-field);
    color: var(--text);
    border-width: 2px;
    border-color: var(--border);
    border-radius: 5px;
    font-size: 15px;
    line-height: 20px;
    pointer-events: auto;
}

field:hover, .field:hover {
    border-color: var(--border-strong);
}

field:focus, .field:focus {
    border-color: var(--focus-ring);
    outline: 2px solid #68b8ff;
}

field:disabled, .field:disabled {
    opacity: 0.5;
    color: var(--text-disabled);
}

checkbox, .toggle {
    height: 34px;
    flex-shrink: 0;
    padding: 0px 12px;
    background: var(--bg-surface);
    color: var(--text);
    border-width: 2px;
    border-color: var(--border);
    border-radius: 5px;
    font-size: 15px;
    text-align: start;
    vertical-align: center;
    pointer-events: auto;
}

checkbox:hover, .toggle:hover {
    border-color: var(--border-strong);
    background: var(--bg-btn);
}

checkbox:checked, .toggle:checked {
    background: var(--bg-checked);
    border-color: var(--accent);
}

checkbox:checked:hover, .toggle:checked:hover {
    background: var(--bg-checked-hover);
}

checkbox:focus, .toggle:focus {
    outline: 2px solid #68b8ff;
}

.scroll-list {
    flex-grow: 1;
    min-height: 80px;
    padding: 6px;
    gap: 6px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    background: var(--bg-field);
    border-width: 1px;
    border-color: var(--border);
    border-radius: 5px;
    pointer-events: auto;
}

.list-item {
    height: 32px;
    flex-grow: 0;
    flex-shrink: 0;
    padding: 0px 10px;
    background: var(--bg-surface);
    color: var(--text);
    border-width: 1px;
    border-color: transparent;
    border-radius: 4px;
    font-size: 14px;
    text-align: start;
    vertical-align: center;
    pointer-events: auto;
}

.list-item:hover {
    background: var(--bg-btn);
}

.list-item:selected {
    background: var(--bg-checked);
    border-color: var(--accent);
}
"#;

/// Parses and returns the validated built-in dark-mode [`Stylesheet`].
pub fn dark_theme_stylesheet() -> Stylesheet {
    Stylesheet::parse("builtin:dark-theme.gcss", DARK_THEME_GCSS.as_bytes())
        .expect("built-in DARK_THEME_GCSS must parse without diagnostics")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tree::{Widget, WidgetTree};

    #[test]
    fn dark_theme_stylesheet_parses_and_resolves_classes_and_pseudo_states() {
        let sheet = dark_theme_stylesheet();
        let mut tree = WidgetTree::new();
        let root = tree.root();

        let card = tree
            .add(root, Widget::new("panel", "settings").class("card"))
            .unwrap();
        let title = tree
            .add(
                card,
                Widget::new("label", "heading")
                    .class("title")
                    .label("Settings"),
            )
            .unwrap();
        let field = tree
            .add(card, Widget::new("field", "player_name").class("field"))
            .unwrap();
        let toggle = tree
            .add(
                card,
                Widget::new("checkbox", "invert")
                    .class("toggle")
                    .label("Invert Y"),
            )
            .unwrap();
        let primary = tree
            .add(
                card,
                Widget::new("button", "apply")
                    .class("btn")
                    .class("btn-primary")
                    .label("Apply"),
            )
            .unwrap();
        let danger = tree
            .add(
                card,
                Widget::new("button", "quit")
                    .class("btn")
                    .class("btn-danger")
                    .label("Quit"),
            )
            .unwrap();
        let list = tree
            .add(card, Widget::new("panel", "items").class("scroll-list"))
            .unwrap();

        tree.stylesheet(sheet)
            .expect("dark theme stylesheet must apply");
        tree.layout([800.0, 600.0]).expect("layout must succeed");

        assert!(!tree.computed(root).unwrap().pointer);
        assert!(tree.computed(card).unwrap().pointer);
        assert_eq!(tree.computed(title).unwrap().font_size, 22.0);
        assert_eq!(tree.computed(field).unwrap().font_size, 15.0);
        assert!(tree.computed(list).unwrap().scroll);

        // Primary and danger buttons have distinct accent backgrounds.
        let primary_bg = tree.computed(primary).unwrap().background;
        let danger_bg = tree.computed(danger).unwrap().background;
        assert!(primary_bg.g() > primary_bg.r());
        assert!(danger_bg.r() > danger_bg.g());

        // Focus pseudo-class adds crisp focus ring on text fields and buttons.
        assert_eq!(tree.computed(field).unwrap().outline, 0.0);
        tree.set_focus(Some(field), true);
        tree.layout([800.0, 600.0]).unwrap();
        assert_eq!(tree.computed(field).unwrap().outline, 2.0);

        // Checked pseudo-class updates toggle border to accent color.
        let unchecked_border = tree.computed(toggle).unwrap().border_color;
        tree.edit(toggle, |w| w.checked = true);
        tree.layout([800.0, 600.0]).unwrap();
        let checked_border = tree.computed(toggle).unwrap().border_color;
        assert_ne!(unchecked_border, checked_border);
        assert!(checked_border.g() > checked_border.r());
    }
}

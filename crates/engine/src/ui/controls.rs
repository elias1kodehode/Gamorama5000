//! Shared state transitions for retained controls. Applications own their domain values.
use super::tree::{WidgetId, WidgetTree};
use std::ops::RangeInclusive;

/// A bounded numerical control with a keyboard step. Draft text can be validated before commit.
pub struct NumericControl {
    range: RangeInclusive<f64>,
    step: f64,
    value: f64,
}
impl NumericControl {
    pub fn new(range: RangeInclusive<f64>, step: f64, value: f64) -> Option<Self> {
        (range.start().is_finite()
            && range.end().is_finite()
            && range.start() < range.end()
            && (range.end() - range.start()).is_finite()
            && step.is_finite()
            && step > 0.
            && range.contains(&value))
        .then_some(Self { range, step, value })
    }
    pub fn value(&self) -> f64 {
        self.value
    }
    pub fn commit(&mut self, v: f64) -> bool {
        if !self.range.contains(&v) {
            return false;
        }
        self.value = v;
        true
    }
    pub fn nudge(&mut self, direction: i8) {
        self.value = (self.value + self.step * f64::from(direction.signum()))
            .clamp(*self.range.start(), *self.range.end());
    }
    pub fn position(&mut self, fraction: f64) {
        if fraction.is_finite() {
            let start = *self.range.start();
            let span = self.range.end() - start;
            self.value = (start + (span * fraction.clamp(0., 1.) / self.step).round() * self.step)
                .clamp(start, *self.range.end());
        }
    }
}

/// A tab or disclosure keeps its descendants and their editing buffers alive while hidden.
pub fn show(tree: &mut WidgetTree, panel: WidgetId, visible: bool) {
    tree.edit(panel, |w| {
        w.overrides.insert(
            "visibility".into(),
            if visible { "visible" } else { "hidden" }.into(),
        );
    });
}

/// Radio items use exclusive checked state. Tabs use exclusive selected state.
pub fn select_one(tree: &mut WidgetTree, items: &[WidgetId], choice: WidgetId) -> bool {
    if !items.contains(&choice) || tree.widget(choice).is_none_or(|w| w.disabled) {
        return false;
    }
    for &id in items {
        tree.edit(id, |w| {
            if w.kind == "radio" {
                w.checked = id == choice
            } else {
                w.selected = id == choice
            }
        });
    }
    true
}

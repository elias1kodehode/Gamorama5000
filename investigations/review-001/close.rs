#![allow(dead_code)]
use gamorama5000_engine::{viewport, Key, MouseButton};
#[path = "../../crates/engine/src/application/lifecycle.rs"]
mod application;
#[path = "../../crates/engine/src/input/events.rs"]
mod events;

use application::{CloseState, WindowChange, WindowState};
use events::{EVENT_LIMIT, EventBatch, InputEvent};

fn main() {
    let state = WindowState {
        physical_size: [800, 600],
        scale_factor: 1.0,
        focused: true,
        active: Some(true),
        minimized: Some(false),
        maximized: false,
        occluded: false,
        drawable: true,
    };
    for (count, repeat) in [(0, false), (EVENT_LIMIT - 1, false), (EVENT_LIMIT, false), (EVENT_LIMIT, true)] {
        let mut queue = EventBatch::default();
        let mut close = CloseState::default();
        let request = close.request();
        queue.push(InputEvent::CloseRequested(request));
        for index in 0..count {
            queue.push(InputEvent::Window {
                change: WindowChange::Moved([index as i32, 0]),
                state,
            });
        }
        if repeat {
            queue.push(InputEvent::CloseRequested(close.request()));
        }
        let pending = close.pending.unwrap();
        assert_eq!(pending.id, request.id);
        assert_eq!(pending.attempts, if repeat { 2 } else { 1 });
        let delivered = queue.events.iter().any(|entry| matches!(entry, InputEvent::CloseRequested(_)));
        // Model the current dirty, non-modal Studio caller at this boundary.
        if delivered {
            close.defer();
        }
        let exits = close.finish_update();
        assert_eq!(exits, count == EVENT_LIMIT && !repeat);
        println!("critical={count} repeat={repeat} dropped={} delivered={delivered} pending={} exit={exits}",
            queue.stats.dropped_lifecycle, pending.id);
    }
}

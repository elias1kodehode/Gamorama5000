//! Read-only trace hooks compiled only in the isolated diagnostic copies.
use std::cell::RefCell;
use std::fmt;
use std::fs::File;
use std::io::{BufWriter, Write};

use super::Body;

struct Trace {
    tick: u64,
    writer: BufWriter<File>,
}

thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub fn start(path: &str) {
    if path != "-" {
        TRACE.with_borrow_mut(|trace| {
            *trace = Some(Trace {
                tick: 0,
                writer: BufWriter::new(File::create(path).unwrap()),
            });
        });
    }
}

pub fn finish() {
    TRACE.with_borrow_mut(|trace| {
        if let Some(mut trace) = trace.take() {
            trace.writer.flush().unwrap();
        }
    });
}

pub(crate) fn begin(tick: u64) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.tick = tick;
            writeln!(trace.writer, "{tick}|attempt").unwrap();
        }
    });
}

pub fn row(kind: &str, data: fmt::Arguments<'_>) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            writeln!(trace.writer, "{}|{kind}|{data}", trace.tick).unwrap();
        }
    });
}

pub(crate) fn body(stage: &str, slot: u32, body: &Body) {
    if let Some(mass) = body.mass {
        let [x, y] = body.pose.position;
        let [vx, vy] = body.velocity.linear;
        let a = body.pose.angle;
        let w = body.velocity.angular;
        let kt = 0.5 * mass.mass * vx.mul_add(vx, vy * vy);
        let kr = 0.5 * body.inertia * w * w;
        // Physical potential relative to the top surface of the startup floor.
        let potential = mass.mass * 9.81 * (y + 13.3);
        row(
            stage,
            format_args!("{slot}|{x}|{y}|{a}|{vx}|{vy}|{w}|{kt}|{kr}|{potential}"),
        );
    }
}

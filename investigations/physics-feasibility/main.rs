//! Standalone 009A.0 probes. Only access.rs links the local engine's public ECS.
#![forbid(unsafe_code)]

mod access;
mod circles;
mod integration;

#[cfg(not(test))]
fn main() {
    integration::report();
    access::report().expect("ECS access probe failed");
    circles::report();
}

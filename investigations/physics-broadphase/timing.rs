use std::hint::black_box;
use std::time::Instant;

use crate::contract::{Candidate, Counts, Deadline, Error, Output};
use crate::trace::Tick;

pub const STAGES: [&str; 6] = ["remove", "insert", "bounds", "policy", "pairs", "tick"];

pub fn measure_tick<C: Candidate>(
    candidate: &mut C,
    tick: &Tick,
    output: &mut Output,
    deadline: &Deadline,
) -> Result<([u128; 6], Counts), Error> {
    deadline.check()?;
    let start = Instant::now();
    let mut times = [0; 6];
    let mut offset = 0;
    for (phase, count) in tick.groups.into_iter().enumerate() {
        if count > 0 {
            let stage = Instant::now();
            for &change in black_box(&tick.ops[offset..offset + count]) {
                candidate.apply(change)?;
            }
            times[phase] = stage.elapsed().as_nanos();
            offset += count;
        }
    }
    let stage = Instant::now();
    output.clear();
    let counts = black_box(candidate.enumerate(black_box(output), deadline)?);
    times[4] = stage.elapsed().as_nanos();
    times[5] = start.elapsed().as_nanos();
    deadline.check()?;
    Ok((times, counts))
}

#[derive(Debug, PartialEq)]
pub struct Stats {
    pub n: usize,
    pub min: u128,
    pub max: u128,
    pub mean: f64,
    pub median: f64,
    pub p95: Option<u128>,
    pub p99: Option<u128>,
}

pub fn aggregate(samples: &mut [u128]) -> Option<Stats> {
    if samples.is_empty() {
        return None;
    }
    samples.sort_unstable();
    let n = samples.len();
    let nearest = |p: usize| samples[(n * p).div_ceil(100) - 1];
    Some(Stats {
        n,
        min: samples[0],
        max: samples[n - 1],
        mean: samples.iter().map(|&n| n as f64).sum::<f64>() / n as f64,
        median: (samples[(n - 1) / 2] as f64 + samples[n / 2] as f64) * 0.5,
        p95: (n >= 20).then(|| nearest(95)),
        p99: (n >= 100).then(|| nearest(99)),
    })
}

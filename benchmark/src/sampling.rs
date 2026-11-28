use std::time::{Duration, Instant};

use gamorama5000_engine::profiling::{ProfileEvent, RenderSample, UpdateSample, WindowSample};

use crate::report::Samples;

const NATIVE_SAMPLE_LIMIT: usize = 8_192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Warmup,
    Measurement,
    Finished,
}

struct Interval {
    measure_from: Instant,
    measure_until: Instant,
}

impl Interval {
    fn new(start: Instant, warmup: Duration, duration: Duration) -> Self {
        let measure_from = start + warmup;
        Self {
            measure_from,
            measure_until: measure_from + duration,
        }
    }

    fn phase(&self, start: Instant) -> Phase {
        if start < self.measure_from {
            Phase::Warmup
        } else if start < self.measure_until {
            Phase::Measurement
        } else {
            Phase::Finished
        }
    }
}

#[derive(Default)]
pub(crate) struct NativeTotals {
    pub updates: u64,
    pub nondrawable_updates: u64,
    pub update_commands: u64,
    pub redraws: u64,
    pub skipped_redraws: u64,
    pub presentations: u64,
    pub recoverable_failures: u64,
    pub render_commands: u64,
    pub vertices: u64,
    pub uploaded_bytes: u64,
    pub buffer_capacity: u64,
    pub reallocations: u64,
    pub draw_calls: u64,
    pub sprite_commands: u64,
    pub sprite_vertices: u64,
    pub sprite_vertex_bytes: u64,
    pub texture_binds: u64,
    pub texture_uploads_total: u64,
    pub interruptions: u64,
}

impl NativeTotals {
    fn update(&mut self, sample: UpdateSample) {
        self.updates += 1;
        self.nondrawable_updates += u64::from(!sample.drawable);
        self.update_commands += sample.commands as u64;
    }

    fn render(&mut self, sample: RenderSample) {
        self.redraws += 1;
        self.skipped_redraws += u64::from(sample.skipped);
        self.presentations += u64::from(sample.presented);
        self.recoverable_failures += u64::from(sample.recoverable_failures);
        self.render_commands += sample.commands as u64;
        self.vertices += sample.vertices;
        self.uploaded_bytes += sample.uploaded_bytes;
        self.buffer_capacity = self.buffer_capacity.max(sample.buffer_capacity);
        self.reallocations += u64::from(sample.reallocations);
        self.draw_calls += u64::from(sample.draw_calls);
        self.sprite_commands += sample.sprite_commands as u64;
        self.sprite_vertices += sample.sprite_vertices;
        self.sprite_vertex_bytes += sample.sprite_vertex_bytes;
        self.texture_binds += u64::from(sample.texture_binds);
        self.texture_uploads_total = self.texture_uploads_total.max(sample.texture_uploads_total);
    }
}

pub(crate) struct NativeCapture {
    warmup: Duration,
    duration: Duration,
    interval: Option<Interval>,
    latest_completion: Option<Instant>,
    pub window: Option<WindowSample>,
    pub updates: Samples<UpdateSample>,
    pub redraws: Samples<RenderSample>,
    pub warming: NativeTotals,
    pub measured: NativeTotals,
}

impl NativeCapture {
    pub(crate) fn new(warmup: Duration, duration: Duration) -> Self {
        Self {
            warmup,
            duration,
            interval: None,
            latest_completion: None,
            window: None,
            updates: Samples::new(NATIVE_SAMPLE_LIMIT),
            redraws: Samples::new(NATIVE_SAMPLE_LIMIT),
            warming: NativeTotals::default(),
            measured: NativeTotals::default(),
        }
    }

    pub(crate) fn record(&mut self, event: ProfileEvent) {
        match event {
            ProfileEvent::Started(window) => {
                self.interval = Some(Interval::new(window.at, self.warmup, self.duration));
                self.window = Some(window);
            }
            ProfileEvent::Update(sample) => match self.phase(sample.at, sample.callback) {
                Phase::Warmup => self.warming.update(sample),
                Phase::Measurement => {
                    self.measured.update(sample);
                    self.updates.push(sample);
                }
                Phase::Finished => {}
            },
            ProfileEvent::Render(sample) => match self.phase(sample.at, sample.total) {
                Phase::Warmup => self.warming.render(sample),
                Phase::Measurement => {
                    self.measured.render(sample);
                    self.redraws.push(sample);
                }
                Phase::Finished => {}
            },
            ProfileEvent::Interrupted => match self.phase(Instant::now(), Duration::ZERO) {
                Phase::Warmup => self.warming.interruptions += 1,
                Phase::Measurement => self.measured.interruptions += 1,
                Phase::Finished => {}
            },
        }
    }

    pub(crate) fn elapsed(&self, finished_at: Instant) -> (Duration, Duration) {
        let (Some(window), Some(interval)) = (&self.window, &self.interval) else {
            return (Duration::ZERO, Duration::ZERO);
        };
        let warmup = finished_at
            .min(interval.measure_from)
            .duration_since(window.at);
        let end = finished_at.min(interval.measure_until);
        let end = self
            .latest_completion
            .map_or(end, |completion| end.max(completion));
        (warmup, end.saturating_duration_since(interval.measure_from))
    }

    pub(crate) fn interrupted(&self) -> bool {
        self.warming.interruptions != 0
            || self.warming.nondrawable_updates != 0
            || self.measured.interruptions != 0
            || self.measured.nondrawable_updates != 0
            || self.updates.omitted() != 0
            || self.redraws.omitted() != 0
    }

    fn phase(&mut self, completion: Instant, duration: Duration) -> Phase {
        let Some(interval) = &self.interval else {
            return Phase::Finished;
        };
        // Classify by start so a slow callback or redraw that crosses the end
        // of the measurement window still contributes its entire duration.
        let start = completion.checked_sub(duration).unwrap_or(completion);
        let phase = interval.phase(start);
        if phase == Phase::Measurement {
            self.latest_completion = Some(
                self.latest_completion
                    .map_or(completion, |last| last.max(completion)),
            );
        }
        phase
    }
}

pub(crate) fn intervals(
    timestamps: impl Iterator<Item = Instant>,
) -> impl Iterator<Item = Duration> {
    let mut previous = None;
    timestamps.filter_map(move |now| previous.replace(now).map(|then| now.duration_since(then)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmup_and_finished_events_are_not_measured_but_slow_samples_are_retained() {
        let start = Instant::now();
        let mut capture = NativeCapture::new(Duration::from_secs(1), Duration::from_secs(2));
        capture.interval = Some(Interval::new(
            start,
            Duration::from_secs(1),
            Duration::from_secs(2),
        ));
        let update = |at, callback, drawable| {
            ProfileEvent::Update(UpdateSample {
                at: start + Duration::from_millis(at),
                callback: Duration::from_millis(callback),
                commands: 2,
                drawable,
            })
        };
        capture.record(update(1_010, 20, true));
        capture.record(update(3_300, 400, false));
        capture.record(update(3_400, 50, true));
        assert_eq!(capture.warming.updates, 1);
        assert_eq!(capture.measured.updates, 1);
        assert_eq!(capture.measured.nondrawable_updates, 1);
        assert_eq!(capture.updates.len(), 1);
        assert!(capture.interrupted());
    }

    #[test]
    fn skipped_frames_and_recovered_failures_are_separate_counters() {
        let mut totals = NativeTotals::default();
        let start = Instant::now();
        let sample = |presented, skipped, recoverable_failures| RenderSample {
            at: start,
            geometry: Duration::ZERO,
            serialization: Duration::ZERO,
            buffer_growth: Duration::ZERO,
            write_buffer: Duration::ZERO,
            acquisition: Duration::ZERO,
            encoding: Duration::ZERO,
            submit: Duration::ZERO,
            present: Duration::ZERO,
            total: Duration::ZERO,
            commands: 1,
            vertices: u64::from(presented) * 6,
            uploaded_bytes: u64::from(presented) * 144,
            sprite_commands: 0,
            sprite_vertices: 0,
            sprite_vertex_bytes: 0,
            texture_binds: 0,
            texture_uploads_total: 0,
            buffer_capacity: 256,
            reallocations: 0,
            draw_calls: u32::from(presented),
            presented,
            skipped,
            recoverable_failures,
        };
        totals.render(sample(true, false, 1));
        totals.render(sample(false, true, 1));
        assert_eq!(
            (totals.redraws, totals.presentations, totals.skipped_redraws),
            (2, 1, 1)
        );
        assert_eq!(
            (
                totals.recoverable_failures,
                totals.vertices,
                totals.uploaded_bytes
            ),
            (2, 6, 144)
        );
    }

    #[test]
    fn frame_intervals_start_with_the_second_sample() {
        let now = Instant::now();
        let values = [
            now,
            now + Duration::from_millis(10),
            now + Duration::from_millis(30),
        ];
        assert_eq!(
            intervals(values.into_iter()).collect::<Vec<_>>(),
            [Duration::from_millis(10), Duration::from_millis(20)]
        );
        assert_eq!(intervals([now].into_iter()).count(), 0);
    }
}

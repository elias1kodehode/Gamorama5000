use std::fmt::Display;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::time::Duration;

/// Retains the first `limit` samples and counts any samples beyond that limit.
pub(crate) struct Samples<T> {
    entries: Vec<T>,
    limit: usize,
    omitted: usize,
}

impl<T> Samples<T> {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            entries: Vec::with_capacity(limit),
            limit,
            omitted: 0,
        }
    }

    pub(crate) fn push(&mut self, sample: T) {
        if self.len() < self.limit {
            self.entries.push(sample);
        } else {
            self.omitted += 1;
        }
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, T> {
        self.entries.iter()
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn omitted(&self) -> usize {
        self.omitted
    }
}

#[derive(Default)]
pub(crate) struct Report {
    metadata: Vec<Value>,
    metrics: Vec<Value>,
    distributions: Vec<Distribution>,
}

struct Value {
    name: String,
    unit: String,
    value: String,
}

struct Distribution {
    name: String,
    unit: String,
    summary: Option<Summary>,
}

#[derive(Debug, PartialEq)]
struct Summary {
    count: usize,
    mean: f64,
    median: f64,
    p95: f64,
    p99: f64,
    min: f64,
    max: f64,
}

impl Report {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn metadata(&mut self, name: &str, value: impl Display) {
        self.metadata.push(Value {
            name: name.to_owned(),
            unit: String::new(),
            value: value.to_string(),
        });
    }

    pub(crate) fn value(&mut self, name: &str, unit: &str, value: impl Display) {
        self.metrics.push(Value {
            name: name.to_owned(),
            unit: unit.to_owned(),
            value: value.to_string(),
        });
    }

    pub(crate) fn unavailable(&mut self, name: &str, unit: &str) {
        self.value(name, unit, "unavailable");
    }

    pub(crate) fn durations(&mut self, name: &str, samples: impl IntoIterator<Item = Duration>) {
        self.distribution(
            name,
            "ms",
            samples
                .into_iter()
                .map(|duration| duration.as_secs_f64() * 1_000.0),
        );
    }

    pub(crate) fn distribution(
        &mut self,
        name: &str,
        unit: &str,
        samples: impl IntoIterator<Item = f64>,
    ) {
        self.distributions.push(Distribution {
            name: name.to_owned(),
            unit: unit.to_owned(),
            summary: summarize(samples),
        });
    }

    pub(crate) fn print(&self) -> io::Result<()> {
        self.write_console(&mut io::stdout().lock())
    }

    pub(crate) fn write_csv(&self, path: &Path) -> io::Result<()> {
        let mut output = BufWriter::new(File::create(path)?);
        self.write_csv_to(&mut output)?;
        output.flush()
    }

    fn write_console(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(output, "Gamorama5000 benchmark")?;
        for (title, rows) in [
            ("Configuration and environment", &self.metadata),
            ("Measurements", &self.metrics),
        ] {
            writeln!(output, "\n{title}")?;
            for row in rows {
                if row.unit.is_empty() {
                    writeln!(output, "  {:<36} {}", row.name, row.value)?;
                } else {
                    writeln!(output, "  {:<36} {} {}", row.name, row.value, row.unit)?;
                }
            }
        }

        writeln!(output, "\nDistributions")?;
        for row in &self.distributions {
            write!(output, "  {} ({})", row.name, row.unit)?;
            match &row.summary {
                Some(summary) => writeln!(
                    output,
                    "  n={}  mean={:.6}  median={:.6}  p95={:.6}  p99={:.6}  min={:.6}  max={:.6}",
                    summary.count,
                    summary.mean,
                    summary.median,
                    summary.p95,
                    summary.p99,
                    summary.min,
                    summary.max,
                )?,
                None => writeln!(output, "  n=0  unavailable")?,
            }
        }
        Ok(())
    }

    fn write_csv_to(&self, output: &mut impl Write) -> io::Result<()> {
        write_csv_row(
            output,
            [
                "section", "metric", "unit", "value", "count", "mean", "median", "p95", "p99",
                "min", "max",
            ],
        )?;
        for (section, rows) in [("metadata", &self.metadata), ("measurement", &self.metrics)] {
            for row in rows {
                write_csv_row(
                    output,
                    [
                        section, &row.name, &row.unit, &row.value, "", "", "", "", "", "", "",
                    ],
                )?;
            }
        }
        for row in &self.distributions {
            let [count, mean, median, p95, p99, min, max] = row.summary.as_ref().map_or_else(
                || {
                    [
                        "0".to_owned(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                    ]
                },
                |summary| {
                    [
                        summary.count.to_string(),
                        summary.mean.to_string(),
                        summary.median.to_string(),
                        summary.p95.to_string(),
                        summary.p99.to_string(),
                        summary.min.to_string(),
                        summary.max.to_string(),
                    ]
                },
            );
            write_csv_row(
                output,
                [
                    "distribution",
                    &row.name,
                    &row.unit,
                    "",
                    &count,
                    &mean,
                    &median,
                    &p95,
                    &p99,
                    &min,
                    &max,
                ],
            )?;
        }
        Ok(())
    }
}

fn summarize(samples: impl IntoIterator<Item = f64>) -> Option<Summary> {
    let mut samples: Vec<_> = samples
        .into_iter()
        .filter(|sample| sample.is_finite())
        .collect();
    if samples.is_empty() {
        return None;
    }
    samples.sort_unstable_by(f64::total_cmp);
    let count = samples.len();
    // Percentiles use nearest rank, which always selects an observed value.
    let nearest_rank = |percent: usize| samples[(count * percent).div_ceil(100) - 1];
    Some(Summary {
        count,
        mean: samples.iter().sum::<f64>() / count as f64,
        median: samples[(count - 1) / 2].midpoint(samples[count / 2]),
        p95: nearest_rank(95),
        p99: nearest_rank(99),
        min: samples[0],
        max: samples[count - 1],
    })
}

fn write_csv_row(output: &mut impl Write, fields: [&str; 11]) -> io::Result<()> {
    for (index, field) in fields.into_iter().enumerate() {
        if index != 0 {
            output.write_all(b",")?;
        }
        if field.contains([',', '"', '\r', '\n']) {
            write!(output, "\"{}\"", field.replace('"', "\"\""))?;
        } else {
            output.write_all(field.as_bytes())?;
        }
    }
    writeln!(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_samples_up_to_the_limit_and_counts_omissions() {
        let mut samples = Samples::new(2);
        for sample in 1..=4 {
            samples.push(sample);
        }
        assert_eq!(samples.iter().copied().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(samples.len(), 2);
        assert_eq!(samples.omitted(), 2);
    }

    #[test]
    fn reports_empty_single_and_even_sample_counts() {
        assert_eq!(summarize([f64::NAN, f64::INFINITY]), None);
        let one = summarize([0.25]).expect("one measured value");
        assert_eq!(one.count, 1);
        assert_eq!(one.mean, 0.25);
        assert_eq!(one.median, 0.25);
        assert_eq!(one.p95, 0.25);
        assert_eq!(one.p99, 0.25);
        assert_eq!(one.min, 0.25);
        assert_eq!(one.max, 0.25);

        let two = summarize([8.0, 2.0]).expect("two measured values");
        assert_eq!(two.count, 2);
        assert_eq!(two.mean, 5.0);
        assert_eq!(two.median, 5.0);
        assert_eq!(two.p95, 8.0);
        assert_eq!(two.p99, 8.0);
    }

    #[test]
    fn uses_nearest_rank_after_sorting() {
        let summary = summarize((1..=100).rev().map(f64::from)).expect("measured values");
        assert_eq!(summary.count, 100);
        assert_eq!(summary.mean, 50.5);
        assert_eq!(summary.median, 50.5);
        assert_eq!(summary.p95, 95.0);
        assert_eq!(summary.p99, 99.0);
        assert_eq!(summary.min, 1.0);
        assert_eq!(summary.max, 100.0);
    }

    #[test]
    fn console_and_csv_include_units_and_unavailable_rows() {
        let mut report = Report::new();
        report.metadata("adapter", "Hardware, \"GPU\"\nsecond line");
        report.value("uploaded_bytes", "bytes", 96);
        report.unavailable("present_rate", "frames/s");
        report.durations("geometry", [Duration::from_micros(500)]);
        report.durations("present_call", []);

        let mut csv = Vec::new();
        report.write_csv_to(&mut csv).unwrap();
        let csv = String::from_utf8(csv).unwrap();
        assert!(csv.contains("metadata,adapter,,\"Hardware, \"\"GPU\"\"\nsecond line\""));
        assert!(csv.contains("measurement,uploaded_bytes,bytes,96,"));
        assert!(csv.contains("measurement,present_rate,frames/s,unavailable,"));
        assert!(csv.contains("distribution,geometry,ms,,1,0.5,0.5,0.5,0.5,0.5,0.5\n"));
        assert!(csv.contains("distribution,present_call,ms,,0,,,,,,\n"));

        let mut console = Vec::new();
        report.write_console(&mut console).unwrap();
        let console = String::from_utf8(console).unwrap();
        assert!(console.contains("geometry (ms)  n=1  mean=0.500000"));
        assert!(console.contains("present_call (ms)  n=0  unavailable"));
    }
}

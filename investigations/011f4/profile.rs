use super::experiment_fixtures::{Fixture, PERF};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::mem::size_of;

#[test]
fn support_profile() {
    let Ok(path) = std::env::var("SUPPORT_PERF") else {
        return;
    };
    let start = std::env::var("SUPPORT_ROTATE")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let mut out = BufWriter::new(File::create(path).unwrap());
    writeln!(out, "workload,sample,prepare_ns,matching_ns,warm_ns,velocity_ns,refresh_ns,step_ns,points,groups,two_rows,hits,rollback_reserved,constraint_reserved,cache_reserved,prepared_live,cache_live").unwrap();
    for &name in PERF.iter().cycle().skip(start).take(PERF.len()) {
        let mut f = Fixture::new(name, 60, 0.0, 8);
        for _ in 0..100 {
            f.world.step().unwrap();
        }
        for sample in 0..360 {
            let (r, t) = f.world.step_profiled().unwrap();
            let groups = &f.world.simulation.constraints.groups;
            let two_rows = groups.iter().filter(|g| g.len == 2).count();
            writeln!(
                out,
                "{name},{sample},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                t.prepare.as_nanos(),
                t.cache_matching.as_nanos(),
                t.warm_start.as_nanos(),
                t.velocity.as_nanos(),
                t.cache_refresh.as_nanos(),
                t.total.as_nanos(),
                r.prepared_points,
                groups.len(),
                two_rows,
                r.cache_hits,
                r.storage.rollback_reserved,
                r.storage.constraint_reserved,
                r.storage.cache_reserved,
                r.storage.constraint_live,
                r.storage.cache_live
            )
            .unwrap();
        }
    }
    out.flush().unwrap();
    println!(
        "layout|row={}|group={}|cache_entry={}",
        size_of::<super::constraints::Row>(),
        size_of::<super::constraints::Group>(),
        super::cache::research_entry_bytes()
    );
}

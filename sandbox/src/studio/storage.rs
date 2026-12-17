//! Strict, line-oriented Studio files. Engine scene-json is an ECS document
//! codec. Studio needs neither component registration nor entity references.
use super::scene::{Document, LIMIT, Object, Scene};
use gamorama5000_engine::physics::{ccd::CcdAdvancement2d, *};
use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAGIC: &str = "GamoramaStudio 1";
pub fn encode(doc: &Document) -> String {
    let w = doc.step;
    let mut text = format!(
        "{MAGIC}\n{}\nworld {} {} {} {} {} {} {:?} {:?} {} {} {} {} {} {} {}\n",
        doc.title,
        w.frequency_hz,
        w.gravity[0],
        w.gravity[1],
        w.velocity_iterations,
        w.position_iterations,
        w.warm_start,
        doc.combine,
        doc.ccd.advancement,
        doc.ccd.max_advances,
        doc.ccd.minimum_travel,
        doc.detailed,
        doc.execution.angular_geometry,
        doc.execution.velocity_islands,
        doc.workers,
        doc.objects.len()
    );
    for (id, o) in &doc.objects {
        writeln!(
            text,
            "object {id} {:?} {} {} {} {} {} {} {} {} {} {} {} {} {} {}\t{}",
            o.kind,
            if o.circle { "circle" } else { "box" },
            o.pose.position[0],
            o.pose.position[1],
            o.pose.angle,
            o.half[0],
            o.half[1],
            o.mass,
            o.velocity.linear[0],
            o.velocity.linear[1],
            o.velocity.angular,
            o.material.friction,
            o.material.restitution,
            o.sensor,
            o.ccd,
            o.name
        )
        .unwrap();
    }
    text.push_str("end\n");
    text
}
fn number<T: std::str::FromStr>(value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("Invalid value {:.40}", value))
}
fn parse(text: &str) -> Result<Document, String> {
    if text.len() > MAX_BYTES {
        return Err("Scene exceeds 4 MiB".into());
    }
    let mut lines = text.lines();
    if lines.next() != Some(MAGIC) {
        return Err("Unsupported scene format or version".into());
    }
    let mut d = Document::empty();
    d.title = lines.next().ok_or("Missing title")?.into();
    let world: Vec<_> = lines
        .next()
        .ok_or("Missing settings")?
        .split_ascii_whitespace()
        .take(17)
        .collect();
    let [
        "world",
        hz,
        gx,
        gy,
        vi,
        pi,
        warm,
        mix,
        advance,
        budget,
        travel,
        detail,
        geometry,
        islands,
        workers,
        count,
    ] = world[..]
    else {
        return Err("Expected world settings on line 3".into());
    };
    d.step = StepConfig2d {
        frequency_hz: number(hz)?,
        gravity: [number(gx)?, number(gy)?],
        velocity_iterations: number(vi)?,
        position_iterations: number(pi)?,
        warm_start: number(warm)?,
    };
    d.combine = match mix {
        "Maximum" => RestitutionCombine2d::Maximum,
        "Minimum" => RestitutionCombine2d::Minimum,
        "Average" => RestitutionCombine2d::Average,
        "Multiply" => RestitutionCombine2d::Multiply,
        _ => return Err("Invalid restitution policy".into()),
    };
    d.ccd.advancement = match advance {
        "Global" => CcdAdvancement2d::Global,
        "CausalGroups" => CcdAdvancement2d::CausalGroups,
        _ => return Err("Invalid CCD policy".into()),
    };
    d.ccd.max_advances = number(budget)?;
    d.ccd.minimum_travel = number(travel)?;
    d.detailed = number(detail)?;
    d.execution.angular_geometry = number(geometry)?;
    d.execution.velocity_islands = number(islands)?;
    d.workers = number(workers)?;
    let n = number::<usize>(count)?;
    if n > LIMIT {
        return Err("Too many objects".into());
    }
    for row in 0..n {
        let (params, name) = lines
            .next()
            .and_then(|l| l.split_once('\t'))
            .ok_or_else(|| format!("Missing object or name on line {}", row + 4))?;
        let tokens: Vec<_> = params.split_ascii_whitespace().take(18).collect();
        let [
            "object",
            key,
            kind,
            shape,
            x,
            y,
            angle,
            a,
            b,
            mass,
            vx,
            vy,
            spin,
            friction,
            bounce,
            sensor,
            ccd,
        ] = tokens[..]
        else {
            return Err(format!("Malformed object on line {}", row + 4));
        };
        let id = number(key)?;
        let mut o = Object::platform(name, [number(x)?, number(y)?]);
        o.kind = match kind {
            "Dynamic" => BodyKind::Dynamic,
            "Static" => BodyKind::Static,
            "Kinematic" => BodyKind::Kinematic,
            _ => return Err(format!("Unknown body type on object {id}")),
        };
        o.circle = match shape {
            "circle" => true,
            "box" => false,
            _ => return Err(format!("Unknown shape on object {id}")),
        };
        o.pose.angle = number(angle)?;
        o.half = [number(a)?, number(b)?];
        o.mass = number(mass)?;
        o.velocity = Velocity2d {
            linear: [number(vx)?, number(vy)?],
            angular: number(spin)?,
        };
        o.material = Material2d {
            friction: number(friction)?,
            restitution: number(bounce)?,
        };
        o.sensor = number(sensor)?;
        o.ccd = number(ccd)?;
        if d.objects.insert(id, o).is_some() {
            return Err(format!("Duplicate object {id}"));
        }
    }
    if lines.next() != Some("end") || lines.next().is_some() {
        return Err("Missing end marker or trailing data".into());
    }
    Ok(d)
}
fn check_path(path: &Path) -> Result<(), String> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("scene"))
        || path
            .to_str()
            .is_none_or(|s| s.chars().any(char::is_control))
    {
        return Err("Enter a file path ending in .scene".into());
    }
    if let Ok(meta) = path.symlink_metadata()
        && !meta.is_file()
    {
        return Err("Choose a regular scene file".into());
    }
    Ok(())
}
pub fn load(scene: &mut Scene, path: &Path) -> Result<(), String> {
    check_path(path)?;
    let mut text = String::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    scene.replace(parse(&text)?)
}
#[derive(Debug)]
pub(super) enum SaveError {
    DestinationExists,
    Other(String),
}

impl From<String> for SaveError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DestinationExists => f.write_str("The destination already exists"),
            Self::Other(message) => f.write_str(message),
        }
    }
}

pub(super) fn save(scene: &mut Scene, path: &Path, overwrite: bool) -> Result<(), SaveError> {
    check_path(path)?;
    if overwrite {
        scene.save_document(|doc| {
            write_file(doc, path, |temp, path| {
                fs::rename(temp, path)
                    .map(|()| Published::Moved)
                    .map_err(|e| e.to_string().into())
            })
        })
    } else {
        scene.save_document(|doc| write_file(doc, path, publish_new))
    }
}

enum Published {
    Linked,
    Moved,
}

fn publish_new(temp: &Path, path: &Path) -> Result<Published, SaveError> {
    match fs::hard_link(temp, path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(SaveError::DestinationExists)
        }
        result => result
            .map(|()| Published::Linked)
            .map_err(|e| e.to_string().into()),
    }
}

fn write_file(
    doc: &Document,
    path: &Path,
    publish: impl FnOnce(&Path, &Path) -> Result<Published, SaveError>,
) -> Result<(), SaveError> {
    let data = encode(doc);
    if data.len() > MAX_BYTES {
        return Err("Scene exceeds 4 MiB".to_owned().into());
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = path.with_file_name(format!(".studio-{}-{nonce}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        file.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        publish(&temp, path)
    })();
    if !matches!(result, Ok(Published::Moved)) {
        let _ = fs::remove_file(&temp);
    }
    result.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn competing_creation_during_publication_preserves_file_and_draft() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target")
            .join(format!("studio-create-race-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let destination = root.join("new.scene");
        let mut scene = Scene::new();
        scene.draft.name = "Pending rename".into();
        let original = scene.doc.clone();
        let draft = scene.draft.clone();
        assert!(!destination.exists());
        let result = scene.save_document(|doc| {
            write_file(doc, &destination, |temp, path| {
                assert!(temp.is_file());
                fs::write(path, b"competing creation").unwrap();
                publish_new(temp, path)
            })
        });
        assert!(matches!(result, Err(SaveError::DestinationExists)));
        assert_eq!(fs::read(&destination).unwrap(), b"competing creation");
        assert_eq!(scene.doc, original);
        assert_eq!(scene.draft, draft);
        assert_eq!(scene.history(), 0);
        assert!(scene.dirty());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_file(destination).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn laboratories_use_the_production_loader() {
        let mut s = Scene::new();
        for file in ["stacks", "rotor", "bounce", "passage", "pile"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/studio")
                .join(format!("{file}.scene"));
            load(&mut s, &path).unwrap();
            assert_eq!(parse(&encode(&s.doc)).unwrap(), s.doc);
            s.play();
            for _ in 0..180 {
                s.tick().unwrap();
            }
            if file == "passage" {
                assert!(s.stats.sensor_events >= 2);
            }
            println!(
                "sample={file} digest={:016x} sensor_transitions={} contacts={}",
                s.doc.digest(),
                s.stats.sensor_events,
                s.stats.last.detected.physical_manifolds
            );
            s.stop();
        }
    }
    #[test]
    fn files_round_trip_and_failure_preserve_authority() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target")
            .join(format!("studio-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let file = root.join("roundtrip.scene");
        let bad = root.join("bad.scene");
        let mut a = Scene::new();
        let mut doc = a.doc.clone();
        doc.title = "Fysikk / \u{591a}".into();
        let ball = doc.objects.get_mut(&5).unwrap();
        ball.name = "Bl\u{e5}b\u{e6}r \u{1f7e2} e\u{301}".into();
        ball.ccd = true;
        ball.velocity.linear = [0.1234567890123456, 0.];
        ball.material.restitution = 0.71;
        let rotor = doc.objects.get_mut(&1).unwrap();
        rotor.kind = BodyKind::Kinematic;
        rotor.velocity.angular = 0.4;
        doc.step.gravity[1] = -8.9;
        doc.detailed = true;
        doc.ccd.advancement = CcdAdvancement2d::CausalGroups;
        doc.execution.velocity_islands = true;
        doc.workers = 2;
        a.replace(doc.clone()).unwrap();
        save(&mut a, &file, true).unwrap();
        let before = fs::read(&file).unwrap();
        a.draft.name = "Unsaved".into();
        a.apply();
        assert!(a.dirty());
        assert!(save(&mut a, &file, false).is_err());
        assert_eq!(before, fs::read(&file).unwrap());
        assert!(a.dirty());
        a.undo();
        assert!(!a.dirty());
        a.redo();
        assert!(a.dirty());
        let current = a.doc.clone();
        a.draft.name = "Draft".into();
        let body = a.state(0);
        let good = String::from_utf8(before).unwrap();
        for damaged in [
            good.replace(MAGIC, "GamoramaStudio 2"),
            good.replace("object 1 ", "object 0 "),
            good.replace("circle", "polygon"),
            good.replace("Static", "Ghost"),
            good.replace("-8.9", "NaN"),
            good.replace("0.13", "-1"),
            good.replace("Upper ramp", &"x".repeat(257)),
            good.replace("world 240", "world 999"),
            good.replace(" 2 8\n", " 2 999999\n"),
            good.replace("end\n", ""),
            "x".repeat(MAX_BYTES + 1),
        ] {
            fs::write(&bad, damaged).unwrap();
            assert!(load(&mut a, &bad).is_err());
            assert_eq!(a.doc, current);
            assert_eq!(a.selected, 0);
            assert_eq!(a.draft.name, "Draft");
            assert_eq!(a.state(0), body);
        }
        a.draft.name.clear();
        assert!(save(&mut a, &file, true).is_err());
        assert_eq!(fs::read(&file).unwrap(), good.as_bytes());
        load(&mut a, &file).unwrap();
        assert_eq!(doc, a.doc);
        assert_eq!(a.history(), 0);
        assert!(!a.dirty());
        let mut b = Scene::new();
        b.replace(doc.clone()).unwrap();
        a.play();
        b.play();
        for _ in 0..600 {
            a.tick().unwrap();
            b.tick().unwrap();
        }
        for &id in doc.objects.keys() {
            assert_eq!(a.state(id).pose, b.state(id).pose);
            assert_eq!(a.state(id).velocity, b.state(id).velocity);
        }
        println!(
            "before={:016x} after={:016x} 600 ticks match",
            doc.digest(),
            a.doc.digest()
        );
        a.stop();
        assert!(!a.dirty());
        fs::remove_file(file).unwrap();
        fs::remove_file(bad).unwrap();
    }
}

"""Compile selected production sources with explicit omissions and no replacement types."""
from dataclasses import dataclass, field
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

from audit import ROOT, git, snapshot, write_json


@dataclass(frozen=True)
class Case:
    modules: tuple
    root: str
    main: str = ""
    edits: dict = field(default_factory=dict)
    library_ok: bool = True
    tests_ok: bool = True
    features: tuple = ()
    externals: tuple = ()


TRANSFORM = "mod transform; pub use transform::{Camera2d, Transform2d};\n"
ECS = "pub mod ecs;\n"
PHYSICS = "pub mod physics;\n"
SCENE = "pub mod scene;\n"
# Each line match must be exact and unique.
SCENE_REMOVALS = (
    "mod codec;\n", "mod instance;\n", "pub mod physics;\n",
    "pub use codec::{\n    CodecRegistrationError, DecodeError, EntityResolver, MissingEntityReference, SceneCodecError,\n"
    "    SceneCodecErrorKind, SceneCodecs,\n};\n",
    "pub use instance::{SceneInstance, SceneInstantiationError, instantiate};\n",
)
ASSET_GRAPHICS_REMOVALS = (
    "    Graphics(crate::TextureError),\n",
    '            AssetErrorKind::Graphics(error) => {\n'
    '                write!(output, "GPU resource creation failed ({error})")\n'
    '            }\n',
    "            AssetErrorKind::Graphics(error) => Some(error),\n",
)
CASES = {
    "foundations": Case(("transform", "input", "timing"), TRANSFORM + "mod input; mod timing;\n"
                        "pub use input::{InputState, Key, MouseButton};\n",
                        """use gamorama5000_engine::{Camera2d, Transform2d};
fn main() {
    assert_eq!(Transform2d::IDENTITY.transform_point([4.0, 8.0]), Some([4.0, 8.0]));
    assert_eq!(Camera2d::new([30.0, 40.0], 0.0, 1.0).unwrap()
        .world_to_screen([30.0, 40.0], (800.0, 600.0)), Some([400.0, 300.0]));
    println!("transform and camera projection passed");
}
"""),
    "ecs": Case(("ecs",), ECS, """use gamorama5000_engine::ecs::{CommandBuffer, World};
fn main() {
    let mut world = World::try_new().unwrap();
    world.register::<u32>().unwrap();
    let entity = world.spawn((42_u32,)).unwrap();
    assert_eq!(world.get::<u32>(entity).unwrap(), Some(&42));
    let mut commands = CommandBuffer::new();
    commands.despawn(entity).unwrap();
    commands.flush(&mut world).unwrap();
    assert!(world.get::<u32>(entity).is_err());
    println!("ECS spawn, read and deferred despawn passed");
}
"""),
    "physics-exact": Case(("physics",), PHYSICS, library_ok=False, tests_ok=False),
    "physics-core": Case(("physics",), PHYSICS, """use gamorama5000_engine::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, PhysicsWorld2d, Pose2d, Shape2d,
};
fn main() {
    let mut world = PhysicsWorld2d::new().unwrap();
    let body = world.create_body(BodyDesc2d { pose: Pose2d::default(),
        mode: BodyMode2d::Static }).unwrap();
    let collider = world.attach_collider(body, ColliderDesc2d::new(Shape2d::Circle { radius: 1.0 })).unwrap();
    assert!(world.collider(collider).is_ok());
    world.destroy_body(body).unwrap();
    assert!(world.collider(collider).is_err());
    println!("physics body and collider lifecycle passed");
}
""", {"physics/mod.rs": ("pub mod runtime;\n",)}, tests_ok=False),
    "physics-core-tests": Case(("physics",), PHYSICS, edits={
        "physics/mod.rs": ("pub mod runtime;\n",),
        "physics/events.rs": ("#[cfg(test)]\nmod tests;\n",),
    }),
    "physics-integration": Case(("physics", "ecs", "transform"), PHYSICS + ECS + TRANSFORM),
    "scene-exact": Case(("scene",), SCENE, library_ok=False, tests_ok=False),
    "scene-document": Case(("scene",), SCENE, """use gamorama5000_engine::scene::{ComponentKey, ComponentRecord, SceneDocument};
fn main() {
    let mut doc = SceneDocument::new();
    let id = doc.create_entity().unwrap();
    let key = ComponentKey::new("demo.health").unwrap();
    doc.add_component(id, ComponentRecord { key: key.clone(), version: 1, payload: 8 }).unwrap();
    assert_eq!(doc.component(id, &key).unwrap().unwrap().payload, 8);
    println!("authored document edit and lookup passed");
}
""", {"scene/mod.rs": SCENE_REMOVALS}),
    "scene-activation": Case(("scene", "ecs", "physics", "transform"), SCENE + ECS + PHYSICS + TRANSFORM),
    "scene-json": Case(("scene",), SCENE, edits={"scene/mod.rs": SCENE_REMOVALS}, tests_ok=False,
                       features=("scene-json",), externals=("serde", "serde_json")),
    "scene-json-integrated": Case(("scene", "ecs", "physics", "transform"), SCENE + ECS + PHYSICS + TRANSFORM,
                                  features=("scene-json",), externals=("serde", "serde_json")),
    "asset-paths": Case(("assets",), "pub mod assets;\n", library_ok=False, tests_ok=False),
    "asset-paths-adapted": Case(("assets",), "pub mod assets;\n",
                               edits={"assets.rs": ASSET_GRAPHICS_REMOVALS}),
    "asset-with-textures": Case(("assets", "texture"), "pub mod assets; mod texture;\n"
                                "pub use texture::{TextureError, TextureFilter, TextureHandle, TextureRegistry};\n",
                                externals=("wgpu", "pollster")),
    "drawing": Case(("drawing", "transform"), "mod drawing;\n" + TRANSFORM,
                    library_ok=False, tests_ok=False),
    "textures-drawing": Case(("drawing", "texture", "transform"),
                             "mod drawing; mod texture;\n" + TRANSFORM +
                             "pub use texture::{TextureError, TextureFilter, TextureHandle, TextureRegistry};\n",
                             externals=("wgpu", "pollster")),
    "audio": Case(("audio",), "pub mod audio;\n", """use gamorama5000_engine::audio::AudioSystem;
fn main() {
    let _system = AudioSystem::disabled().unwrap();
    println!("disabled audio constructed without opening native audio");
}
""", features=("audio",), externals=("kira",)),
    "audio-files": Case(("audio", "assets"), "pub mod audio; pub mod assets;\n",
                        library_ok=False, tests_ok=False,
                        features=("audio", "audio-files"), externals=("kira", "symphonia")),
    "audio-files-adapted": Case(("audio", "assets"), "pub mod audio; pub mod assets;\n",
                                edits={"assets.rs": ASSET_GRAPHICS_REMOVALS},
                                features=("audio", "audio-files"), externals=("kira", "symphonia")),
    "png-assets": Case(("assets", "texture"), "pub mod assets; mod texture;\n"
                       "pub use texture::{TextureError, TextureFilter, TextureHandle, TextureRegistry};\n",
                       features=("asset-png",), externals=("png", "wgpu", "pollster")),
}


def select_artifacts(log):
    found = {}
    search = set()
    raw = log.read_bytes()
    encoding = "utf-16" if raw.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    for line in raw.decode(encoding).splitlines():
        if not line.startswith("{"):
            continue
        event = json.loads(line)
        if event.get("reason") == "build-script-executed":
            search.update(str(path) if "=" in path else f"native={path}" for path in event["linked_paths"])
        if event.get("reason") != "compiler-artifact":
            continue
        for filename in event["filenames"]:
            artifact = Path(filename)
            if artifact.suffix in {".rlib", ".rmeta", ".dll", ".so", ".dylib"}:
                search.add(f"dependency={artifact.parent}")
            if artifact.suffix == ".rlib":
                found[event["target"]["name"]] = artifact
    return found, sorted(search)


def run_command(argv, directory, log, commands, expected):
    try:
        result = subprocess.run([str(item) for item in argv], cwd=directory, capture_output=True, timeout=120,
                                env={**os.environ, "CARGO_MANIFEST_DIR": str(directory.parent)})
        status, output = result.returncode, result.stdout + result.stderr
    except subprocess.TimeoutExpired as error:
        status, output = None, (error.output or b"") + (error.stderr or b"") + b"\nTIMEOUT\n"
    log.write_bytes(output)
    matched = expected is None or status is not None and (status == 0) == expected
    # A nonempty test discovery is required for a claimed test pass.
    commands.append({"command": [str(item) for item in argv], "cwd": str(directory), "log": log.name,
                     "exit": status, "expect_success": expected, "as_expected": matched})
    return status


def run_case(name, case, baseline, sources, target, evidence, artifacts, dependency_paths):
    base = target / name
    directory = base / ROOT
    directory.mkdir(parents=True, exist_ok=True)
    logs = evidence / name
    logs.mkdir(parents=True, exist_ok=True)
    manifest = {"revision": baseline, "case": name, "layout": list(case.modules),
                "features": list(case.features), "snapshot": [], "commands": [], "adaptations": case.edits,
                "externals": {key: str(artifacts.get(key, "")) for key in case.externals}}
    fixture_roots = {
        "png-assets": ("crates/engine/tests/fixtures/assets",),
        "scene-json": ("crates/engine/testdata",),
        "scene-json-integrated": ("crates/engine/testdata",),
        "audio-files": ("sandbox/assets/audio/chime.ogg", "sandbox/assets/audio/chime.wav"),
        "audio-files-adapted": ("sandbox/assets/audio/chime.ogg", "sandbox/assets/audio/chime.wav"),
    }
    manifest["fixtures"] = []
    if name in fixture_roots:
        fixtures = git("ls-tree", "-r", "--name-only", baseline, "--", *fixture_roots[name]).decode().splitlines()
        for path in fixtures:
            data = git("show", f"{baseline}:{path}")
            destination = base / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(data)
            manifest["fixtures"].append({"path": path, "sha256": hashlib.sha256(data).hexdigest()})
    for source, content in sorted(sources.items()):
        relative = source.removeprefix(ROOT)
        if not any(relative == module + ".rs" or relative.startswith(module + "/") for module in case.modules):
            continue
        destination = directory / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        actual = content
        for edit in case.edits.get(relative, ()):
            assert actual.count(edit) == 1, (name, relative, edit)
            actual = actual.replace(edit, "")
        destination.write_bytes(actual.encode())
        manifest["snapshot"].append({"production_path": source, "sha256": hashlib.sha256(content.encode()).hexdigest(),
                                     "copy_sha256": hashlib.sha256(actual.encode()).hexdigest()})
    (directory / "lib.rs").write_bytes(case.root.encode())
    (logs / "generated-lib.rs").write_bytes(case.root.encode())
    arguments = ["rustc", "--edition=2024", "--crate-name", "gamorama5000_engine", "lib.rs"]
    search = [part for path in dependency_paths for part in ("-L", path)] if case.externals else []
    arguments += search
    for feature in case.features:
        arguments += ["--cfg", f'feature="{feature}"']
    for package in case.externals:
        artifact = artifacts[package]
        arguments += ["--extern", f"{package}={artifact}"]
    commands = manifest["commands"]
    rlib = "libgamorama5000_engine.rlib"
    run_command([*arguments, "--crate-type", "rlib", "-o", rlib], directory, logs / "library.log",
                commands, case.library_ok)
    if run_command([*arguments, "--test", "-o", "tests.exe" if os.name == "nt" else "tests"],
                   directory, logs / "test-build.log", commands, case.tests_ok) == 0:
        binary = directory / ("tests.exe" if os.name == "nt" else "tests")
        run_command([binary, "--test-threads=2"], directory, logs / "tests.log", commands, True)
        commands[-1]["as_expected"] &= b"running 0 tests" not in (logs / "tests.log").read_bytes()
    if case.main:
        (directory / "probe.rs").write_bytes(case.main.encode())
        (logs / "generated-probe.rs").write_bytes(case.main.encode())
        binary = directory / ("probe.exe" if os.name == "nt" else "probe")
        if run_command(["rustc", "--edition=2024", "probe.rs", "--extern", f"gamorama5000_engine={rlib}",
                        *search, "-o", binary], directory, logs / "probe-build.log", commands, True) == 0:
            run_command([binary], directory, logs / "probe.log", commands, True)
    write_json(logs / "manifest.json", manifest)
    return all(command["as_expected"] for command in commands)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--revision", default="HEAD")
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--target", type=Path, required=True)
    parser.add_argument("--cargo-artifacts", type=Path)
    parser.add_argument("cases", nargs="*", choices=tuple(CASES))
    args = parser.parse_args()
    baseline = git("rev-parse", args.revision).decode().strip()
    sources = snapshot(baseline)
    artifacts, dependency_paths = select_artifacts(args.cargo_artifacts) if args.cargo_artifacts else ({}, [])
    args.evidence.mkdir(exist_ok=True, parents=True)
    status = {}
    for name in args.cases or CASES:
        case = CASES[name]
        if any(package not in artifacts for package in case.externals):
            status[name] = "skipped: missing Cargo artifact evidence"
        else:
            status[name] = "as-expected" if run_case(name, case, baseline, sources,
                                                    args.target.resolve(), args.evidence, artifacts,
                                                    dependency_paths) else "unexpected"
        print(f"{name}: {status[name]}", flush=True)
    write_json(args.evidence / "status.json", status)
    return int("unexpected" in status.values())


if __name__ == "__main__":
    raise SystemExit(main())

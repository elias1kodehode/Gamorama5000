//! In-memory scene feasibility proof against the public production ECS.
#![forbid(unsafe_code)]
#![cfg(test)]

use gamorama5000_engine::ecs::{Component, Entity, World};
use std::any::TypeId;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU32;

type SceneId = NonZeroU32;
type Key = &'static str;
type Bindings = BTreeMap<SceneId, Entity>;

// Only the shapes needed by these fixtures. There is no file parser.
#[derive(Debug, PartialEq, Eq)]
enum Payload {
    Integer(i32),
    Text(String),
    Unit,
    Reference(u32),
}

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    key: Key,
    version: u32,
    data: Payload,
}

#[derive(Debug, PartialEq, Eq)]
struct Row {
    id: u32,
    components: Vec<Entry>,
}

#[derive(Debug, PartialEq, Eq)]
enum Fault {
    WrongShape,
    InvalidReference(u32),
    MissingTarget(u32),
    StaleTarget,
    UnmappedTarget,
    DuplicateKey,
    DuplicateType,
    UnknownKey,
    UnsupportedVersion(u32),
    Ecs(String),
}

#[derive(Debug, PartialEq, Eq)]
enum Error {
    InvalidId(u32),
    DuplicateId(SceneId),
    Component { id: SceneId, key: Key, fault: Fault },
    Ecs(String),
}

type Decode = dyn Fn(&mut World, Entity, &Payload, &Bindings) -> Result<(), Fault>;
type Encode = dyn Fn(&World, Entity, &HashMap<Entity, SceneId>) -> Result<Option<Payload>, Fault>;
type EncodeValue<T> = fn(&T, &World, &HashMap<Entity, SceneId>) -> Result<Payload, Fault>;

struct Codec {
    version: u32,
    register: fn(&mut World) -> Result<(), Fault>,
    decode: Box<Decode>,
    encode: Box<Encode>,
}

#[derive(Default)]
struct Registry {
    codecs: BTreeMap<Key, Codec>,
    rust_types: HashSet<TypeId>,
}

impl Registry {
    fn add<T: Component>(
        &mut self,
        key: Key,
        version: u32,
        decode: fn(&Payload, &Bindings) -> Result<T, Fault>,
        encode: EncodeValue<T>,
    ) -> Result<(), Fault> {
        if self.codecs.contains_key(key) {
            return Err(Fault::DuplicateKey);
        }
        if !self.rust_types.insert(TypeId::of::<T>()) {
            return Err(Fault::DuplicateType);
        }
        self.codecs.insert(
            key,
            Codec {
                version,
                register: |world| world.register::<T>().map_err(ecs_fault),
                decode: Box::new(move |world, entity, payload, bindings| {
                    let value = decode(payload, bindings)?;
                    // Identical keys and duplicate Rust types have already been rejected.
                    assert!(world.insert(entity, value).map_err(ecs_fault)?.is_none());
                    Ok(())
                }),
                encode: Box::new(move |world, entity, reverse| {
                    world
                        .get::<T>(entity)
                        .map_err(ecs_fault)?
                        .map(|value| encode(value, world, reverse))
                        .transpose()
                }),
            },
        );
        Ok(())
    }
}

fn ecs_fault(error: impl std::fmt::Display) -> Fault {
    Fault::Ecs(error.to_string())
}

struct Instance {
    world: World,
    bindings: Bindings,
}

fn component_error(id: SceneId, key: Key, fault: Fault) -> Error {
    Error::Component { id, key, fault }
}

fn checked_rows<'a>(
    rows: &'a [Row],
    registry: &Registry,
) -> Result<BTreeMap<SceneId, &'a Row>, Error> {
    let mut checked = BTreeMap::new();
    for row in rows {
        let id = SceneId::new(row.id).ok_or(Error::InvalidId(row.id))?;
        if checked.insert(id, row).is_some() {
            return Err(Error::DuplicateId(id));
        }
        let mut keys = HashSet::new();
        for entry in &row.components {
            let error = |fault| component_error(id, entry.key, fault);
            if !keys.insert(entry.key) {
                return Err(error(Fault::DuplicateKey));
            }
            let codec = registry
                .codecs
                .get(entry.key)
                .ok_or_else(|| error(Fault::UnknownKey))?;
            if entry.version != codec.version {
                return Err(error(Fault::UnsupportedVersion(entry.version)));
            }
        }
    }
    Ok(checked)
}

fn instantiate(rows: &[Row], registry: &Registry) -> Result<Instance, Error> {
    let checked = checked_rows(rows, registry)?;
    let mut world = World::try_new().map_err(|error| Error::Ecs(error.to_string()))?;
    for codec in registry.codecs.values() {
        (codec.register)(&mut world).map_err(|fault| Error::Ecs(format!("{fault:?}")))?;
    }
    let mut bindings = Bindings::new();
    for &id in checked.keys() {
        let entity = world
            .spawn(())
            .map_err(|error| Error::Ecs(error.to_string()))?;
        bindings.insert(id, entity);
    }
    for (id, row) in checked {
        let entity = bindings[&id];
        for entry in &row.components {
            let codec = &registry.codecs[entry.key];
            (codec.decode)(&mut world, entity, &entry.data, &bindings)
                .map_err(|fault| component_error(id, entry.key, fault))?;
        }
    }
    Ok(Instance { world, bindings })
}

// A narrow encode probe, not a proposed Milestone 8 runtime-export API.
fn encode_snapshot(instance: &Instance, registry: &Registry) -> Result<Vec<Row>, Error> {
    let reverse: HashMap<_, _> = instance
        .bindings
        .iter()
        .map(|(&id, &entity)| (entity, id))
        .collect();
    let mut rows = Vec::new();
    for (&id, &entity) in &instance.bindings {
        let mut components = Vec::new();
        for (&key, codec) in &registry.codecs {
            if let Some(data) = (codec.encode)(&instance.world, entity, &reverse)
                .map_err(|fault| component_error(id, key, fault))?
            {
                components.push(Entry {
                    key,
                    version: codec.version,
                    data,
                });
            }
        }
        rows.push(Row {
            id: id.get(),
            components,
        });
    }
    Ok(rows)
}

struct Energy(i32);
struct Name(String);
struct Marker<const N: u8>;
struct Target(Entity);
struct RuntimeCache(Box<u32>);

fn add_marker<const N: u8>(registry: &mut Registry, key: Key) {
    registry
        .add(
            key,
            1,
            |data, _| match data {
                Payload::Unit => Ok(Marker::<N>),
                _ => Err(Fault::WrongShape),
            },
            |_, _, _| Ok(Payload::Unit),
        )
        .unwrap();
}

fn registry() -> Registry {
    let mut registry = Registry::default();
    registry
        .add(
            "demo.energy",
            1,
            |data, _| match data {
                Payload::Integer(n) => Ok(Energy(*n)),
                _ => Err(Fault::WrongShape),
            },
            |energy, _, _| Ok(Payload::Integer(energy.0)),
        )
        .unwrap();
    registry
        .add(
            "demo.name",
            1,
            |data, _| match data {
                Payload::Text(text) => Ok(Name(text.clone())),
                _ => Err(Fault::WrongShape),
            },
            |name, _, _| Ok(Payload::Text(name.0.clone())),
        )
        .unwrap();
    registry
        .add(
            "demo.target",
            1,
            |data, bindings| {
                let Payload::Reference(raw) = data else {
                    return Err(Fault::WrongShape);
                };
                let id = SceneId::new(*raw).ok_or(Fault::InvalidReference(*raw))?;
                bindings
                    .get(&id)
                    .copied()
                    .map(Target)
                    .ok_or(Fault::MissingTarget(*raw))
            },
            |target, world, reverse| {
                if !world.is_alive(target.0) {
                    return Err(Fault::StaleTarget);
                }
                let id = reverse.get(&target.0).ok_or(Fault::UnmappedTarget)?;
                Ok(Payload::Reference(id.get()))
            },
        )
        .unwrap();
    add_marker::<0>(&mut registry, "demo.marker");
    registry
}

fn fixture() -> Vec<Row> {
    vec![
        Row {
            id: 1,
            components: vec![
                entry("demo.target", Payload::Reference(2)),
                entry("demo.name", Payload::Text("Enemy".into())),
                entry("demo.energy", Payload::Integer(42)),
                entry("demo.marker", Payload::Unit),
            ],
        },
        Row {
            id: 2,
            components: vec![entry("demo.target", Payload::Reference(1))],
        },
    ]
}

fn entry(key: Key, data: Payload) -> Entry {
    Entry {
        key,
        version: 1,
        data,
    }
}

fn id(raw: u32) -> SceneId {
    SceneId::new(raw).unwrap()
}

fn target_error(raw: u32, fault: Fault) -> Error {
    component_error(id(raw), "demo.target", fault)
}

#[test]
fn typed_codecs_reconstruct_owning_numeric_marker_and_cyclic_references() {
    let registry = registry();
    let rows = fixture();
    let a = instantiate(&rows, &registry).unwrap();
    let b = instantiate(&rows, &registry).unwrap();
    for scene in [&a, &b] {
        let enemy = scene.bindings[&id(1)];
        let player = scene.bindings[&id(2)];
        assert_eq!(scene.world.get::<Target>(enemy).unwrap().unwrap().0, player);
        assert_eq!(scene.world.get::<Target>(player).unwrap().unwrap().0, enemy);
        assert_eq!(scene.world.get::<Energy>(enemy).unwrap().unwrap().0, 42);
        assert_eq!(scene.world.get::<Name>(enemy).unwrap().unwrap().0, "Enemy");
        assert!(scene.world.get::<Marker<0>>(enemy).unwrap().is_some());
    }
    assert_ne!(a.bindings[&id(1)], b.bindings[&id(1)]);
    assert_ne!(a.bindings[&id(2)], b.bindings[&id(2)]);
    assert!(!a.world.is_alive(b.bindings[&id(1)]));
    let mut expected = rows;
    expected[0].components.sort_by_key(|entry| entry.key);
    assert_eq!(encode_snapshot(&a, &registry).unwrap(), expected);
    assert_eq!(encode_snapshot(&b, &registry).unwrap(), expected);
}

#[test]
fn rejects_duplicate_id_duplicate_component_and_codec_aliases() {
    let mut registry = registry();
    assert_eq!(
        registry.add::<Marker<0>>(
            "demo.alias",
            1,
            |_, _| Ok(Marker),
            |_, _, _| Ok(Payload::Unit)
        ),
        Err(Fault::DuplicateType)
    );
    assert_eq!(
        registry.add::<Marker<1>>(
            "demo.marker",
            1,
            |_, _| Ok(Marker),
            |_, _, _| Ok(Payload::Unit)
        ),
        Err(Fault::DuplicateKey)
    );
    let mut rows = fixture();
    rows[1].id = 1;
    assert_eq!(
        instantiate(&rows, &registry).err(),
        Some(Error::DuplicateId(id(1)))
    );
    rows[1].id = 2;
    rows[1]
        .components
        .push(entry("demo.target", Payload::Reference(1)));
    assert_eq!(
        instantiate(&rows, &registry).err(),
        Some(target_error(2, Fault::DuplicateKey))
    );
    rows[0].id = 0;
    assert_eq!(
        instantiate(&rows, &registry).err(),
        Some(Error::InvalidId(0))
    );
}

#[test]
fn validates_schema_keys_versions_and_reference_representation() {
    let registry = registry();
    let mut rows = fixture();
    let reference = &mut rows[1].components[0];
    reference.version = 2;
    assert_eq!(
        instantiate(&rows, &registry).err(),
        Some(target_error(2, Fault::UnsupportedVersion(2)))
    );
    rows[1].components[0] = entry("demo.target", Payload::Reference(0));
    assert_eq!(
        instantiate(&rows, &registry).err(),
        Some(target_error(2, Fault::InvalidReference(0)))
    );
    rows[1].components[0] = entry("demo.target", Payload::Integer(1));
    assert_eq!(
        instantiate(&rows, &registry).err(),
        Some(target_error(2, Fault::WrongShape))
    );
    rows[1].components[0] = entry("demo.unknown", Payload::Unit);
    assert_eq!(
        instantiate(&rows, &registry).err(),
        Some(component_error(id(2), "demo.unknown", Fault::UnknownKey))
    );
}

#[test]
fn failed_staging_preserves_active_world_and_authored_bindings() {
    let registry = registry();
    let mut active = instantiate(&fixture(), &registry).unwrap();
    let before = encode_snapshot(&active, &registry).unwrap();
    let bindings = active.bindings.clone();
    let mut replacement = fixture();
    // Row 1 has already been fully reconstructed in staging when row 2 fails.
    replacement[1].components[0].data = Payload::Reference(99);
    let replace = |active: &mut Instance| -> Result<(), Error> {
        *active = instantiate(&replacement, &registry)?;
        Ok(())
    };
    assert_eq!(
        replace(&mut active),
        Err(target_error(2, Fault::MissingTarget(99)))
    );
    assert_eq!(active.bindings, bindings);
    assert_eq!(encode_snapshot(&active, &registry).unwrap(), before);
    assert_eq!(active.world.diagnostics().live_entities, 2);
}

#[test]
fn inserts_ten_components_and_leaves_runtime_only_types_opted_out() {
    let mut registry = registry();
    add_marker::<1>(&mut registry, "demo.marker1");
    add_marker::<2>(&mut registry, "demo.marker2");
    add_marker::<3>(&mut registry, "demo.marker3");
    add_marker::<4>(&mut registry, "demo.marker4");
    add_marker::<5>(&mut registry, "demo.marker5");
    add_marker::<6>(&mut registry, "demo.marker6");
    let mut rows = fixture();
    for key in [
        "demo.marker1",
        "demo.marker2",
        "demo.marker3",
        "demo.marker4",
        "demo.marker5",
        "demo.marker6",
    ] {
        rows[0].components.push(entry(key, Payload::Unit));
    }
    let mut scene = instantiate(&rows, &registry).unwrap();
    let enemy = scene.bindings[&id(1)];
    scene.world.register::<RuntimeCache>().unwrap();
    scene
        .world
        .insert(enemy, RuntimeCache(Box::new(77)))
        .unwrap();
    scene.world.spawn((RuntimeCache(Box::new(88)),)).unwrap();
    assert_eq!(
        *scene.world.get::<RuntimeCache>(enemy).unwrap().unwrap().0,
        77
    );
    let snapshot = encode_snapshot(&scene, &registry).unwrap();
    assert_eq!(snapshot.len(), 2);
    assert_eq!(snapshot[0].components.len(), 10);
    rows[0].components.sort_by_key(|entry| entry.key);
    assert_eq!(snapshot, rows);
}

#[test]
fn encoding_rejects_runtime_only_and_destroyed_reference_targets() {
    let registry = registry();
    let mut scene = instantiate(&fixture(), &registry).unwrap();
    let enemy = scene.bindings[&id(1)];
    let player = scene.bindings[&id(2)];
    let transient = scene.world.spawn(()).unwrap();
    scene.world.insert(enemy, Target(transient)).unwrap();
    assert_eq!(
        encode_snapshot(&scene, &registry),
        Err(target_error(1, Fault::UnmappedTarget))
    );
    scene.world.insert(enemy, Target(player)).unwrap();
    scene.world.despawn(player).unwrap();
    assert_eq!(
        encode_snapshot(&scene, &registry),
        Err(target_error(1, Fault::StaleTarget))
    );
}

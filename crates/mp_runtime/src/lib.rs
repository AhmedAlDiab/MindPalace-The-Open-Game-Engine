//! Deterministic runtime: ECS, fixed 60 Hz stepping, JSON snapshots.
//!
//! The runtime is deliberately free of windowing and file IO. `mp sim`,
//! `mp snap`, `mp preview` and a real Android app all drive the same
//! [`GameApp`], so what a headless test hashes is what the device renders.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use mp_core::{Color, DeterministicRng, Mat4, StableId, Vec3};
use mp_ecs::{Entity, MpWorld};
use mp_render::{CameraView, QUAD_FLAG_SDF, QuadInstance};
use mp_schema::{
    Camera2D, Components, EntityDef, SNAPSHOT_SCHEMA_URL, Scene, ShapeKind, ShapeSdf, Transform,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A hook that registers components and systems before the scene is loaded.
pub trait GamePlugin: Send + Sync + 'static {
    fn register(&self, app: &mut GameApp);
}

/// M1's built-in plugin: the declarative scene components.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeclarativePlugin;

impl GamePlugin for DeclarativePlugin {
    fn register(&self, app: &mut GameApp) {
        app.register_component::<Transform>("Transform");
        app.register_component::<Camera2D>("Camera2D");
        app.register_component::<ShapeSdf>("ShapeSdf");
    }
}

type ExtractFn = fn(&mp_ecs::World, Entity) -> Option<Value>;

struct ComponentEntry {
    name: &'static str,
    extract: ExtractFn,
}

/// Type-erased serde hooks for registered components.
///
/// This is what makes JSON scenes and `--dump-state` work without reflection:
/// each registered type knows how to serialise itself from a `hecs::Entity`.
#[derive(Default)]
pub struct ComponentRegistry {
    entries: Vec<ComponentEntry>,
}

impl ComponentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<T>(&mut self, name: &'static str)
    where
        T: Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        if self.entries.iter().any(|entry| entry.name == name) {
            return;
        }
        self.entries.push(ComponentEntry {
            name,
            extract: extract_component::<T>,
        });
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.iter().any(|entry| entry.name == name)
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().map(|entry| entry.name)
    }

    fn snapshot_entity(&self, world: &mp_ecs::World, entity: Entity) -> BTreeMap<String, Value> {
        let mut components = BTreeMap::new();
        for entry in &self.entries {
            if let Some(value) = (entry.extract)(world, entity) {
                components.insert(entry.name.to_owned(), value);
            }
        }
        components
    }
}

fn extract_component<T>(world: &mp_ecs::World, entity: Entity) -> Option<Value>
where
    T: Serialize + Send + Sync + 'static,
{
    let component = world.get::<&T>(entity).ok()?;
    serde_json::to_value(&*component).ok()
}

/// One pointer sample in an input replay script.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct InputEvent {
    pub tick: u64,
    /// Stable id to move. When omitted, an entity named `player` is moved.
    #[serde(default)]
    pub target: Option<u64>,
    pub x: f32,
    pub y: f32,
    /// Free-form phase label (`down`, `move`, `up`); M1 only uses position.
    #[serde(default)]
    pub phase: Option<String>,
}

/// JSON input script, sorted by tick when installed.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct InputScript {
    #[serde(default)]
    pub events: Vec<InputEvent>,
}

/// Why a scene could not be turned into a live world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    DuplicateId(u64),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::DuplicateId(id) => write!(f, "duplicate entity id {id}"),
        }
    }
}

impl std::error::Error for BuildError {}

/// Canonical snapshot of the whole simulation.
#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    #[serde(rename = "$schema")]
    pub schema: &'static str,
    pub tick: u64,
    pub time_seconds: f64,
    pub state_hash: String,
    pub entities: Vec<SnapshotEntity>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SnapshotEntity {
    pub id: u64,
    pub name: Option<String>,
    pub components: BTreeMap<String, Value>,
}

struct PendingEntity {
    id: StableId,
    def: EntityDef,
    transform: Option<Transform>,
}

/// The deterministic app. All gameplay state lives here.
pub struct GameApp {
    scene: Scene,
    world: MpWorld,
    registry: ComponentRegistry,
    rng: DeterministicRng,
    tick: u64,
    camera: Camera2D,
    names: BTreeMap<StableId, Option<String>>,
    input: BTreeMap<u64, Vec<InputEvent>>,
}

impl GameApp {
    /// Build an app from an already-validated scene.
    ///
    /// The built-in [`DeclarativePlugin`] is installed before entities are
    /// spawned, so a freshly loaded scene can be snapshotted immediately.
    pub fn from_scene(scene: Scene, seed: u64) -> Result<Self, BuildError> {
        let mut app = Self {
            camera: Camera2D::centered_on(scene.canvas.width, scene.canvas.height),
            scene,
            world: MpWorld::new(),
            registry: ComponentRegistry::new(),
            rng: DeterministicRng::new(seed),
            tick: 0,
            names: BTreeMap::new(),
            input: BTreeMap::new(),
        };
        DeclarativePlugin.register(&mut app);
        app.load_entities()?;
        Ok(app)
    }

    pub fn register_component<T>(&mut self, name: &'static str)
    where
        T: Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        self.registry.register::<T>(name);
    }

    pub fn registry(&self) -> &ComponentRegistry {
        &self.registry
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Rebuild the world from a new scene while preserving deterministic
    /// progress: the tick counter, replay input and RNG state survive. The
    /// rebuild is transactional — if the new scene cannot be loaded, the
    /// current app is left untouched.
    pub fn reload_scene(&mut self, scene: Scene) -> Result<(), BuildError> {
        let mut rebuilt = Self::from_scene(scene, 0)?;
        rebuilt.tick = self.tick;
        rebuilt.input = self.input.clone();
        rebuilt.rng = self.rng.clone();
        *self = rebuilt;
        Ok(())
    }

    pub fn world(&self) -> &MpWorld {
        &self.world
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn time_seconds(&self) -> f64 {
        self.tick as f64 * mp_core::FIXED_TIMESTEP_SECS
    }

    pub fn camera(&self) -> &Camera2D {
        &self.camera
    }

    /// Replace the input replay script. Events are applied at exact tick
    /// boundaries by [`GameApp::step`].
    pub fn set_input_script(&mut self, script: InputScript) {
        self.input.clear();
        for event in script.events {
            self.input.entry(event.tick).or_default().push(event);
        }
    }

    /// Advance exactly one 60 Hz tick.
    pub fn step(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        self.apply_input(self.tick);
        if self.scene.demo_motion {
            self.demo_motion_tick();
        }
    }

    /// Advance `count` ticks.
    pub fn run_ticks(&mut self, count: u64) {
        for _ in 0..count {
            self.step();
        }
    }

    fn load_entities(&mut self) -> Result<(), BuildError> {
        let assigned = assign_ids(&self.scene.root_entities);
        let mut pending = Vec::with_capacity(self.scene.root_entities.len());

        for (def, id) in self.scene.root_entities.iter().cloned().zip(assigned) {
            let id = StableId(id);
            let transform = def.components.transform.clone();
            pending.push(PendingEntity { id, def, transform });
        }

        let mut camera_loaded = false;
        for PendingEntity { id, def, transform } in pending {
            let Some(entity) = self.world.spawn_with_id(id) else {
                return Err(BuildError::DuplicateId(id.raw()));
            };

            let Components {
                camera_2d,
                shape_sdf,
                ..
            } = def.components;

            if let Some(transform) = transform {
                self.insert_component(entity, transform);
            }

            if let Some(camera) = camera_2d {
                if !camera_loaded {
                    self.camera = camera.clone();
                    camera_loaded = true;
                }
                self.insert_component(entity, camera);
            }

            if let Some(shape) = shape_sdf {
                // A shape without a transform is drawn at the canvas origin.
                if self.world.world().get::<&Transform>(entity).is_err() {
                    self.insert_component(entity, Transform::default());
                }
                self.insert_component(entity, shape);
            }

            self.names.insert(id, def.name);
        }

        Ok(())
    }

    fn insert_component<T>(&mut self, entity: Entity, component: T)
    where
        T: Send + Sync + 'static,
    {
        // `insert` fails only if the entity was despawned; that cannot happen
        // during scene loading.
        let _ = self.world.world_mut().insert_one(entity, component);
    }

    fn apply_input(&mut self, tick: u64) {
        let Some(events) = self.input.get(&tick) else {
            return;
        };
        let events = events.clone();
        for event in events {
            let target = match event.target {
                Some(id) => Some(StableId(id)),
                None => self.find_named("player"),
            };
            let Some(id) = target else { continue };
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            if let Ok(mut transform) = self.world.world_mut().get::<&mut Transform>(entity) {
                transform.x = event.x;
                transform.y = event.y;
            }
        }
    }

    fn find_named(&self, name: &str) -> Option<StableId> {
        self.names.iter().find_map(|(id, candidate)| {
            candidate
                .as_deref()
                .filter(|value| *value == name)
                .map(|_| *id)
        })
    }

    fn demo_motion_tick(&mut self) {
        let ids: Vec<StableId> = self.world.ids().collect();
        let time = self.tick as f32 * mp_core::FIXED_TIMESTEP_SECS as f32;
        for (index, id) in ids.into_iter().enumerate() {
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            let Ok(mut transform) = self.world.world_mut().get::<&mut Transform>(entity) else {
                continue;
            };
            // Deterministic RNG draw in StableId order. This is the only
            // entropy source during a tick.
            let jitter = (self.rng.next_f32() - 0.5) * 0.04;
            transform.rot += jitter;
            transform.y += (time * 0.9 + index as f32 * 0.7).sin() * 0.35;
        }
    }

    /// Serialise every registered component, sorted by `StableId`.
    pub fn snapshot(&self) -> Snapshot {
        let mut entities = Vec::with_capacity(self.world.len());
        for id in self.world.ids() {
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            entities.push(SnapshotEntity {
                id: id.raw(),
                name: self.names.get(&id).cloned().flatten(),
                components: self.registry.snapshot_entity(self.world.world(), entity),
            });
        }

        let state_hash = canonical_state_hash(self.tick, self.time_seconds(), &entities);
        Snapshot {
            schema: SNAPSHOT_SCHEMA_URL,
            tick: self.tick,
            time_seconds: self.time_seconds(),
            state_hash,
            entities,
        }
    }

    /// Canonical compact JSON of `{tick, time_seconds, entities}`. Two runs
    /// with the same seed and inputs produce identical bytes.
    pub fn canonical_state_string(&self) -> String {
        let snapshot = self.snapshot();
        let value = canonical_state_value(snapshot.tick, snapshot.time_seconds, &snapshot.entities);
        serde_json::to_string(&value).expect("canonical state is serialisable")
    }

    /// Build one draw instance per visible `ShapeSdf`.
    pub fn quads(&self) -> Vec<QuadInstance> {
        let mut quads = Vec::new();
        for id in self.world.ids() {
            let Some(entity) = self.world.entity(id) else {
                continue;
            };
            let Ok(transform) = self.world.world().get::<&Transform>(entity) else {
                continue;
            };
            let Ok(shape) = self.world.world().get::<&ShapeSdf>(entity) else {
                continue;
            };
            quads.push(shape_quad(&transform, &shape));
        }
        quads
    }

    /// Camera in a form the renderer understands.
    pub fn camera_view(&self) -> CameraView {
        CameraView {
            x: self.camera.x,
            y: self.camera.y,
            zoom: self.camera.zoom,
        }
    }

    /// Logical canvas size (authoring coordinates).
    pub fn canvas_size(&self) -> (u32, u32) {
        (
            self.scene.canvas.width.max(1),
            self.scene.canvas.height.max(1),
        )
    }

    /// Background colour in linear-light RGBA, ready for a clear pass.
    pub fn clear_color_linear(&self) -> [f32; 4] {
        let background = self.scene.canvas.background;
        Color::new(background[0], background[1], background[2], background[3]).to_linear()
    }

    /// Background colour as 8-bit sRGB, for pixel-difference checks.
    pub fn background_srgb8(&self) -> [u8; 4] {
        let background = self.scene.canvas.background;
        Color::new(background[0], background[1], background[2], background[3]).to_srgb8()
    }

    /// Move the preview pointer. Targets the entity named `player` when one
    /// exists, otherwise the first shape, which makes `mp preview` immediately
    /// interactive for any scaffolded scene.
    ///
    /// This is *not* part of deterministic stepping: `mp sim` only consumes
    /// [`InputScript`] events, so a live window can never influence a replay.
    pub fn apply_pointer(&mut self, x: f32, y: f32) {
        let target = self.find_named("player").or_else(|| {
            let mut found = None;
            for id in self.world.ids() {
                let Some(entity) = self.world.entity(id) else {
                    continue;
                };
                if self.world.world().get::<&ShapeSdf>(entity).is_ok() {
                    found = Some(id);
                    break;
                }
            }
            found
        });

        let Some(id) = target else {
            return;
        };
        let Some(entity) = self.world.entity(id) else {
            return;
        };
        if let Ok(mut transform) = self.world.world_mut().get::<&mut Transform>(entity) {
            transform.x = x;
            transform.y = y;
        }
    }
}

fn shape_quad(transform: &Transform, shape: &ShapeSdf) -> QuadInstance {
    let half_w = (shape.size[0] * transform.scale_x.abs() * 0.5).max(0.0);
    let half_h = (shape.size[1] * transform.scale_y.abs() * 0.5).max(0.0);

    let model = Mat4::from_translation(Vec3::new(transform.x, transform.y, 0.0))
        * Mat4::from_rotation_z(transform.rot)
        * Mat4::from_scale(Vec3::new(half_w, half_h, 1.0));

    let radius = match shape.shape {
        ShapeKind::Circle => half_w.min(half_h),
        ShapeKind::RoundedRect => shape.corner_radius.min(half_w.min(half_h)),
    };

    QuadInstance {
        model_matrix: model.to_cols_array(),
        uv_min_max: [half_w, half_h, 0.0, 0.0],
        color_rgba: linear_rgba(shape.fill),
        corner_radii: [radius, 0.0, 0.0, 0.0],
        border_color: linear_rgba(shape.border),
        params: [shape.border_width.max(0.0), 1.0, 0.0, 0.0],
        flags: [QUAD_FLAG_SDF, 0, 0, 0],
    }
}

fn linear_rgba(srgb: [f32; 4]) -> [f32; 4] {
    Color::new(srgb[0], srgb[1], srgb[2], srgb[3]).to_linear()
}

/// Deterministic id assignment: explicit ids win, missing ids take the
/// smallest positive integers in array order.
pub fn assign_ids(entities: &[EntityDef]) -> Vec<u64> {
    let explicit: BTreeSet<u64> = entities.iter().filter_map(|entity| entity.id).collect();
    let mut assigned = BTreeSet::new();
    let mut next = 1u64;

    entities
        .iter()
        .map(|entity| match entity.id {
            Some(id) => {
                assigned.insert(id);
                id
            }
            None => {
                while explicit.contains(&next) || assigned.contains(&next) {
                    next += 1;
                }
                assigned.insert(next);
                next += 1;
                next - 1
            }
        })
        .collect()
}

fn canonical_state_value(tick: u64, time_seconds: f64, entities: &[SnapshotEntity]) -> Value {
    let mut root = serde_json::Map::new();
    root.insert("tick".to_owned(), Value::from(tick));
    root.insert("time_seconds".to_owned(), Value::from(time_seconds));
    root.insert(
        "entities".to_owned(),
        serde_json::to_value(entities).expect("entities are serialisable"),
    );
    let mut value = Value::Object(root);
    canonicalize(&mut value);
    value
}

fn canonical_state_hash(tick: u64, time_seconds: f64, entities: &[SnapshotEntity]) -> String {
    let value = canonical_state_value(tick, time_seconds, entities);
    let bytes = serde_json::to_vec(&value).expect("canonical state is serialisable");
    format!("{:016x}", fnv1a64(&bytes))
}

/// Recursively normalise numbers so `-0.0` and `0.0` hash identically.
fn canonicalize(value: &mut Value) {
    match value {
        Value::Number(number) => {
            if number.is_f64() {
                if let Some(float) = number.as_f64() {
                    if float == 0.0 {
                        *number = serde_json::Number::from_f64(0.0).expect("zero is finite");
                    }
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                canonicalize(item);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                canonicalize(item);
            }
        }
        _ => {}
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::{Canvas, ShapeKind};

    fn scene() -> Scene {
        Scene {
            version: 1,
            name: "test".into(),
            demo_motion: true,
            canvas: Canvas {
                width: 1080,
                height: 2400,
                background: [0.0, 0.0, 0.0, 1.0],
            },
            root_entities: vec![EntityDef {
                id: None,
                name: Some("card".into()),
                components: Components {
                    transform: Some(Transform {
                        x: 540.0,
                        y: 1200.0,
                        ..Transform::default()
                    }),
                    camera_2d: None,
                    shape_sdf: Some(ShapeSdf {
                        shape: ShapeKind::RoundedRect,
                        size: [800.0, 500.0],
                        corner_radius: 64.0,
                        fill: [0.2, 0.6, 0.9, 1.0],
                        border: [1.0, 1.0, 1.0, 1.0],
                        border_width: 8.0,
                    }),
                },
            }],
        }
    }

    #[test]
    fn missing_ids_are_assigned_in_order() {
        fn empty(id: Option<u64>) -> EntityDef {
            EntityDef {
                id,
                name: None,
                components: Components::default(),
            }
        }
        let entities = vec![empty(Some(2)), empty(None), empty(None)];
        assert_eq!(assign_ids(&entities), vec![2, 1, 3]);
    }

    #[test]
    fn same_seed_same_hash() {
        let mut a = GameApp::from_scene(scene(), 42).unwrap();
        let mut b = GameApp::from_scene(scene(), 42).unwrap();
        a.run_ticks(600);
        b.run_ticks(600);
        assert_eq!(a.snapshot().state_hash, b.snapshot().state_hash);
        assert_eq!(a.canonical_state_string(), b.canonical_state_string());
    }

    #[test]
    fn different_seed_changes_hash() {
        let mut a = GameApp::from_scene(scene(), 42).unwrap();
        let mut b = GameApp::from_scene(scene(), 43).unwrap();
        a.run_ticks(120);
        b.run_ticks(120);
        assert_ne!(a.snapshot().state_hash, b.snapshot().state_hash);
    }

    #[test]
    fn snapshot_has_sorted_entities_and_components() {
        let app = GameApp::from_scene(scene(), 1).unwrap();
        let snapshot = app.snapshot();
        assert_eq!(snapshot.entities.len(), 1);
        let components = &snapshot.entities[0].components;
        assert!(components.contains_key("ShapeSdf"));
        assert!(components.contains_key("Transform"));
        assert_eq!(components.keys().cloned().collect::<Vec<_>>(), {
            let mut keys: Vec<_> = components.keys().cloned().collect();
            keys.sort();
            keys
        });
    }

    #[test]
    fn quads_match_shapes() {
        let app = GameApp::from_scene(scene(), 1).unwrap();
        let quads = app.quads();
        assert_eq!(quads.len(), 1);
        assert_eq!(quads[0].flags[0], QUAD_FLAG_SDF);
        assert_eq!(quads[0].uv_min_max[0], 400.0);
        assert_eq!(quads[0].uv_min_max[1], 250.0);
    }

    #[test]
    fn reload_scene_preserves_tick_and_updates_quads() {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        app.run_ticks(37);

        let mut next = scene();
        next.root_entities[0]
            .components
            .shape_sdf
            .as_mut()
            .unwrap()
            .fill = [0.9, 0.1, 0.2, 1.0];
        app.reload_scene(next).unwrap();

        assert_eq!(app.tick(), 37);
        let expected = Color::new(0.9, 0.1, 0.2, 1.0).to_linear();
        assert!(app.quads().iter().any(|quad| quad.color_rgba == expected));
    }

    #[test]
    fn reload_scene_rejects_duplicate_ids_without_mutating() {
        let mut app = GameApp::from_scene(scene(), 1).unwrap();
        let before = app.canonical_state_string();

        let mut bad = scene();
        bad.root_entities[0].id = Some(1);
        let mut duplicate = bad.root_entities[0].clone();
        duplicate.id = Some(1);
        bad.root_entities.push(duplicate);

        assert!(app.reload_scene(bad).is_err());
        assert_eq!(before, app.canonical_state_string());
    }
}

//! Auto-wired scene effects: tweens, particle emitters, transitions and
//! flipbooks stepped inside the deterministic 60 Hz tick.
//!
//! [`FxState`] is built once from the scene's declarative definitions
//! (cold allocation) and then stepped/emitted allocation-free, so wrapping
//! it into `GameApp` costs nothing per frame. Scenes without effect
//! definitions keep an idle state and therefore identical hashes.

use std::collections::BTreeMap;

use mp_core::Easing;
use mp_ecs::MpWorld;
use mp_render_2d::{QUAD_MODE_SDF, QuadInstance};
use mp_schema::{EasingName, EmitterDef, Scene, TransitionKindName, TweenPropertyName};

use crate::flipbook::FlipbookPool;
use crate::particles::{EmitterSpec, ParticlePool};
use crate::transition::{SceneTransition, TransitionEvent, TransitionKind, TransitionState};
use crate::tween::{MAX_TWEENS, TweenPool, TweenProperty, TweenWrite};
use crate::{AtlasAsset, StableId};

/// Report the runtime's first-transition-only behavior after semantic validation.
pub fn append_transition_warnings(
    file: &str,
    scene: &Scene,
    report: &mut mp_schema::ValidationReport,
) {
    if scene.transitions.len() > 1 {
        report.warnings.push(mp_schema::ValidationError {
            file: file.to_owned(),
            path: "$.transitions[1]".into(),
            code: "IGNORED_TRANSITIONS".into(),
            message: "Only the first transition is used; later transitions are ignored.".into(),
            hint: "Keep only the transition you want to use at index 0.".into(),
        });
    }
}

#[derive(Clone, Debug)]
struct EmitterState {
    spec: EmitterSpec,
    entity: StableId,
    acc: f32,
    burst: u16,
}

/// All declarative scene effects for one loaded scene.
pub struct FxState {
    tweens: TweenPool,
    tween_writes: Box<[TweenWrite]>,
    particles: ParticlePool,
    emitters: Vec<EmitterState>,
    transition: SceneTransition,
    flipbooks: FlipbookPool,
}

impl FxState {
    pub(crate) fn particles(&self) -> &ParticlePool {
        &self.particles
    }
    pub(crate) fn particles_mut(&mut self) -> &mut ParticlePool {
        &mut self.particles
    }
    pub(crate) fn flipbooks_mut(&mut self) -> &mut FlipbookPool {
        &mut self.flipbooks
    }
    pub(crate) fn dropped_tweens(&self) -> u32 {
        self.tweens.dropped_tweens()
    }
    pub(crate) fn begin_transition(&mut self) {
        self.transition.begin();
    }
    pub(crate) fn transition(&self) -> SceneTransition {
        self.transition
    }
    pub(crate) fn set_transition(&mut self, transition: SceneTransition) {
        self.transition = transition;
    }
    /// Construct from scene.
    pub fn from_scene(scene: &Scene, seed: u64) -> Self {
        let mut tweens = TweenPool::new();
        for def in &scene.tweens {
            tweens.tween(
                StableId(def.entity),
                map_property(def.property),
                def.from,
                def.to,
                def.seconds,
                map_easing(def.easing),
            );
        }
        let emitters = scene
            .particle_emitters
            .iter()
            .map(|def| EmitterState {
                spec: spec_from_def(def),
                entity: StableId(def.entity),
                acc: 0.0,
                burst: def.burst,
            })
            .collect();
        let (transition, flipbooks) = (
            match scene.transitions.first() {
                Some(def) => {
                    let mut transition = SceneTransition::new(
                        map_transition(def.kind),
                        def.out_seconds,
                        def.in_seconds,
                    );
                    transition.begin_enter();
                    transition
                }
                None => SceneTransition::default(),
            },
            FlipbookPool::from_defs(&scene.flipbooks),
        );
        Self {
            tweens,
            tween_writes: vec![
                TweenWrite {
                    id: StableId(0),
                    property: TweenProperty::Position,
                    value: [0.0; 4],
                };
                MAX_TWEENS
            ]
            .into_boxed_slice(),
            particles: ParticlePool::new(seed),
            emitters,
            transition,
            flipbooks,
        }
    }

    /// Advance every effect by one fixed step (`dt` seconds).
    ///
    /// Returns the transition event produced by this step so the host can
    /// swap scenes exactly once (on [`TransitionEvent::Swapped`]) or react to
    /// [`TransitionEvent::Finished`]; every other effect is presentation-only.
    pub fn step(&mut self, world: &mut MpWorld, dt: f32) -> TransitionEvent {
        self.step_scaled(world, dt, dt)
    }

    /// Step scaled.
    pub fn step_scaled(
        &mut self,
        world: &mut MpWorld,
        dt: f32,
        unscaled_dt: f32,
    ) -> TransitionEvent {
        if dt > 0. {
            self.step_world(world, dt);
        }
        self.transition.update(unscaled_dt)
    }

    fn step_world(&mut self, world: &mut MpWorld, dt: f32) {
        self.tweens.update(dt);
        self.tweens.apply_into(world, &mut self.tween_writes);
        for emitter in &mut self.emitters {
            let Some(origin) = entity_position(world, emitter.entity) else {
                continue;
            };
            if emitter.burst > 0 {
                let burst = emitter.burst;
                emitter.burst = 0;
                self.particles.emit(&emitter.spec, origin, burst);
            }
            if emitter.spec.rate > 0.0 {
                let step = emitter.spec.rate * dt.max(0.0);
                if step.is_finite() {
                    emitter.acc += step;
                    if !emitter.acc.is_finite() {
                        emitter.acc = 0.0;
                    }
                    let whole = emitter.acc.floor();
                    if whole >= 1.0 {
                        emitter.acc -= whole;
                        self.particles.emit(
                            &emitter.spec,
                            origin,
                            whole.min(f32::from(u16::MAX)) as u16,
                        );
                    }
                }
            }
        }
        self.particles.update(dt);
        self.flipbooks.update(dt);
    }

    /// Append particle, flipbook and transition-cover quads to `out`.
    pub fn emit_quads_into(
        &self,
        world: &MpWorld,
        atlases: &BTreeMap<String, AtlasAsset>,
        canvas: [f32; 2],
        out: &mut Vec<QuadInstance>,
    ) {
        self.particles.emit_into(out);
        self.flipbooks.emit_into(world, atlases, out);
        if self.transition.state() != TransitionState::Idle {
            let is_fade = self.transition.kind() == TransitionKind::Fade;
            let alpha = if is_fade {
                self.transition.alpha()
            } else {
                1.0
            };
            let amount = canvas[0].max(canvas[1]);
            let offset = self.transition.offset(canvas, amount);
            let center = [canvas[0] * 0.5 + offset[0], canvas[1] * 0.5 + offset[1]];
            let mut quad = QuadInstance::sdf(
                center,
                [canvas[0] * 0.5, canvas[1] * 0.5],
                0.0,
                0.0,
                [0.0, 0.0, 0.0, alpha],
                [0.0, 0.0, 0.0, alpha],
                0.0,
            );
            quad.flags[0] = QUAD_MODE_SDF;
            quad.params[2] = 500.0;
            quad.set_screen_space(true);
            out.push(quad);
        }
    }
}

fn entity_position(world: &MpWorld, id: StableId) -> Option<[f32; 2]> {
    let transform = crate::hierarchy::world_transform(world, id)?;
    Some([transform.x, transform.y])
}

fn spec_from_def(def: &EmitterDef) -> EmitterSpec {
    EmitterSpec {
        lifetime: def.lifetime,
        speed: def.speed,
        gravity: def.gravity,
        start_size: def.start_size,
        end_size: def.end_size,
        start_color: def.start_color,
        end_color: def.end_color,
        rate: def.rate,
        uv_rect: None,
        texture_slot: None,
    }
}

fn map_property(name: TweenPropertyName) -> TweenProperty {
    match name {
        TweenPropertyName::Position => TweenProperty::Position,
        TweenPropertyName::Scale => TweenProperty::Scale,
        TweenPropertyName::Rotation => TweenProperty::Rotation,
        TweenPropertyName::Color => TweenProperty::Color,
        TweenPropertyName::Alpha => TweenProperty::Alpha,
    }
}

fn map_easing(name: EasingName) -> Easing {
    match name {
        EasingName::Linear => Easing::Linear,
        EasingName::EaseInQuad => Easing::EaseInQuad,
        EasingName::EaseOutQuad => Easing::EaseOutQuad,
        EasingName::EaseInOutQuad => Easing::EaseInOutQuad,
        EasingName::EaseOutCubic => Easing::EaseOutCubic,
        EasingName::EaseOutBack => Easing::EaseOutBack,
    }
}

fn map_transition(name: TransitionKindName) -> TransitionKind {
    match name {
        TransitionKindName::Fade => TransitionKind::Fade,
        TransitionKindName::SlideLeft => TransitionKind::SlideLeft,
        TransitionKindName::SlideRight => TransitionKind::SlideRight,
        TransitionKindName::SlideUp => TransitionKind::SlideUp,
        TransitionKindName::SlideDown => TransitionKind::SlideDown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::{
        Canvas, Components, EasingName, EntityDef, ShapeKind, ShapeSdf, Transform, TweenDef,
        TweenPropertyName,
    };

    fn scene_with_tween() -> Scene {
        Scene {
            version: 1,
            name: "fx".into(),
            demo_motion: false,
            canvas: Canvas {
                width: 200,
                height: 200,
                background: [0.0; 4],
            },
            root_entities: vec![EntityDef {
                id: Some(1),
                name: Some("mover".into()),
                components: Components {
                    transform: Some(Transform {
                        x: 10.0,
                        y: 20.0,
                        ..Transform::default()
                    }),
                    ..Components::default()
                },
            }],
            ui: None,
            tweens: vec![TweenDef {
                entity: 1,
                property: TweenPropertyName::Position,
                from: [10.0, 20.0, 0.0, 0.0],
                to: [110.0, 20.0, 0.0, 0.0],
                seconds: 1.0,
                easing: EasingName::Linear,
            }],
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
        }
    }

    #[test]
    fn authored_tween_moves_entity_over_ticks() {
        let mut world = MpWorld::new();
        let entity = world.spawn_with_id(StableId(1)).unwrap();
        world
            .world_mut()
            .insert_one(
                entity,
                Transform {
                    x: 10.0,
                    y: 20.0,
                    ..Transform::default()
                },
            )
            .unwrap();
        let mut fx = FxState::from_scene(&scene_with_tween(), 42);
        fx.step(&mut world, 0.5);
        let transform = world.world().get::<&Transform>(entity).unwrap();
        assert_eq!((transform.x, transform.y), (60.0, 20.0));
    }

    #[test]
    fn empty_scene_fx_is_inert() {
        let mut scene = scene_with_tween();
        scene.tweens.clear();
        let mut fx = FxState::from_scene(&scene, 42);
        let mut world = MpWorld::new();
        fx.step(&mut world, 1.0);
        let mut out = Vec::new();
        fx.emit_quads_into(&world, &BTreeMap::new(), [200.0, 200.0], &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn authored_color_tween_ticks_the_shape_colour() {
        let mut scene = scene_with_tween();
        scene.tweens = vec![TweenDef {
            entity: 1,
            property: TweenPropertyName::Color,
            from: [1.0, 1.0, 1.0, 1.0],
            to: [0.0, 0.0, 1.0, 0.5],
            seconds: 1.0,
            easing: EasingName::Linear,
        }];
        let mut world = MpWorld::new();
        let entity = world.spawn_with_id(StableId(1)).unwrap();
        world
            .world_mut()
            .insert_one(entity, Transform::default())
            .unwrap();
        world
            .world_mut()
            .insert_one(
                entity,
                ShapeSdf {
                    z_layer: 0.0,
                    shape: ShapeKind::RoundedRect,
                    size: [10.0, 10.0],
                    corner_radius: 0.0,
                    fill: [1.0, 1.0, 1.0, 1.0],
                    border: [1.0, 1.0, 1.0, 1.0],
                    border_width: 0.0,
                    shadow_feather: 0.0,
                    shadow_offset: [0.0, 0.0],
                    shadow_strength: 0.0,
                    clip_rect: None,
                },
            )
            .unwrap();
        let mut fx = FxState::from_scene(&scene, 42);
        for _ in 0..30 {
            fx.step(&mut world, 1.0 / 60.0);
        }
        let mid = world.world().get::<&ShapeSdf>(entity).unwrap().fill;
        assert!(mid[2] > 0.4 && mid[3] < 0.9, "half-way colour was {mid:?}");
        for _ in 0..30 {
            fx.step(&mut world, 1.0 / 60.0);
        }
        let final_fill = world.world().get::<&ShapeSdf>(entity).unwrap().fill;
        for (axis, expected) in [0.0, 0.0, 1.0, 0.5].iter().enumerate() {
            assert!(
                (final_fill[axis] - expected).abs() < 1e-3,
                "the tween must land on the authored target, got {final_fill:?}"
            );
        }
    }
}

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mp_core::{Aabb3, Mat4, Quat};
use mp_render::{BufferDesc, BufferUsage, HeadlessRecorderBackend};
use mp_render_3d::{
    AnimationChannel3D, AnimationClip3D, Camera3D, ChannelPath3D, DrawItem3D, DrawList3D,
    Frustum3D, Interpolation3D, Joint3D, LodChain3D, MaterialId, MeshSlice3D, MorphTarget3D,
    ObjectUniform, Skeleton3D, SkeletonPose3D, SoftwareOccluder3D, Vertex3D, apply_morph_weights,
    eval_skin_matrices, frustum_intersects_aabb, sample_clip_into, select_lod,
};

thread_local! {
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: layouts and pointers are forwarded unchanged to System. The default
// alloc_zeroed and realloc both call alloc once with the full requested size.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = BYTES.try_with(|n| n.set(n.get().wrapping_add(layout.size())));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn warmed_phase3a_skin_morph_anim_cull_lod_allocate_nothing() {
    let skeleton = Skeleton3D {
        joints: vec![
            Joint3D {
                parent: -1,
                inverse_bind: Mat4::IDENTITY.to_cols_array_2d(),
                rest_translation: [0.0, 0.0, 0.0],
                rest_rotation: Quat::IDENTITY.to_array(),
                rest_scale: [1.0, 1.0, 1.0],
            },
            Joint3D {
                parent: 0,
                inverse_bind: Mat4::IDENTITY.to_cols_array_2d(),
                rest_translation: [0.0, 1.0, 0.0],
                rest_rotation: Quat::IDENTITY.to_array(),
                rest_scale: [1.0, 1.0, 1.0],
            },
        ],
    };
    let clip = AnimationClip3D {
        name: "idle".to_owned(),
        duration_secs: 1.0,
        channels: vec![
            AnimationChannel3D {
                target_index: 1,
                path: ChannelPath3D::Translation,
                interpolation: Interpolation3D::Linear,
                times: vec![0.0, 1.0],
                values: vec![0.0, 1.0, 0.0, 0.0, 2.0, 0.0],
            },
            AnimationChannel3D {
                target_index: 1,
                path: ChannelPath3D::Rotation,
                interpolation: Interpolation3D::Linear,
                times: vec![0.0, 1.0],
                values: vec![
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                ],
            },
            AnimationChannel3D {
                target_index: 0,
                path: ChannelPath3D::MorphWeights,
                interpolation: Interpolation3D::Linear,
                times: vec![0.0, 1.0],
                values: vec![0.0, 1.0],
            },
        ],
    };
    let mut pose = SkeletonPose3D::from_skeleton(&skeleton);
    let mut morph_weights = [0.0f32; 1];
    let base = vec![Vertex3D::new([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0]); 8];
    let targets = vec![MorphTarget3D {
        position_deltas: vec![[0.0, 1.0, 0.0]; 8],
        normal_deltas: vec![[0.1, 0.0, 0.0]; 8],
    }];
    let mut scratch = Vec::with_capacity(8);

    let mut backend = HeadlessRecorderBackend::new();
    let vb = mp_render::GpuBackend::create_buffer(
        &mut backend,
        &BufferDesc {
            label: "vb",
            size: 128,
            usage: BufferUsage::VERTEX,
        },
    )
    .unwrap();
    let ib = mp_render::GpuBackend::create_buffer(
        &mut backend,
        &BufferDesc {
            label: "ib",
            size: 64,
            usage: BufferUsage::INDEX,
        },
    )
    .unwrap();
    let lod0 = MeshSlice3D {
        vertex_buffer: vb,
        index_buffer: ib,
        vertex_count: 8,
        index_count: 36,
        mesh_id: 1,
    };
    let lod1 = MeshSlice3D {
        mesh_id: 2,
        index_count: 12,
        ..lod0
    };
    let chain = LodChain3D::from_slice(&[(lod0, 0.0), (lod1, 150.0)]);
    let camera = Camera3D::default();
    let vp = camera.view_projection(16.0 / 9.0);
    let mut occluder = SoftwareOccluder3D::new();
    let wall = Aabb3::new([-3.0, -3.0, 1.0], [3.0, 3.0, 2.0]);
    let box3 = Aabb3::new([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
    let obj = ObjectUniform::new(Mat4::IDENTITY.to_cols_array_2d(), [1.0; 4], 32.0, 0.5);
    let mut draw_list = DrawList3D::with_capacity(8, 0, 0);

    // Warm up every path.
    sample_clip_into(&clip, 0.25, true, &mut pose, &mut morph_weights);
    eval_skin_matrices(&skeleton, &mut pose);
    apply_morph_weights(&base, &targets, &morph_weights, &mut scratch);
    let frustum = Frustum3D::from_view_proj(vp);
    let _ = frustum_intersects_aabb(&frustum, &box3);
    occluder.clear();
    occluder.rasterize_aabb(vp, &wall);
    let _ = select_lod(&chain, &camera, [0.0, 0.0, 0.0], 1.0, 720.0);
    draw_list.clear();
    draw_list.push_culled(
        DrawItem3D {
            mesh: lod0,
            material: MaterialId(0),
            object: obj,
            cast_shadows: true,
            depth_override: None,
        },
        Some(box3),
        Some(chain),
    );
    let _ = draw_list.cull_and_select_lod(&camera, 16.0 / 9.0, Some(&occluder), 720.0);

    BYTES.with(|_| {});
    let before = BYTES.get();
    let mut sink = 0u64;
    for frame in 0..200u32 {
        let t = (frame % 60) as f32 / 60.0;
        sample_clip_into(&clip, t, true, &mut pose, &mut morph_weights);
        eval_skin_matrices(&skeleton, &mut pose);
        apply_morph_weights(&base, &targets, &morph_weights, &mut scratch);
        let f = Frustum3D::from_view_proj(vp);
        sink += frustum_intersects_aabb(&f, &box3) as u64;
        occluder.clear();
        occluder.rasterize_aabb(vp, &wall);
        if select_lod(&chain, &camera, [0.0, 0.0, 0.0], 1.0, 720.0).is_some() {
            sink += 1;
        }
        draw_list.clear();
        draw_list.push_culled(
            DrawItem3D {
                mesh: lod0,
                material: MaterialId(0),
                object: obj,
                cast_shadows: true,
                depth_override: None,
            },
            Some(box3),
            Some(chain),
        );
        let stats = draw_list.cull_and_select_lod(&camera, 16.0 / 9.0, Some(&occluder), 720.0);
        sink += stats.tested as u64;
    }
    assert!(sink > 0);
    assert_eq!(
        BYTES.get() - before,
        0,
        "Phase 3A skinning/morph/anim/culling/LOD hot loop must allocate 0 bytes"
    );
}

use mp_core::{Aabb3, Sphere3};
use mp_render::{BufferDesc, BufferUsage, HeadlessRecorderBackend};
use mp_render_3d::{
    Camera3D, DrawItem3D, DrawList3D, Frustum3D, LodChain3D, MaterialId, MeshSlice3D,
    ObjectUniform, SoftwareOccluder3D, frustum_intersects_aabb, frustum_intersects_sphere,
    select_lod,
};

fn dummy_slice(backend: &mut HeadlessRecorderBackend, id: u16, idx_count: u32) -> MeshSlice3D {
    let vb = mp_render::GpuBackend::create_buffer(
        backend,
        &BufferDesc {
            label: "vb",
            size: 128,
            usage: BufferUsage::VERTEX,
        },
    )
    .unwrap();
    let ib = mp_render::GpuBackend::create_buffer(
        backend,
        &BufferDesc {
            label: "ib",
            size: 64,
            usage: BufferUsage::INDEX,
        },
    )
    .unwrap();
    MeshSlice3D {
        vertex_buffer: vb,
        index_buffer: ib,
        vertex_count: 8,
        index_count: idx_count,
        mesh_id: id,
    }
}

#[test]
fn reverse_z_frustum_and_software_occluder_cull_deterministically() {
    let camera = Camera3D {
        eye: [0.0, 0.0, 5.0],
        target: [0.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        near: 0.1,
        far: 100.0,
        ..Camera3D::default()
    };
    let aspect = 16.0 / 9.0;
    let vp = camera.view_projection(aspect);
    let frustum = Frustum3D::from_view_proj(vp);

    let visible = Aabb3::new([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
    let behind = Aabb3::new([-0.5, -0.5, 10.0], [0.5, 0.5, 11.0]);
    let too_far = Aabb3::new([-0.5, -0.5, -150.0], [0.5, 0.5, -140.0]);
    assert!(frustum_intersects_aabb(&frustum, &visible));
    assert!(!frustum_intersects_aabb(&frustum, &behind));
    assert!(!frustum_intersects_aabb(&frustum, &too_far));
    assert!(frustum_intersects_sphere(
        &frustum,
        &Sphere3 {
            center: [0.0, 0.0, 0.0],
            radius: 0.5
        }
    ));

    let mut occluder = SoftwareOccluder3D::new();
    let big_wall = Aabb3::new([-4.0, -4.0, 1.0], [4.0, 4.0, 2.0]);
    let hidden_box = Aabb3::new([-0.4, -0.4, -5.0], [0.4, 0.4, -4.0]);
    let front_box = Aabb3::new([-0.4, -0.4, 3.0], [0.4, 0.4, 3.5]);
    occluder.rasterize_aabb(vp, &big_wall);
    assert!(occluder.is_occluded(vp, &hidden_box));
    assert!(!occluder.is_occluded(vp, &front_box));
}

#[test]
fn draw_list_cull_and_select_lod_switches_by_screen_coverage() {
    let mut backend = HeadlessRecorderBackend::new();
    let lod0 = dummy_slice(&mut backend, 1, 300);
    let lod1 = dummy_slice(&mut backend, 2, 60);
    let chain = LodChain3D::from_slice(&[(lod0, 0.0), (lod1, 150.0)]);
    let camera = Camera3D {
        eye: [0.0, 0.0, 5.0],
        target: [0.0, 0.0, 0.0],
        ..Camera3D::default()
    };

    assert_eq!(
        select_lod(&chain, &camera, [0.0, 0.0, 0.0], 1.0, 720.0),
        Some(lod0)
    );
    assert_eq!(
        select_lod(&chain, &camera, [0.0, 0.0, -40.0], 1.0, 720.0),
        Some(lod1)
    );

    let mut list = DrawList3D::with_capacity(4, 0, 0);
    let obj = ObjectUniform::new(
        mp_core::Mat4::IDENTITY.to_cols_array_2d(),
        [1.0; 4],
        32.0,
        0.5,
    );
    // 1 visible near (lod0), 1 visible far (lod1), 1 frustum culled
    list.push_culled(
        DrawItem3D {
            mesh: lod0,
            material: MaterialId(0),
            object: obj,
            cast_shadows: true,
            depth_override: None,
        },
        Some(Aabb3::new([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0])),
        Some(chain),
    );
    list.push_culled(
        DrawItem3D {
            mesh: lod0,
            material: MaterialId(0),
            object: obj,
            cast_shadows: true,
            depth_override: None,
        },
        Some(Aabb3::new([-1.0, -1.0, -41.0], [1.0, 1.0, -39.0])),
        Some(chain),
    );
    list.push_culled(
        DrawItem3D {
            mesh: lod0,
            material: MaterialId(0),
            object: obj,
            cast_shadows: true,
            depth_override: None,
        },
        Some(Aabb3::new([100.0, 100.0, 100.0], [101.0, 101.0, 101.0])),
        Some(chain),
    );

    let stats = list.cull_and_select_lod(&camera, 16.0 / 9.0, None, 720.0);
    assert_eq!(stats.tested, 3);
    assert_eq!(stats.frustum_culled, 1);
    assert_eq!(stats.kept, 2);
    assert_eq!(stats.lod_switched, 1);
    assert_eq!(list.items()[1].mesh, lod1);
}

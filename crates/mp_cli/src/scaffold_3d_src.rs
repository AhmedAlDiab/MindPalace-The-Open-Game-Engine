//! Generated `core/src/lib.rs` source template for `--template 3d`.

/// Render the 3D plugin source wired with sync native and async `wasm32` render-stage init.
pub(crate) fn core_lib_rs(ident: &str) -> String {
    format!(
        r#"//! 3D game logic and `RenderStage` shared by Android, desktop, web, and `mp snap`.

use mp_render::{{Color, GpuBackend, LoadOp, TextureFormat}};
use mp_render_3d::{{
    Camera3D, DepthOps3D, DirectionalLight, DrawItem3D, DrawList3D, MaterialId, ObjectUniform,
    Renderer3D, rotation_y,
}};
use mp_runtime::RenderStage;
use mp_runtime::prelude::*;
use mp_runtime::render::FrameContext;

#[derive(Default)]
pub struct {ident};

impl GamePlugin for {ident} {{
    fn register(&self, _app: &mut GameApp) {{}}

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    fn render_stage(
        &self,
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
    ) -> Option<Box<dyn RenderStage>> {{
        let mut renderer = Renderer3D::new(backend, format).ok()?;
        let material = renderer.default_material_id(backend).ok()?;
        Some(Box::new(Stage3d {{
            renderer,
            material,
            draw_list: DrawList3D::with_capacity(4, 0, 0),
            camera: Camera3D::default(),
            light: DirectionalLight::default(),
            angle: 0.0,
        }}))
    }}

    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    fn render_stage(
        &self,
        _backend: &mut dyn GpuBackend,
        _format: TextureFormat,
    ) -> Option<Box<dyn RenderStage>> {{
        None
    }}

    fn render_stage_async<'a>(
        &'a self,
        mut backend: mp_render::AsyncBackend<'a>,
        format: TextureFormat,
    ) -> mp_runtime::RenderStageFuture<'a> {{
        Box::pin(async move {{
            let mut renderer = Renderer3D::new_async(&mut backend, format).await.ok()?;
            let material = renderer.default_material_id(&mut backend).ok()?;
            Some(Box::new(Stage3d {{
                renderer,
                material,
                draw_list: DrawList3D::with_capacity(4, 0, 0),
                camera: Camera3D::default(),
                light: DirectionalLight::default(),
                angle: 0.0,
            }}) as Box<dyn RenderStage>)
        }})
    }}
}}

#[allow(dead_code)]
struct Stage3d {{
    renderer: Renderer3D,
    material: MaterialId,
    draw_list: DrawList3D,
    camera: Camera3D,
    light: DirectionalLight,
    angle: f32,
}}

impl RenderStage for Stage3d {{
    fn name(&self) -> &'static str {{
        "stage_3d"
    }}

    fn clears_color(&self) -> bool {{
        true
    }}

    fn prepare(&mut self, app: &GameApp, _width: u32, _height: u32) {{
        self.angle = app.tick() as f32 * 0.04;
        self.draw_list.clear();
        let model = rotation_y(self.angle);
        let mesh = self.renderer.mesh().slice();
        self.draw_list.push(DrawItem3D {{
            mesh,
            material: self.material,
            object: ObjectUniform::new(model, [0.35, 0.72, 0.96, 1.0], 32.0, 0.5),
            cast_shadows: true,
            depth_override: None,
        }});
    }}

    fn draw(&mut self, frame: &mut FrameContext<'_>) {{
        self.renderer.begin_frame();
        self.renderer.draw_list(
            frame.backend,
            frame.cmd,
            frame.target,
            frame.width,
            frame.height,
            &self.camera,
            &self.light,
            &mut self.draw_list,
            LoadOp::Clear(Color::rgb(0.08, 0.10, 0.16)),
            DepthOps3D::CLEAR_DISCARD,
        );
    }}
}}
"#
    )
}

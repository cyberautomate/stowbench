//! Draws the open model with the graphics card.

use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu::{self, util::DeviceExt};
use glam::Mat4;
use stowbench_engine::{Bounds, Model};

/// Bits of depth. The window and the drawing setup must agree on this.
pub const DEPTH_BITS: u8 = 32;
/// Smooths jagged edges by taking this many samples for each dot on screen.
pub const SAMPLES: u16 = 4;

const FRONT: [f32; 4] = [0.36, 0.62, 0.90, 1.0];
const BACK: [f32; 4] = [0.85, 0.38, 0.30, 1.0];

/// A model's surface in the form the graphics card needs, centered on zero.
pub struct ViewMesh {
    points: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
}

impl ViewMesh {
    pub fn new(model: &Model, bounds: Bounds) -> Self {
        // Far from zero, small numbers lose detail and the picture shakes.
        let center = bounds.center();
        let mut points = Vec::new();
        let mut triangles = Vec::with_capacity(model.triangle_count());
        for part in &model.parts {
            let first = points.len() as u32;
            points.extend(
                part.mesh
                    .points()
                    .iter()
                    .map(|p| [p[0] - center[0], p[1] - center[1], p[2] - center[2]]),
            );
            triangles.extend(part.mesh.triangles().iter().map(|t| t.map(|i| i + first)));
        }
        Self { points, triangles }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniform {
    to_camera: Mat4,
    to_screen: Mat4,
    front: [f32; 4],
    back: [f32; 4],
}

/// What stays on the graphics card between frames.
struct Renderer {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    uploaded: Option<Uploaded>,
}

struct Uploaded {
    source: Arc<ViewMesh>,
    points: wgpu::Buffer,
    /// Very large models need more than one buffer.
    triangles: Vec<(wgpu::Buffer, u32)>,
}

/// Sets up drawing. Call once, when the window is created.
pub fn install(state: &egui_wgpu::RenderState) {
    let device = &state.device;
    let shader = device.create_shader_module(wgpu::include_wgsl!("viewport.wgsl"));
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("view"),
        size: size_of::<ViewUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("view"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("view"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("model"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("model"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<[f32; 3]>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3],
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: egui_wgpu::depth_format_from_bits(DEPTH_BITS, 0).map(|format| {
            wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }
        }),
        multisample: wgpu::MultisampleState {
            count: SAMPLES.into(),
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(state.target_format.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    state.renderer.write().callback_resources.insert(Renderer {
        pipeline,
        uniform,
        bind_group,
        uploaded: None,
    });
}

/// One picture of the model, to be drawn inside `rect`.
pub fn picture(
    rect: egui::Rect,
    mesh: Arc<ViewMesh>,
    to_camera: Mat4,
    to_screen: Mat4,
) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(
        rect,
        Picture {
            mesh,
            uniform: ViewUniform {
                to_camera,
                to_screen,
                front: FRONT,
                back: BACK,
            },
        },
    )
}

struct Picture {
    mesh: Arc<ViewMesh>,
    uniform: ViewUniform,
}

impl CallbackTrait for Picture {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = resources.get_mut::<Renderer>() {
            queue.write_buffer(&renderer.uniform, 0, bytemuck::bytes_of(&self.uniform));
            let is_uploaded = renderer
                .uploaded
                .as_ref()
                .is_some_and(|uploaded| Arc::ptr_eq(&uploaded.source, &self.mesh));
            if !is_uploaded {
                // Free the old model first, so both are never held at once.
                renderer.uploaded = None;
                renderer.uploaded = Some(Uploaded::new(device, &self.mesh));
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(renderer) = resources.get::<Renderer>() else {
            return;
        };
        let Some(uploaded) = &renderer.uploaded else {
            return;
        };
        pass.set_pipeline(&renderer.pipeline);
        pass.set_bind_group(0, &renderer.bind_group, &[]);
        pass.set_vertex_buffer(0, uploaded.points.slice(..));
        for (triangles, corners) in &uploaded.triangles {
            pass.set_index_buffer(triangles.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*corners, 0, 0..1);
        }
    }
}

impl Uploaded {
    fn new(device: &wgpu::Device, mesh: &Arc<ViewMesh>) -> Self {
        let buffer = |label, contents, usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let largest = device.limits().max_buffer_size as usize / size_of::<[u32; 3]>();
        Self {
            source: Arc::clone(mesh),
            points: buffer(
                "points",
                bytemuck::cast_slice(&mesh.points),
                wgpu::BufferUsages::VERTEX,
            ),
            triangles: mesh
                .triangles
                .chunks(largest)
                .map(|chunk| {
                    let corners = (chunk.len() * 3) as u32;
                    let bytes = bytemuck::cast_slice(chunk);
                    (
                        buffer("triangles", bytes, wgpu::BufferUsages::INDEX),
                        corners,
                    )
                })
                .collect(),
        }
    }
}

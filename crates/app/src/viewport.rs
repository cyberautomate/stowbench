//! Draws the open model with the graphics card.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu::{self, util::DeviceExt};
use glam::{Mat4, Vec3, Vec4};
use stowbench_engine::{Bounds, Mesh, Model};

/// Bits of depth. The window and the drawing setup must agree on this.
pub const DEPTH_BITS: u8 = 32;
/// Smooths jagged edges by taking this many samples for each dot on screen.
pub const SAMPLES: u16 = 4;

const FRONT: [f32; 4] = [0.36, 0.62, 0.90, 1.0];
const BACK: [f32; 4] = [0.85, 0.38, 0.30, 1.0];

/// A model in the form the graphics card needs, centered on zero.
pub struct ViewModel {
    /// Each mesh once, however many parts use it.
    meshes: Vec<ViewMesh>,
    parts: Vec<ViewPart>,
}

struct ViewMesh {
    /// Centered on zero. Far from it, small numbers lose detail and the
    /// picture shakes.
    points: Vec<[f32; 3]>,
    source: Arc<Mesh>,
}

struct ViewPart {
    mesh: usize,
    to_model: Mat4,
    is_mirrored: bool,
}

impl ViewModel {
    pub fn new(model: &Model, bounds: Bounds) -> Self {
        let model_center = bounds.center().map(f64::from);
        let mut meshes: Vec<ViewMesh> = Vec::new();
        let mut known: HashMap<*const Mesh, (usize, [f32; 3])> = HashMap::new();
        let mut parts = Vec::with_capacity(model.parts.len());
        for part in &model.parts {
            let (mesh, center) = *known.entry(Arc::as_ptr(&part.mesh)).or_insert_with(|| {
                let center = part
                    .mesh
                    .bounds()
                    .map_or([0.0; 3], |bounds| bounds.center());
                let points = part.mesh.points().iter();
                meshes.push(ViewMesh {
                    points: points
                        .map(|p| [p[0] - center[0], p[1] - center[1], p[2] - center[2]])
                        .collect(),
                    source: Arc::clone(&part.mesh),
                });
                (meshes.len() - 1, center)
            });
            let rows = part.placement.0;
            let place = |row: usize| {
                let [x, y, z, distance] = rows[row];
                let [cx, cy, cz] = center.map(f64::from);
                // Add up in full detail before shortening the result.
                (x * cx + y * cy + z * cz + distance - model_center[row]) as f32
            };
            let column = |at: usize| Vec3::from_array(rows.map(|row| row[at] as f32)).extend(0.0);
            parts.push(ViewPart {
                mesh,
                to_model: Mat4::from_cols(
                    column(0),
                    column(1),
                    column(2),
                    Vec4::new(place(0), place(1), place(2), 1.0),
                ),
                is_mirrored: part.placement.is_mirrored(),
            });
        }
        Self { meshes, parts }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PartUniform {
    to_camera: Mat4,
    to_screen: Mat4,
    front: [f32; 4],
    back: [f32; 4],
}

/// What stays on the graphics card between frames.
struct Renderer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// The distance between one part's uniform and the next.
    stride: usize,
    uploaded: Option<Uploaded>,
}

struct Uploaded {
    source: Arc<ViewModel>,
    meshes: Vec<UploadedMesh>,
    /// One uniform for each part, in order.
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

struct UploadedMesh {
    points: wgpu::Buffer,
    /// Very large meshes need more than one buffer.
    triangles: Vec<(wgpu::Buffer, u32)>,
}

/// Sets up drawing. Call once, when the window is created.
pub fn install(state: &egui_wgpu::RenderState) {
    let device = &state.device;
    let shader = device.create_shader_module(wgpu::include_wgsl!("viewport.wgsl"));
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("view"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: NonZeroU64::new(size_of::<PartUniform>() as u64),
            },
            count: None,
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
    let alignment = device.limits().min_uniform_buffer_offset_alignment as usize;
    let stride = size_of::<PartUniform>().next_multiple_of(alignment);
    state.renderer.write().callback_resources.insert(Renderer {
        pipeline,
        layout,
        stride,
        uploaded: None,
    });
}

/// One picture of the model, to be drawn inside `rect`. `visible` says which
/// parts to draw.
pub fn picture(
    rect: egui::Rect,
    model: Arc<ViewModel>,
    visible: &[bool],
    to_camera: Mat4,
    to_screen: Mat4,
) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(
        rect,
        Picture {
            model,
            visible: visible.to_vec(),
            to_camera,
            to_screen,
        },
    )
}

struct Picture {
    model: Arc<ViewModel>,
    visible: Vec<bool>,
    to_camera: Mat4,
    to_screen: Mat4,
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
        let Some(renderer) = resources.get_mut::<Renderer>() else {
            return Vec::new();
        };
        let is_uploaded = renderer
            .uploaded
            .as_ref()
            .is_some_and(|uploaded| Arc::ptr_eq(&uploaded.source, &self.model));
        if !is_uploaded {
            // Free the old model first, so both are never held at once.
            renderer.uploaded = None;
            renderer.uploaded = Some(Uploaded::new(
                device,
                &renderer.layout,
                renderer.stride,
                &self.model,
            ));
        }
        if let Some(uploaded) = &renderer.uploaded {
            let mut bytes = vec![0; renderer.stride * self.model.parts.len()];
            for (part, place) in self
                .model
                .parts
                .iter()
                .zip(bytes.chunks_exact_mut(renderer.stride))
            {
                // A mirror image turns every triangle inside out.
                let (front, back) = if part.is_mirrored {
                    (BACK, FRONT)
                } else {
                    (FRONT, BACK)
                };
                let uniform = PartUniform {
                    to_camera: self.to_camera * part.to_model,
                    to_screen: self.to_screen,
                    front,
                    back,
                };
                place[..size_of::<PartUniform>()].copy_from_slice(bytemuck::bytes_of(&uniform));
            }
            queue.write_buffer(&uploaded.uniforms, 0, &bytes);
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
        for (index, part) in self.model.parts.iter().enumerate() {
            if self.visible.get(index) != Some(&true) {
                continue;
            }
            let offset = (index * renderer.stride) as u32;
            pass.set_bind_group(0, &uploaded.bind_group, &[offset]);
            let mesh = &uploaded.meshes[part.mesh];
            pass.set_vertex_buffer(0, mesh.points.slice(..));
            for (triangles, corners) in &mesh.triangles {
                pass.set_index_buffer(triangles.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*corners, 0, 0..1);
            }
        }
    }
}

impl Uploaded {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        stride: usize,
        model: &Arc<ViewModel>,
    ) -> Self {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("parts"),
            size: (stride * model.parts.len()) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("part"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniforms,
                    offset: 0,
                    size: NonZeroU64::new(size_of::<PartUniform>() as u64),
                }),
            }],
        });
        Self {
            source: Arc::clone(model),
            meshes: model
                .meshes
                .iter()
                .map(|mesh| UploadedMesh::new(device, mesh))
                .collect(),
            uniforms,
            bind_group,
        }
    }
}

impl UploadedMesh {
    fn new(device: &wgpu::Device, mesh: &ViewMesh) -> Self {
        let buffer = |label, contents, usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let largest = device.limits().max_buffer_size as usize / size_of::<[u32; 3]>();
        Self {
            points: buffer(
                "points",
                bytemuck::cast_slice(&mesh.points),
                wgpu::BufferUsages::VERTEX,
            ),
            triangles: mesh
                .source
                .triangles()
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

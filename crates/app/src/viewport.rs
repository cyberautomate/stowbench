//! Draws the open model with the graphics card.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU64;
use std::sync::{Arc, OnceLock};

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu::{self, util::DeviceExt};
use glam::{Mat4, Vec3, Vec4};
use stowbench_engine::{Bounds, FilamentNumber, Mesh, Model, Paint, Part};

/// Bits of depth. The window and the drawing setup must agree on this.
pub const DEPTH_BITS: u8 = 32;
/// Smooths jagged edges by taking this many samples for each dot on screen.
pub const SAMPLES: u16 = 4;

/// The color of a model that has no colors of its own.
const PLAIN: [f32; 4] = [0.36, 0.62, 0.90, 1.0];

/// The longest list the graphics card takes, in bytes. Known once the window
/// is there.
static LONGEST_LIST: OnceLock<u64> = OnceLock::new();

/// A model in the form the graphics card needs, centered on zero.
pub struct ViewModel {
    /// Each mesh once, however many parts use it.
    meshes: Vec<Arc<ViewMesh>>,
    parts: Vec<ViewPart>,
    /// The plain color, and then every filament in order.
    colors: Vec<[f32; 4]>,
}

/// A spot on one part that is made to stand out.
pub struct Mark {
    pub part: usize,
    /// Drawn as a surface. Each is three points of the part's mesh.
    pub triangles: Vec<[u32; 3]>,
    /// Drawn over the picture. The ends are positions in the part's mesh.
    pub lines: Vec<[[f32; 3]; 2]>,
    pub middle: [f32; 3],
}

struct ViewMesh {
    /// What this was made from.
    source: (Arc<Mesh>, Option<Arc<Paint>>),
    /// The point of the source that is at zero here.
    center: [f32; 3],
    /// Centered on zero. Far from it, small numbers lose detail and the
    /// picture shakes.
    points: Vec<[f32; 3]>,
    triangles: ViewTriangles,
}

enum ViewTriangles {
    /// Nothing is painted, so the list in the source will do.
    Unpainted,
    /// Grouped by the filament on them. `None` means the part's own.
    Painted(Vec<(Option<FilamentNumber>, Vec<[u32; 3]>)>),
}

struct ViewPart {
    mesh: usize,
    to_model: Mat4,
    is_mirrored: bool,
    filament: Option<FilamentNumber>,
}

/// Tells meshes apart without looking at every point.
fn shape_of(mesh: &Arc<Mesh>, paint: Option<&Arc<Paint>>) -> (*const Mesh, Option<*const Paint>) {
    (Arc::as_ptr(mesh), paint.map(Arc::as_ptr))
}

/// The place of a filament in [`ViewModel::colors`].
fn color_index(filament: Option<FilamentNumber>) -> usize {
    filament.map_or(0, |number| number.get().into())
}

impl ViewModel {
    /// Uses the meshes of `old` again where they have not changed.
    pub fn new(model: &Model, bounds: Bounds, old: Option<&Self>) -> Self {
        let model_center = bounds.center().map(f64::from);
        let mut meshes: Vec<Arc<ViewMesh>> = Vec::new();
        let mut known: HashMap<_, usize> = HashMap::new();
        // The old meshes hold on to their sources, so an address can't mean
        // something else by now.
        let old_meshes: HashMap<_, _> = old
            .into_iter()
            .flat_map(|old| &old.meshes)
            .map(|mesh| (shape_of(&mesh.source.0, mesh.source.1.as_ref()), mesh))
            .collect();
        let mut parts = Vec::with_capacity(model.parts.len());
        for part in &model.parts {
            let shape = shape_of(&part.mesh, part.paint.as_ref());
            let mesh = *known.entry(shape).or_insert_with(|| {
                let old = old_meshes.get(&shape).map(|&mesh| Arc::clone(mesh));
                meshes.push(old.unwrap_or_else(|| Arc::new(ViewMesh::new(part))));
                meshes.len() - 1
            });
            let center = meshes[mesh].center;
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
                filament: part.filament,
            });
        }
        let filaments = model.palette.iter().map(|filament| {
            let [red, green, blue] = filament.color.map(|value| f32::from(value) / 255.0);
            [red, green, blue, 1.0]
        });
        Self {
            meshes,
            parts,
            colors: std::iter::once(PLAIN).chain(filaments).collect(),
        }
    }
}

impl ViewMesh {
    fn new(part: &Part) -> Self {
        let center = part
            .mesh
            .bounds()
            .map_or([0.0; 3], |bounds| bounds.center());
        let points = part.mesh.points().iter();
        let mut mesh = Self {
            source: (Arc::clone(&part.mesh), part.paint.clone()),
            center,
            points: points
                .map(|p| [p[0] - center[0], p[1] - center[1], p[2] - center[2]])
                .collect(),
            triangles: ViewTriangles::Unpainted,
        };
        if let Some(paint) = &part.paint {
            mesh.group_by_filament(&part.mesh, paint);
        }
        mesh
    }

    /// Puts triangles with the same filament together, so that each group can
    /// be drawn in one go. Pieces of divided triangles get points of their own.
    fn group_by_filament(&mut self, mesh: &Mesh, paint: &Paint) {
        let mut groups: BTreeMap<Option<FilamentNumber>, Vec<[u32; 3]>> = BTreeMap::new();
        for (index, (&triangle, &filament)) in
            mesh.triangles().iter().zip(paint.whole()).enumerate()
        {
            if !paint.is_divided(index) {
                groups.entry(filament).or_default().push(triangle);
                continue;
            }
            let corners = triangle.map(|point| self.points[point as usize]);
            paint.pieces(index, corners, |corners, filament| {
                let first = self.points.len() as u32;
                self.points.extend(corners);
                let piece = [first, first + 1, first + 2];
                groups.entry(filament).or_default().push(piece);
            });
        }
        self.triangles = ViewTriangles::Painted(groups.into_iter().collect());
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PartUniform {
    to_camera: Mat4,
    to_screen: Mat4,
    /// 1 if the part is a mirror image, or 0.
    is_mirrored: u32,
    unused: [u32; 3],
}

/// What stays on the graphics card between frames.
struct Renderer {
    pipeline: wgpu::RenderPipeline,
    /// For the part of a mark that is behind something, and the rest of it.
    mark_pipelines: [wgpu::RenderPipeline; 2],
    layout: wgpu::BindGroupLayout,
    /// Every uniform must start at a multiple of this.
    alignment: usize,
    uploaded: Option<Uploaded>,
    mark: Option<UploadedMark>,
}

struct UploadedMark {
    source: Arc<Mark>,
    triangles: Vec<(wgpu::Buffer, u32)>,
}

struct Uploaded {
    source: Arc<ViewModel>,
    meshes: Vec<Arc<UploadedMesh>>,
    /// One for each part, in order.
    parts: Uniforms<PartUniform>,
    /// One for each color, in order.
    colors: Uniforms<[f32; 4]>,
}

struct UploadedMesh {
    points: wgpu::Buffer,
    /// Grouped by filament. Very large groups need more than one buffer.
    triangles: Vec<(Option<FilamentNumber>, wgpu::Buffer, u32)>,
}

/// Many small values of one kind in one buffer.
struct Uniforms<T> {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// The distance from the start of one value to the next.
    stride: usize,
    kind: std::marker::PhantomData<T>,
}

/// The usual choices for drawing, but with room for the largest model that the
/// graphics card can take. The usual limit is far lower than most have.
///
/// Pictures normally wait for the screen, which can't show more than about 60
/// a second. A speed test must not wait.
pub fn graphics_options(is_speed_test: bool) -> egui_wgpu::WgpuConfiguration {
    let mut options = egui_wgpu::WgpuConfiguration::default();
    if is_speed_test {
        options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup {
        let usual = Arc::clone(&setup.device_descriptor);
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut device = usual(adapter);
            device.required_limits.max_buffer_size = adapter.limits().max_buffer_size;
            device
        });
    }
    options
}

/// False if the graphics card has no room for the points of a mesh. Triangles
/// don't matter, because they can be divided over several lists.
pub fn can_show(model: &ViewModel) -> bool {
    let longest = LONGEST_LIST.get().copied().unwrap_or(u64::MAX);
    let mut meshes = model.meshes.iter();
    meshes.all(|mesh| size_of_val(mesh.points.as_slice()) as u64 <= longest)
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
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("model"),
        bind_group_layouts: &[Some(&layout), Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = |fragment, compare, is_mark: bool| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
                    depth_write_enabled: Some(!is_mark),
                    depth_compare: Some(compare),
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
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: state.target_format,
                    blend: is_mark.then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let _ = LONGEST_LIST.set(device.limits().max_buffer_size);
    let alignment = device.limits().min_uniform_buffer_offset_alignment as usize;
    state.renderer.write().callback_resources.insert(Renderer {
        pipeline: pipeline("fragment", wgpu::CompareFunction::Less, false),
        mark_pipelines: [
            pipeline("mark_behind", wgpu::CompareFunction::Greater, true),
            pipeline("mark", wgpu::CompareFunction::LessEqual, true),
        ],
        layout,
        alignment,
        uploaded: None,
        mark: None,
    });
}

/// One picture of the model, to be drawn inside `rect`. `visible` says which
/// parts to draw.
pub fn picture(
    rect: egui::Rect,
    model: Arc<ViewModel>,
    visible: &[bool],
    mark: Option<&Arc<Mark>>,
    to_camera: Mat4,
    to_screen: Mat4,
) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(
        rect,
        Picture {
            model,
            visible: visible.to_vec(),
            mark: mark.cloned(),
            to_camera,
            to_screen,
        },
    )
}

struct Picture {
    model: Arc<ViewModel>,
    visible: Vec<bool>,
    mark: Option<Arc<Mark>>,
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
            // Free what is no longer needed first, so that an old and a new
            // model are never both held.
            let old = renderer.uploaded.take();
            let kept = old.map_or_else(Vec::new, |old| old.meshes_for(&self.model));
            renderer.uploaded = Some(Uploaded::new(
                device,
                &renderer.layout,
                renderer.alignment,
                &self.model,
                kept,
                queue,
            ));
        }
        let known = renderer.mark.take();
        renderer.mark = self.mark.as_ref().map(|mark| {
            known
                .filter(|known| Arc::ptr_eq(&known.source, mark))
                .unwrap_or_else(|| UploadedMark {
                    source: Arc::clone(mark),
                    triangles: upload_triangles(device, &mark.triangles),
                })
        });
        if let Some(uploaded) = &renderer.uploaded {
            let parts = self.model.parts.iter().map(|part| PartUniform {
                to_camera: self.to_camera * part.to_model,
                to_screen: self.to_screen,
                is_mirrored: part.is_mirrored.into(),
                unused: [0; 3],
            });
            uploaded.parts.write(queue, parts);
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
            uploaded.parts.select(pass, 0, index);
            let mesh = &uploaded.meshes[part.mesh];
            pass.set_vertex_buffer(0, mesh.points.slice(..));
            for (filament, triangles, corners) in &mesh.triangles {
                let color = color_index(filament.or(part.filament));
                uploaded.colors.select(pass, 1, color);
                pass.set_index_buffer(triangles.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*corners, 0, 0..1);
            }
        }
        let Some(mark) = &renderer.mark else {
            return;
        };
        let index = mark.source.part;
        let Some(part) = self.model.parts.get(index) else {
            return;
        };
        if self.visible.get(index) != Some(&true) {
            return;
        }
        let points = &uploaded.meshes[part.mesh].points;
        for pipeline in &renderer.mark_pipelines {
            pass.set_pipeline(pipeline);
            uploaded.parts.select(pass, 0, index);
            uploaded.colors.select(pass, 1, 0);
            pass.set_vertex_buffer(0, points.slice(..));
            for (triangles, corners) in &mark.triangles {
                pass.set_index_buffer(triangles.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*corners, 0, 0..1);
            }
        }
    }
}

impl<T: bytemuck::Pod> Uniforms<T> {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        alignment: usize,
        count: usize,
    ) -> Self {
        let stride = size_of::<T>().next_multiple_of(alignment);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: (stride * count) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("uniforms"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: NonZeroU64::new(size_of::<T>() as u64),
                }),
            }],
        });
        Self {
            buffer,
            bind_group,
            stride,
            kind: std::marker::PhantomData,
        }
    }

    fn write(&self, queue: &wgpu::Queue, values: impl ExactSizeIterator<Item = T>) {
        let mut bytes = vec![0; self.stride * values.len()];
        for (value, place) in values.zip(bytes.chunks_exact_mut(self.stride)) {
            place[..size_of::<T>()].copy_from_slice(bytemuck::bytes_of(&value));
        }
        queue.write_buffer(&self.buffer, 0, &bytes);
    }

    /// Makes the shader use one of the values.
    fn select(&self, pass: &mut wgpu::RenderPass<'static>, group: u32, index: usize) {
        pass.set_bind_group(group, &self.bind_group, &[(index * self.stride) as u32]);
    }
}

impl Uploaded {
    /// For each mesh of a new model, the one that is on the graphics card
    /// already.
    fn meshes_for(self, model: &ViewModel) -> Vec<Option<Arc<UploadedMesh>>> {
        let known: HashMap<_, _> = self
            .source
            .meshes
            .iter()
            .map(Arc::as_ptr)
            .zip(&self.meshes)
            .collect();
        let meshes = model.meshes.iter();
        meshes
            .map(|mesh| known.get(&Arc::as_ptr(mesh)).map(|&mesh| Arc::clone(mesh)))
            .collect()
    }

    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        alignment: usize,
        model: &Arc<ViewModel>,
        kept: Vec<Option<Arc<UploadedMesh>>>,
        queue: &wgpu::Queue,
    ) -> Self {
        let colors = Uniforms::new(device, layout, alignment, model.colors.len());
        colors.write(queue, model.colors.iter().copied());
        Self {
            source: Arc::clone(model),
            meshes: model
                .meshes
                .iter()
                .zip(kept.into_iter().chain(std::iter::repeat(None)))
                .map(|(mesh, kept)| {
                    kept.unwrap_or_else(|| Arc::new(UploadedMesh::new(device, mesh)))
                })
                .collect(),
            parts: Uniforms::new(device, layout, alignment, model.parts.len()),
            colors,
        }
    }
}

impl UploadedMesh {
    fn new(device: &wgpu::Device, mesh: &ViewMesh) -> Self {
        let groups: Vec<(_, &[[u32; 3]])> = match &mesh.triangles {
            ViewTriangles::Unpainted => vec![(None, mesh.source.0.triangles())],
            ViewTriangles::Painted(groups) => groups
                .iter()
                .map(|(filament, triangles)| (*filament, triangles.as_slice()))
                .collect(),
        };
        Self {
            points: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("points"),
                contents: bytemuck::cast_slice(&mesh.points),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            triangles: groups
                .into_iter()
                .flat_map(|(filament, triangles)| {
                    upload_triangles(device, triangles)
                        .into_iter()
                        .map(move |(buffer, corners)| (filament, buffer, corners))
                })
                .collect(),
        }
    }
}

/// Returns each buffer with the number of corners in it. Very long lists need
/// more than one.
fn upload_triangles(device: &wgpu::Device, triangles: &[[u32; 3]]) -> Vec<(wgpu::Buffer, u32)> {
    let largest = device.limits().max_buffer_size as usize / size_of::<[u32; 3]>();
    triangles
        .chunks(largest)
        .map(|chunk| {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("triangles"),
                contents: bytemuck::cast_slice(chunk),
                usage: wgpu::BufferUsages::INDEX,
            });
            (buffer, (chunk.len() * 3) as u32)
        })
        .collect()
}

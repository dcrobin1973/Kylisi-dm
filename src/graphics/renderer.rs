//! A small wgpu 2D renderer: filled rectangles and atlas-sampled text.

use crate::graphics::scene::{Align, Scene};
use crate::graphics::text::{TextEngine, ATLAS_SIZE};
use crate::ui::{Color, Rect};
use thiserror::Error;

/// `wl_shm`'s `Argb8888` lays pixels out as B, G, R, A in memory, which is
/// exactly what this format produces.
pub const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

#[derive(Error, Debug)]
pub enum RenderError {
    #[error("no suitable GPU adapter")]
    NoAdapter,
    #[error("failed to request device: {0}")]
    DeviceError(#[from] wgpu::RequestDeviceError),
    #[error("failed to create surface: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("surface error: {0}")]
    SurfaceLost(#[from] wgpu::SurfaceError),
    #[error("failed to load font: {0}")]
    Font(String),
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    atlas_texture: wgpu::Texture,
    vertices: wgpu::Buffer,
    vertex_capacity: u64,
    indices: wgpu::Buffer,
    index_capacity: u64,
    text: TextEngine,
    /// Reused offscreen target and readback buffer, keyed by size. Reallocating
    /// these every frame was the bulk of the greeter's CPU use.
    target: Option<Target>,
}

struct Target {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    padded_row_bytes: u32,
}

impl Renderer {
    /// Renderer without a surface, used for `--screenshot` and tests.
    pub fn headless(font_data: &[u8]) -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or(RenderError::NoAdapter)?;

        let (device, queue) =
            pollster::block_on(adapter.request_device(&device_descriptor(), None))?;

        Self::from_parts(device, queue, font_data)
    }

    fn from_parts(
        device: wgpu::Device,
        queue: wgpu::Queue,
        font_data: &[u8],
    ) -> Result<Self, RenderError> {
        let text = TextEngine::new(font_data).map_err(RenderError::Font)?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kylisi-dm quad shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("quad.wgsl").into()),
        });

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
            ],
        });

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Atlas texture + view + sampler.
        let atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quad bind group"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quad pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quad pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: TARGET_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let vertex_capacity = 4096u64;
        let vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vertices"),
            size: vertex_capacity * std::mem::size_of::<Vertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let index_capacity = 8192u64;
        let indices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("indices"),
            size: index_capacity * std::mem::size_of::<u32>() as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut renderer = Self {
            device,
            queue,
            pipeline,
            globals,
            bind_group,
            atlas_texture,
            vertices,
            vertex_capacity,
            indices,
            index_capacity,
            text,
            target: None,
        };

        // The atlas starts mostly empty and is refreshed as glyphs are packed.
        renderer.upload_atlas();

        Ok(renderer)
    }

    fn upload_atlas(&mut self) {
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            self.text.atlas(),
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_SIZE),
                rows_per_image: Some(ATLAS_SIZE),
            },
            wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Draw one frame to a texture view. Shared by the on-screen and offscreen paths.
    fn draw(&mut self, view: &wgpu::TextureView, width: u32, height: u32, scene: &Scene) {
        let (vertices, indices) = self.build_geometry(scene);

        // build_geometry rasterises any glyph it needs, so the GPU copy of the
        // atlas may be stale at this point.
        if self.text.take_dirty() {
            self.upload_atlas();
        }

        self.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::cast_slice(&[width as f32, height as f32, 0.0, 0.0]),
        );

        if !vertices.is_empty() {
            self.upload_geometry(&vertices, &indices);
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("greeter pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if !vertices.is_empty() {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_vertex_buffer(0, self.vertices.slice(..));
                pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
    }

    fn upload_geometry(&mut self, vertices: &[Vertex], indices: &[u32]) {
        let needed_vertices = vertices.len() as u64;
        if needed_vertices > self.vertex_capacity {
            self.vertex_capacity = needed_vertices.next_power_of_two();
            self.vertices = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vertices"),
                size: self.vertex_capacity * std::mem::size_of::<Vertex>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }

        let needed_indices = indices.len() as u64;
        if needed_indices > self.index_capacity {
            self.index_capacity = needed_indices.next_power_of_two();
            self.indices = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("indices"),
                size: self.index_capacity * std::mem::size_of::<u32>() as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }

        self.queue
            .write_buffer(&self.vertices, 0, bytemuck::cast_slice(vertices));
        self.queue
            .write_buffer(&self.indices, 0, bytemuck::cast_slice(indices));
    }

    fn build_geometry(&mut self, scene: &Scene) -> (Vec<Vertex>, Vec<u32>) {
        let mut vertices = Vec::with_capacity(scene.quads.len() * 4 + scene.labels.len() * 32);
        let mut indices = Vec::with_capacity(scene.quads.len() * 6 + scene.labels.len() * 48);

        let white = self.text.white_uv();
        let atlas = ATLAS_SIZE as f32;
        let white_center = [(white[0] + 0.5) / atlas, (white[1] + 0.5) / atlas];

        for quad in &scene.quads {
            push_quad(
                &mut vertices,
                &mut indices,
                quad.rect,
                [white_center; 4],
                quad.color,
            );
        }

        for label in &scene.labels {
            let fitted = match label.max_width {
                Some(max) => self.text.fit_text(&label.text, label.size, max, label.keep_tail),
                None => label.text.clone(),
            };
            let advance = self.text.measure(&fitted, label.size);
            let origin_x = match (label.align, label.width) {
                (Align::Center, Some(width)) => label.pos.0 + (width - advance) / 2.0,
                _ => label.pos.0,
            };
            let baseline = label.pos.1 + self.text.ascent(label.size);
            let mut pen_x = origin_x;

            for ch in fitted.chars() {
                let Some(glyph) = self.text.glyph(ch, label.size) else {
                    continue;
                };
                if glyph.width > 0 && glyph.height > 0 {
                    let rect = Rect::new(
                        pen_x + glyph.bearing_x,
                        baseline + glyph.bearing_y,
                        glyph.width as f32,
                        glyph.height as f32,
                    );
                    let [u, v, w, h] = glyph.uv;
                    push_quad(
                        &mut vertices,
                        &mut indices,
                        rect,
                        [
                            [u / atlas, v / atlas],
                            [(u + w) / atlas, v / atlas],
                            [u / atlas, (v + h) / atlas],
                            [(u + w) / atlas, (v + h) / atlas],
                        ],
                        label.color,
                    );
                }
                pen_x += glyph.advance;
            }
        }

        (vertices, indices)
    }

    /// Render one frame and return pixels as BGRA, ready to hand to `wl_shm`
    /// as `Argb8888` (see [`TARGET_FORMAT`]).
    pub fn render_to_pixels(&mut self, scene: &Scene, width: u32, height: u32) -> Vec<u8> {
        self.ensure_target(width, height);

        // Take the target out so `draw` can borrow the renderer mutably.
        let target = self.target.take().expect("target was just created");
        self.draw(&target.view, width, height, scene);

        // Copy into the readback buffer with the row alignment wgpu requires.
        let (padded, unpadded) = (target.padded_row_bytes, width * 4);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("readback encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &target.readback,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = target.readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        let _ = self.device.poll(wgpu::Maintain::Wait);
        let _ = receiver.recv();

        let mapped = slice.get_mapped_range();
        let mut pixels = Vec::with_capacity((unpadded * height) as usize);
        for row in 0..height {
            let start = (row * padded) as usize;
            pixels.extend_from_slice(&mapped[start..start + unpadded as usize]);
        }
        drop(mapped);
        target.readback.unmap();

        self.target = Some(target);
        pixels
    }

    /// Create the offscreen target for `width` x `height`, reusing it if it is
    /// already the right size.
    fn ensure_target(&mut self, width: u32, height: u32) {
        if matches!(&self.target, Some(t) if t.width == width && t.height == height) {
            return;
        }

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let padded_row_bytes = (width * 4)
            .div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded_row_bytes as u64) * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        self.target = Some(Target {
            width,
            height,
            texture,
            view,
            readback,
            padded_row_bytes,
        });
    }
}

fn device_descriptor() -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor {
        label: Some("kylisi-dm device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
    }
}

fn push_quad(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    rect: Rect,
    uvs: [[f32; 2]; 4],
    color: Color,
) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }

    let base = vertices.len() as u32;
    let corners = [
        (rect.x, rect.y),
        (rect.x + rect.width, rect.y),
        (rect.x, rect.y + rect.height),
        (rect.x + rect.width, rect.y + rect.height),
    ];
    let rgba = [color.r, color.g, color.b, color.a];

    for (index, (x, y)) in corners.iter().enumerate() {
        vertices.push(Vertex {
            pos: [*x, *y],
            uv: uvs[index],
            color: rgba,
        });
    }

    indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
}

/// Write BGRA pixels to a binary PPM (P6) file, for `--screenshot`.
pub fn write_ppm(path: &str, pixels: &[u8], width: u32, height: u32) -> std::io::Result<()> {
    let mut out = Vec::with_capacity((width * height * 3 + 32) as usize);
    out.extend_from_slice(format!("P6\n{} {}\n255\n", width, height).as_bytes());
    for chunk in pixels.chunks(4) {
        out.extend_from_slice(&[chunk[2], chunk[1], chunk[0]]);
    }
    std::fs::write(path, out)
}

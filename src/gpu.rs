//! Hardware-accelerated (GPU) rendering backend powered by `wgpu`.
//!
//! Provides:
//! - [`GpuContext`] — device/queue initialization and simple clear helper.
//! - [`GpuRenderer`] — a full 2-pass hardware-accelerated renderer matching
//!   Aether's CPU Phase 11.1 pipeline:
//!   1. Directional shadow map pass (`Depth32Float`).
//!   2. Main lit, textured, Blinn-Phong pass with 3×3 PCF soft shadows and
//!      slope-scaled depth bias.
//!
//! Gated behind the `gpu` feature so the core crate remains zero-dependency
//! and `#![no_std]`-compatible.

use crate::color::{Color, PixelFormat};
use crate::framebuffer::{BufferError, OwnedFramebuffer};
use crate::math::{Mat4, Vec3};
use crate::mesh::{Camera, Scene};
use crate::shading::DirectionalLight;
use crate::texture::Texture;

/// Converts Aether's OpenGL-style clip Z `[-1, 1]` to WebGPU clip Z `[0, 1]`.
const GL_TO_WGPU: Mat4 = Mat4::from_cols(
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 0.5, 0.0],
    [0.0, 0.0, 0.5, 1.0],
);

/// Dynamic uniform slot alignment required by WebGPU (256 bytes).
const OBJECT_UNIFORM_STRIDE: usize = 256;
/// Initial capacity for dynamic object uniform slots (grows automatically).
const INITIAL_OBJECT_SLOTS: usize = 64;

const SHADOW_WGSL: &str = r#"
struct ShadowFrame {
    light_vp: mat4x4<f32>,
};

struct ObjectUniforms {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    albedo: vec4<f32>,
    specular: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: ShadowFrame;
@group(1) @binding(0) var<uniform> obj: ObjectUniforms;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_shadow(in: VsIn) -> @builtin(position) vec4<f32> {
    let world_pos = obj.model * vec4<f32>(in.position, 1.0);
    return frame.light_vp * world_pos;
}
"#;

const MAIN_WGSL: &str = r#"
struct FrameUniforms {
    view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    light_dir: vec4<f32>,      // xyz = to_light (unit), w = shadow_texel_size
    light_ambient: vec4<f32>,  // rgb, w = shadow_bias
    light_diffuse: vec4<f32>,  // rgb, w = shadow_slope_bias
    light_specular: vec4<f32>, // rgb, w = unused
    camera_eye: vec4<f32>,     // xyz = eye
};

struct ObjectUniforms {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    albedo: vec4<f32>,
    specular: vec4<f32>, // rgb, w = shininess
};

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var shadow_tex: texture_depth_2d;
@group(0) @binding(2) var shadow_samp: sampler_comparison;

@group(1) @binding(0) var albedo_tex: texture_2d<f32>;
@group(1) @binding(1) var albedo_samp: sampler;

@group(2) @binding(0) var<uniform> obj: ObjectUniforms;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let wp = obj.model * vec4<f32>(in.position, 1.0);
    out.clip_pos = frame.view_proj * wp;
    out.world_pos = wp.xyz;
    out.world_normal = (obj.normal_mat * vec4<f32>(in.normal, 0.0)).xyz;
    out.uv = in.uv;
    out.color = in.color * obj.albedo;
    return out;
}

fn sample_shadow_pcf(world_pos: vec3<f32>, ndotl: f32) -> f32 {
    let lc = frame.light_vp * vec4<f32>(world_pos, 1.0);
    if (lc.w == 0.0) {
        return 1.0;
    }
    let ndc = lc.xyz / lc.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let current_depth = ndc.z;

    let in_bounds = uv.x >= 0.0 && uv.x <= 1.0
        && uv.y >= 0.0 && uv.y <= 1.0
        && current_depth >= 0.0 && current_depth <= 1.0;

    let bias = max(frame.light_ambient.w, frame.light_diffuse.w * (1.0 - clamp(ndotl, 0.0, 1.0)));
    let ref_depth = current_depth - bias;
    let texel = frame.light_dir.w;

    var lit: f32 = 0.0;
    for (var dy: i32 = -1; dy <= 1; dy = dy + 1) {
        for (var dx: i32 = -1; dx <= 1; dx = dx + 1) {
            let offset = vec2<f32>(f32(dx), f32(dy)) * texel;
            lit = lit + textureSampleCompareLevel(shadow_tex, shadow_samp, uv + offset, ref_depth);
        }
    }
    return select(1.0, lit / 9.0, in_bounds);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(albedo_tex, albedo_samp, in.uv);
    let albedo = texel.rgb * in.color.rgb;
    let alpha = texel.a * in.color.a;

    let n = normalize(in.world_normal);
    let l = frame.light_dir.xyz;
    let ndotl = max(dot(n, l), 0.0);

    var shadow: f32 = 0.0;
    if (ndotl > 0.0) {
        shadow = sample_shadow_pcf(in.world_pos, ndotl);
    }

    var spec_factor: f32 = 0.0;
    if (ndotl > 0.0 && shadow > 0.0 && obj.specular.w > 0.0) {
        let v = normalize(frame.camera_eye.xyz - in.world_pos);
        let h = normalize(l + v);
        spec_factor = pow(max(dot(n, h), 0.0), obj.specular.w);
    }

    let lit = albedo * (frame.light_ambient.rgb + shadow * frame.light_diffuse.rgb * ndotl)
        + shadow * obj.specular.rgb * frame.light_specular.rgb * spec_factor;
    return vec4<f32>(clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
}
"#;

/// GPU device and queue wrapper.
pub struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_name: String,
}

impl GpuContext {
    /// Initializes a `wgpu` instance, adapter, device, and queue.
    pub async fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| format!("failed to request GPU adapter: {e}"))?;
        let adapter_name = adapter.get_info().name;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| format!("failed to request GPU device: {e}"))?;
        Ok(Self {
            device,
            queue,
            adapter_name,
        })
    }

    /// Returns the name of the selected GPU adapter (or software fallback).
    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    /// Clears a texture on the GPU and reads the result back to an [`OwnedFramebuffer`].
    pub fn clear_to_framebuffer(
        &self,
        width: u32,
        height: u32,
        r: f32,
        g: f32,
        b: f32,
    ) -> Result<OwnedFramebuffer, BufferError> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("aether-gpu-target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: r as f64,
                            g: g as f64,
                            b: b as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
        }
        let bytes_per_row = (width * 4 + 255) & !255;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (bytes_per_row as u64) * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = slice.get_mapped_range().unwrap();

        let mut owned =
            OwnedFramebuffer::new(width as usize, height as usize, PixelFormat::Rgba8888)?;
        for y in 0..height as usize {
            for x in 0..width as usize {
                let idx = y * bytes_per_row as usize + x * 4;
                owned.as_framebuffer_mut().set_pixel(
                    x,
                    y,
                    Color::rgba(data[idx], data[idx + 1], data[idx + 2], data[idx + 3]),
                );
            }
        }
        drop(data);
        buffer.unmap();
        Ok(owned)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GpuVertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ShadowFrameUniforms {
    light_vp: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrameUniforms {
    view_proj: [[f32; 4]; 4],
    light_vp: [[f32; 4]; 4],
    light_dir: [f32; 4],
    light_ambient: [f32; 4],
    light_diffuse: [f32; 4],
    light_specular: [f32; 4],
    camera_eye: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ObjectUniforms {
    model: [[f32; 4]; 4],
    normal_mat: [[f32; 4]; 4],
    albedo: [f32; 4],
    specular: [f32; 4],
}

struct GpuObject {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    texture_bind_group: wgpu::BindGroup,
}

/// Hardware-accelerated 2-pass renderer (directional shadow map + Blinn-Phong).
///
/// Reuses render targets, pipelines, uniform buffers, and the readback staging
/// buffer across frames for high throughput when rendering animations/videos.
pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    width: u32,
    height: u32,
    shadow_res: u32,
    bytes_per_row: u32,

    color_view: wgpu::TextureView,
    color_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    shadow_view: wgpu::TextureView,
    readback_buffer: wgpu::Buffer,

    shadow_frame_buf: wgpu::Buffer,
    shadow_frame_bg: wgpu::BindGroup,
    main_frame_buf: wgpu::Buffer,
    main_frame_bg: wgpu::BindGroup,

    obj_uniform_buf: wgpu::Buffer,
    obj_uniform_bg: wgpu::BindGroup,
    obj_capacity: usize,
    obj_bgl: wgpu::BindGroupLayout,
    texture_bgl: wgpu::BindGroupLayout,

    shadow_pipeline: wgpu::RenderPipeline,
    main_pipeline: wgpu::RenderPipeline,

    white_texture_bg: wgpu::BindGroup,
    linear_sampler: wgpu::Sampler,
    nearest_sampler: wgpu::Sampler,

    /// Minimum depth bias for shadow lookup (NDC `[0, 1]`).
    pub shadow_bias: f32,
    /// Slope-scaled bias multiplier applied as `shadow_slope_bias * (1.0 - ndotl)`.
    pub shadow_slope_bias: f32,
    /// Background clear color (linear RGB in `[0, 1]`).
    pub clear_color: [f64; 3],
}

impl GpuRenderer {
    /// Creates a reusable GPU renderer with the given output and shadow-map resolutions.
    pub fn new(
        ctx: &GpuContext,
        width: u32,
        height: u32,
        shadow_res: u32,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 || shadow_res == 0 {
            return Err("GPU renderer dimensions must be non-zero".to_string());
        }
        let device = ctx.device.clone();
        let queue = ctx.queue.clone();
        let bytes_per_row = (width * 4 + 255) & !255;

        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("aether-color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("aether-depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("aether-shadow-map"),
            size: wgpu::Extent3d {
                width: shadow_res,
                height: shadow_res,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let readback_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("aether-readback"),
            size: (bytes_per_row as u64) * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("aether-shadow-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("aether-linear-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("aether-nearest-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        // Bind group layouts.
        let shadow_frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow-frame-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let main_frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("main-frame-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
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
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let texture_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let obj_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("object-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(
                        core::mem::size_of::<ObjectUniforms>() as u64,
                    ),
                },
                count: None,
            }],
        });

        // Uniform buffers + bind groups.
        let shadow_frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow-frame-buf"),
            size: core::mem::size_of::<ShadowFrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow-frame-bg"),
            layout: &shadow_frame_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: shadow_frame_buf.as_entire_binding(),
            }],
        });

        let main_frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("main-frame-buf"),
            size: core::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let main_frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("main-frame-bg"),
            layout: &main_frame_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: main_frame_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });

        let (obj_uniform_buf, obj_uniform_bg) =
            create_object_uniform_buffer(&device, &obj_bgl, INITIAL_OBJECT_SLOTS);

        let white_tex = Texture::solid(1, 1, Color::WHITE).expect("1x1 white texture");
        let white_texture_bg =
            upload_texture(&device, &queue, &texture_bgl, &white_tex, &linear_sampler, &nearest_sampler);

        // Shaders & pipelines.
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("aether-shadow-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADOW_WGSL.into()),
        });
        let main_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("aether-main-shader"),
            source: wgpu::ShaderSource::Wgsl(MAIN_WGSL.into()),
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: core::mem::size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 32,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };

        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow-pipeline-layout"),
                bind_group_layouts: &[Some(&shadow_frame_bgl), Some(&obj_bgl)],
                immediate_size: 0,
            });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("aether-shadow-pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_shadow"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout.clone())],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let main_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main-pipeline-layout"),
            bind_group_layouts: &[Some(&main_frame_bgl), Some(&texture_bgl), Some(&obj_bgl)],
            immediate_size: 0,
        });

        let main_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("aether-main-pipeline"),
            layout: Some(&main_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &main_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &main_shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            device,
            queue,
            width,
            height,
            shadow_res,
            bytes_per_row,
            color_view,
            color_texture,
            depth_view,
            shadow_view,
            readback_buffer,
            shadow_frame_buf,
            shadow_frame_bg,
            main_frame_buf,
            main_frame_bg,
            obj_uniform_buf,
            obj_uniform_bg,
            obj_capacity: INITIAL_OBJECT_SLOTS,
            obj_bgl,
            texture_bgl,
            shadow_pipeline,
            main_pipeline,
            white_texture_bg,
            linear_sampler,
            nearest_sampler,
            shadow_bias: 0.0015,
            shadow_slope_bias: 0.006,
            clear_color: [0.05, 0.07, 0.12],
        })
    }

    /// Renders a full [`Scene`] with directional lighting, Blinn-Phong shading,
    /// textures, and 3×3 PCF soft shadows, returning the result in an [`OwnedFramebuffer`].
    pub fn render_scene(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        light: &DirectionalLight,
        shadow_center: Vec3,
        shadow_half_extent: f32,
    ) -> Result<OwnedFramebuffer, BufferError> {
        let objects = scene.objects();
        if objects.len() > self.obj_capacity {
            let new_cap = objects.len().next_power_of_two();
            let (buf, bg) = create_object_uniform_buffer(&self.device, &self.obj_bgl, new_cap);
            self.obj_uniform_buf = buf;
            self.obj_uniform_bg = bg;
            self.obj_capacity = new_cap;
        }

        // Build light-space orthographic matrix (remapped to WebGPU Z in [0, 1]).
        let to_light = light.to_light();
        let light_eye = shadow_center + to_light * 22.0;
        let light_up = if to_light.y.abs() > 0.99 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let light_view = Mat4::look_at(light_eye, shadow_center, light_up);
        let light_proj = Mat4::orthographic(
            -shadow_half_extent,
            shadow_half_extent,
            -shadow_half_extent,
            shadow_half_extent,
            1.0,
            50.0,
        );
        let light_vp = GL_TO_WGPU * (light_proj * light_view);

        // Camera matrix (remapped to WebGPU Z in [0, 1]).
        let aspect = self.width as f32 / self.height as f32;
        let view_proj = GL_TO_WGPU * camera.view_projection(aspect);

        let shadow_frame = ShadowFrameUniforms {
            light_vp: light_vp.cols,
        };
        self.queue
            .write_buffer(&self.shadow_frame_buf, 0, as_bytes(&shadow_frame));

        let main_frame = FrameUniforms {
            view_proj: view_proj.cols,
            light_vp: light_vp.cols,
            light_dir: [
                to_light.x,
                to_light.y,
                to_light.z,
                1.0 / self.shadow_res as f32,
            ],
            light_ambient: [
                light.ambient.r as f32 / 255.0,
                light.ambient.g as f32 / 255.0,
                light.ambient.b as f32 / 255.0,
                self.shadow_bias,
            ],
            light_diffuse: [
                light.diffuse.r as f32 / 255.0,
                light.diffuse.g as f32 / 255.0,
                light.diffuse.b as f32 / 255.0,
                self.shadow_slope_bias,
            ],
            light_specular: [
                light.specular.r as f32 / 255.0,
                light.specular.g as f32 / 255.0,
                light.specular.b as f32 / 255.0,
                0.0,
            ],
            camera_eye: [camera.eye.x, camera.eye.y, camera.eye.z, 0.0],
        };
        self.queue
            .write_buffer(&self.main_frame_buf, 0, as_bytes(&main_frame));

        // Upload object geometry, textures, and per-object uniforms.
        let mut gpu_objects = Vec::with_capacity(objects.len());
        for (i, obj) in objects.iter().enumerate() {
            let model = obj.transform.matrix();
            let normal_mat = cofactor_matrix_4x4(model);
            let mat = &obj.material;
            let uniforms = ObjectUniforms {
                model: model.cols,
                normal_mat: normal_mat.cols,
                albedo: [
                    mat.albedo.r as f32 / 255.0,
                    mat.albedo.g as f32 / 255.0,
                    mat.albedo.b as f32 / 255.0,
                    mat.albedo.a as f32 / 255.0,
                ],
                specular: [
                    mat.specular.r as f32 / 255.0,
                    mat.specular.g as f32 / 255.0,
                    mat.specular.b as f32 / 255.0,
                    mat.shininess,
                ],
            };
            let offset = (i * OBJECT_UNIFORM_STRIDE) as u64;
            self.queue
                .write_buffer(&self.obj_uniform_buf, offset, as_bytes(&uniforms));

            let verts: Vec<GpuVertex> = obj
                .mesh
                .vertices()
                .iter()
                .map(|v| GpuVertex {
                    position: [v.position.x, v.position.y, v.position.z],
                    normal: [v.normal.x, v.normal.y, v.normal.z],
                    uv: [v.uv.x, v.uv.y],
                    color: [
                        v.color.r as f32 / 255.0,
                        v.color.g as f32 / 255.0,
                        v.color.b as f32 / 255.0,
                        v.color.a as f32 / 255.0,
                    ],
                })
                .collect();
            let indices = obj.mesh.indices().as_slice();

            let vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("aether-vb"),
                size: core::mem::size_of_val(verts.as_slice()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue
                .write_buffer(&vertex_buffer, 0, slice_as_bytes(&verts));

            let index_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("aether-ib"),
                size: core::mem::size_of_val(indices) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue
                .write_buffer(&index_buffer, 0, slice_as_bytes(indices));

            let texture_bind_group = match &mat.texture {
                Some(tex) => upload_texture(
                    &self.device,
                    &self.queue,
                    &self.texture_bgl,
                    tex,
                    &self.linear_sampler,
                    &self.nearest_sampler,
                ),
                None => self.white_texture_bg.clone(),
            };

            gpu_objects.push(GpuObject {
                vertex_buffer,
                index_buffer,
                index_count: indices.len() as u32,
                texture_bind_group,
            });
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

        // Pass 1: directional shadow map.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.shadow_pipeline);
            pass.set_bind_group(0, &self.shadow_frame_bg, &[]);
            for (i, obj) in gpu_objects.iter().enumerate() {
                let offset = (i * OBJECT_UNIFORM_STRIDE) as u32;
                pass.set_bind_group(1, &self.obj_uniform_bg, &[offset]);
                pass.set_vertex_buffer(0, obj.vertex_buffer.slice(..));
                pass.set_index_buffer(obj.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..obj.index_count, 0, 0..1);
            }
        }

        // Pass 2: main lit + textured + shadowed pass.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: self.clear_color[0],
                            g: self.clear_color[1],
                            b: self.clear_color[2],
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.main_pipeline);
            pass.set_bind_group(0, &self.main_frame_bg, &[]);
            for (i, obj) in gpu_objects.iter().enumerate() {
                let offset = (i * OBJECT_UNIFORM_STRIDE) as u32;
                pass.set_bind_group(1, &obj.texture_bind_group, &[]);
                pass.set_bind_group(2, &self.obj_uniform_bg, &[offset]);
                pass.set_vertex_buffer(0, obj.vertex_buffer.slice(..));
                pass.set_index_buffer(obj.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..obj.index_count, 0, 0..1);
            }
        }

        // Read back rendered color target to OwnedFramebuffer.
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.color_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(Some(encoder.finish()));
        let slice = self.readback_buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = slice.get_mapped_range().unwrap();

        let mut owned = OwnedFramebuffer::new(
            self.width as usize,
            self.height as usize,
            PixelFormat::Rgba8888,
        )?;
        let mut fb = owned.as_framebuffer_mut();
        let bpr = self.bytes_per_row as usize;
        for y in 0..self.height as usize {
            let src_row = &data[y * bpr..y * bpr + self.width as usize * 4];
            if let Some(dst_row) = fb.row_mut(y) {
                for (x, px) in dst_row.iter_mut().enumerate() {
                    let i = x * 4;
                    *px = Color::rgba(src_row[i], src_row[i + 1], src_row[i + 2], src_row[i + 3])
                        .pack(PixelFormat::Rgba8888);
                }
            }
        }
        drop(data);
        self.readback_buffer.unmap();

        Ok(owned)
    }
}

fn create_object_uniform_buffer(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    slots: usize,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("object-uniform-buf"),
        size: (slots * OBJECT_UNIFORM_STRIDE) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("object-uniform-bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: wgpu::BufferSize::new(core::mem::size_of::<ObjectUniforms>() as u64),
            }),
        }],
    });
    (buffer, bind_group)
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    tex: &Texture,
    linear_sampler: &wgpu::Sampler,
    nearest_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let w = tex.width() as u32;
    let h = tex.height() as u32;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let inv_w = if w > 1 { 1.0 / (w - 1) as f32 } else { 0.0 };
    let inv_h = if h > 1 { 1.0 / (h - 1) as f32 } else { 0.0 };
    for y in 0..h {
        let v = y as f32 * inv_h;
        for x in 0..w {
            let u = x as f32 * inv_w;
            let c = tex.sample(u, v);
            rgba.push(c.r);
            rgba.push(c.g);
            rgba.push(c.b);
            rgba.push(c.a);
        }
    }

    let gpu_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("aether-material-tex"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    let view = gpu_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = if tex.is_bilinear() {
        linear_sampler
    } else {
        nearest_sampler
    };

    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("material-tex-bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// Computes the cofactor matrix of the upper-left 3×3 block of `model` stored
/// inside a column-major `Mat4` (for correct normal transformation under
/// non-uniform scaling).
fn cofactor_matrix_4x4(model: Mat4) -> Mat4 {
    let c = model.cols;
    let a00 = c[0][0];
    let a01 = c[1][0];
    let a02 = c[2][0];
    let a10 = c[0][1];
    let a11 = c[1][1];
    let a12 = c[2][1];
    let a20 = c[0][2];
    let a21 = c[1][2];
    let a22 = c[2][2];

    let c00 = a11 * a22 - a12 * a21;
    let c01 = -(a10 * a22 - a12 * a20);
    let c02 = a10 * a21 - a11 * a20;
    let c10 = -(a01 * a22 - a02 * a21);
    let c11 = a00 * a22 - a02 * a20;
    let c12 = -(a00 * a21 - a01 * a20);
    let c20 = a01 * a12 - a02 * a11;
    let c21 = -(a00 * a12 - a02 * a10);
    let c22 = a00 * a11 - a01 * a10;

    Mat4::from_cols(
        [c00, c10, c20, 0.0],
        [c01, c11, c21, 0.0],
        [c02, c12, c22, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    )
}

#[inline]
fn as_bytes<T: Copy>(value: &T) -> &[u8] {
    unsafe {
        core::slice::from_raw_parts(
            (value as *const T) as *const u8,
            core::mem::size_of::<T>(),
        )
    }
}

#[inline]
fn slice_as_bytes<T: Copy>(slice: &[T]) -> &[u8] {
    unsafe {
        core::slice::from_raw_parts(
            slice.as_ptr() as *const u8,
            core::mem::size_of_val(slice),
        )
    }
}

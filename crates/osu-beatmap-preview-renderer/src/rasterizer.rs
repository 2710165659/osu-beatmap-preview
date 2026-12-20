//! 将后端无关的场景命令直接光栅化到 WGPU RGBA8 离屏目标。

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::ops::Range;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};

use osu_beatmap_preview_core::render::scene::ResourceId;
use osu_beatmap_preview_core::{DrawCommand, FrameScene, SceneRect};
use osu_beatmap_preview_core::{Img, Rgba};
use osu_beatmap_preview_core::{PreviewError, Result};

const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuVertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

impl GpuVertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ResourceKey {
    identity: usize,
}

impl ResourceKey {
    /// 键的身份是「图像堆地址」，与场景内编号无关。
    ///
    /// 编号每帧都会重排（可见精灵集合一变，后续资源编号整体平移），把编号放进键会
    /// 让缓存逐帧失效、把多兆字节的故事板贴图反复重传；地址只在图像本体存活期间唯一，
    /// 缓存条目又必须持有图像（见 `CachedTexture`），因此「键相同 = 同一张图」。
    fn new(_id: ResourceId, image: &Arc<Img>) -> Self {
        Self {
            identity: Arc::as_ptr(image) as usize,
        }
    }
}

/// 已上传的场景纹理。
///
/// `image` 不是冗余字段，而是键成立的前提：只有缓存条目持有图像本体，堆地址才
/// 不会被别的图像复用，键命中才等价于「同一张图」。
struct CachedTexture {
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    image: Arc<Img>,
    /// 最近一次被场景引用的帧序号；超出缓存预算时优先驱逐最久未用的纹理。
    last_used: u64,
}

/// 按实际字节控制驻留，避免高刷下固定帧数窗口过短、循环动画反复上传，
/// 同时避免大故事板在短时间内出现大量贴图时无界占用显存。
const TEXTURE_CACHE_BYTES: usize = 128 * 1024 * 1024;
const TEXTURE_CACHE_ENTRIES: usize = 512;

/// 外部纹理槽位的纹理：内容由 `copy_external_image_to_texture` 从外部源
/// （浏览器视频帧）直接拷入，逐帧视频像素不进 CPU 内存。
///
/// `texture`/`width`/`height` 只被 wasm 侧的 `external_texture`（重建纹理）读取，
/// native 构建不提供外部源，这里保留字段避免两条路径分叉。
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
struct CachedExternalTexture {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    width: u32,
    height: u32,
}

/// 缓存命中条件：键一致且指向同一个图像实例。
///
/// 键里已经带了地址，正常情况下两者同时成立；这里再比对一次实例，是为了万一
/// 身份规则被破坏时退回重传，而不是把旧纹理贴到新图上。
fn is_cache_hit(cached: Option<&Arc<Img>>, image: &Arc<Img>) -> bool {
    cached.is_some_and(|cached| Arc::ptr_eq(cached, image))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BatchKind {
    Solid,
    Sprite(ResourceKey),
    /// 加色混合的贴图（故事板 `P,,A`）：与 [`BatchKind::Sprite`] 同几何语义，
    /// 但用加法混合管线绘制。
    SpriteAdditive(ResourceKey),
    Glyph(ResourceKey),
    /// 外部纹理槽位（浏览器视频帧 GPU 直拷），内容由 `external_texture` 填充。
    ExternalSprite(u32),
    LegacyDepth,
    LegacyColor,
    SliderBorderCoverage,
    SliderBorderColor,
    SliderBodyCoverage,
    SliderBodyColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StencilMode {
    Keep,
    LegacyDepth,
    LegacyColor,
    Coverage,
    Color,
}

/// 单条场景管线的差异配置：片元入口、模板模式、混合模式与调试标签。
///
/// 打包成结构体避免 [`create_scene_pipeline`] 一长串参数传错位；
/// 共享的 device / shader / 采样数仍按参数传入。
struct PipelineSpec<'a> {
    /// 片元着色器入口名。
    fragment_entry: &'a str,
    /// 模板缓冲的读写模式。
    stencil_mode: StencilMode,
    /// 加色混合（故事板 `P,,A`）；false 为常规预乘 alpha 覆盖。
    additive: bool,
    /// wgpu 调试标签。
    label: &'a str,
}

struct DrawBatch {
    kind: BatchKind,
    scissor: [u32; 4],
    vertices: Arc<Vec<GpuVertex>>,
}

struct UploadedBatch {
    kind: BatchKind,
    scissor: [u32; 4],
    vertices: Range<u32>,
}

pub(crate) struct SceneRasterizer {
    width: u32,
    height: u32,
    // 目标纹理必须与 view 同生命周期；字段本身不需要被外部读取。
    _output: wgpu::Texture,
    output_view: wgpu::TextureView,
    _composite: wgpu::Texture,
    composite_view: wgpu::TextureView,
    _msaa: Option<wgpu::Texture>,
    msaa_view: Option<wgpu::TextureView>,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    solid_pipeline: wgpu::RenderPipeline,
    sprite_pipeline: wgpu::RenderPipeline,
    sprite_additive_pipeline: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    legacy_depth_pipeline: wgpu::RenderPipeline,
    legacy_color_pipeline: wgpu::RenderPipeline,
    slider_coverage_pipeline: wgpu::RenderPipeline,
    slider_color_pipeline: wgpu::RenderPipeline,
    resolve_pipeline: wgpu::RenderPipeline,
    resolve_bind_group: wgpu::BindGroup,
    _depth_stencil: wgpu::Texture,
    depth_stencil_view: wgpu::TextureView,
    textures: HashMap<ResourceKey, CachedTexture>,
    external_textures: HashMap<u32, CachedExternalTexture>,
    /// 已处理的场景帧数，用于记录纹理最近使用的顺序。
    frames_seen: u64,
    vertex_buffer: Option<wgpu::Buffer>,
    vertex_capacity: u64,
}

impl SceneRasterizer {
    pub(crate) fn new(device: &wgpu::Device, width: u32, height: u32, sample_count: u32) -> Self {
        let output = create_target(
            device,
            "osu-beatmap-preview straight RGBA8 target",
            width,
            height,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let output_view = output.create_view(&Default::default());
        let composite = create_target(
            device,
            "osu-beatmap-preview premultiplied target",
            width,
            height,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let composite_view = composite.create_view(&Default::default());
        let msaa = (sample_count > 1).then(|| {
            create_target(
                device,
                "osu-beatmap-preview MSAA target",
                width,
                height,
                sample_count,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            )
        });
        let msaa_view = msaa
            .as_ref()
            .map(|texture| texture.create_view(&Default::default()));
        let depth_stencil = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-beatmap-preview slider stencil"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_stencil_view = depth_stencil.create_view(&Default::default());
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("osu-beatmap-preview scene texture layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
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
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("osu-beatmap-preview scene sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let source = include_str!("scene.wgsl");
        // WebGL2 的 GLSL ES 3.00 不支持 sample 和 noperspective 插值.
        let source = if device.adapter_info().backend == wgpu::Backend::Gl {
            source
                .replace(
                    "@interpolate(linear, sample)",
                    "@interpolate(perspective, centroid)",
                )
                .into()
        } else {
            source.into()
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene.wgsl"),
            source: wgpu::ShaderSource::Wgsl(source),
        });
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("osu-beatmap-preview scene pipeline layout"),
            bind_group_layouts: &[Some(&texture_layout)],
            immediate_size: 0,
        });
        let solid_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("osu-beatmap-preview solid pipeline layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let solid_pipeline = create_scene_pipeline(
            device,
            &shader,
            &solid_layout,
            sample_count,
            PipelineSpec {
                fragment_entry: "solid_fragment",
                stencil_mode: StencilMode::Keep,
                additive: false,
                label: "osu-beatmap-preview solid pipeline",
            },
        );
        let sprite_pipeline = create_scene_pipeline(
            device,
            &shader,
            &scene_layout,
            sample_count,
            PipelineSpec {
                fragment_entry: "sprite_fragment",
                stencil_mode: StencilMode::Keep,
                additive: false,
                label: "osu-beatmap-preview sprite pipeline",
            },
        );
        let sprite_additive_pipeline = create_scene_pipeline(
            device,
            &shader,
            &scene_layout,
            sample_count,
            PipelineSpec {
                fragment_entry: "sprite_fragment",
                stencil_mode: StencilMode::Keep,
                additive: true,
                label: "osu-beatmap-preview additive sprite pipeline",
            },
        );
        let glyph_pipeline = create_scene_pipeline(
            device,
            &shader,
            &scene_layout,
            sample_count,
            PipelineSpec {
                fragment_entry: "glyph_fragment",
                stencil_mode: StencilMode::Keep,
                additive: false,
                label: "osu-beatmap-preview glyph pipeline",
            },
        );
        let legacy_pipeline = |fragment_entry, stencil_mode| {
            create_scene_pipeline(
                device,
                &shader,
                &solid_layout,
                sample_count,
                PipelineSpec {
                    fragment_entry,
                    stencil_mode,
                    additive: false,
                    label: fragment_entry,
                },
            )
        };
        let legacy_depth_pipeline = legacy_pipeline("legacy_depth", StencilMode::LegacyDepth);
        let legacy_color_pipeline = legacy_pipeline("legacy_color", StencilMode::LegacyColor);
        let slider_coverage_pipeline = create_scene_pipeline(
            device,
            &shader,
            &solid_layout,
            sample_count,
            PipelineSpec {
                fragment_entry: "solid_fragment",
                stencil_mode: StencilMode::Coverage,
                additive: false,
                label: "osu-beatmap-preview slider coverage pipeline",
            },
        );
        let slider_color_pipeline = create_scene_pipeline(
            device,
            &shader,
            &solid_layout,
            sample_count,
            PipelineSpec {
                fragment_entry: "solid_fragment",
                stencil_mode: StencilMode::Color,
                additive: false,
                label: "osu-beatmap-preview slider color pipeline",
            },
        );
        let resolve_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("osu-beatmap-preview alpha resolve layout"),
            bind_group_layouts: &[Some(&texture_layout)],
            immediate_size: 0,
        });
        let resolve_pipeline = create_resolve_pipeline(device, &shader, &resolve_layout);
        let resolve_bind_group = create_texture_bind_group(
            device,
            &texture_layout,
            &composite_view,
            &sampler,
            "osu-beatmap-preview alpha resolve bind group",
        );
        Self {
            width,
            height,
            _output: output,
            output_view,
            _composite: composite,
            composite_view,
            _msaa: msaa,
            msaa_view,
            texture_layout,
            sampler,
            solid_pipeline,
            sprite_pipeline,
            sprite_additive_pipeline,
            glyph_pipeline,
            legacy_depth_pipeline,
            legacy_color_pipeline,
            slider_coverage_pipeline,
            slider_color_pipeline,
            resolve_pipeline,
            resolve_bind_group,
            _depth_stencil: depth_stencil,
            depth_stencil_view,
            textures: HashMap::new(),
            external_textures: HashMap::new(),
            frames_seen: 0,
            vertex_buffer: None,
            vertex_capacity: 0,
        }
    }

    /// 取槽位的外部纹理（不存在或尺寸变化时重建）；纹理由调用方用
    /// `copy_external_image_to_texture` 从外部源（浏览器视频帧）填入。
    ///
    /// 只有 wasm 侧的 `SurfaceRenderer::copy_external_frame` 调用（native 没有
    /// 外部图像源）。
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn external_texture(
        &mut self,
        device: &wgpu::Device,
        slot: u32,
        width: u32,
        height: u32,
    ) -> &wgpu::Texture {
        let needs_new = self
            .external_textures
            .get(&slot)
            .is_none_or(|cached| cached.width != width || cached.height != height);
        if needs_new {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("osu-beatmap-preview external frame"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TARGET_FORMAT,
                // `copy_external_image_to_texture` 按 WebGPU 规定要求目标纹理
                // 同时带 COPY_DST 与 RENDER_ATTACHMENT，缺后者会被静默拒绝
                //（wgpu 只报验证错误，不抛异常），表现为视频层完全不显示。
                usage: wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind_group = create_texture_bind_group(
                device,
                &self.texture_layout,
                &view,
                &self.sampler,
                "osu-beatmap-preview external frame bind group",
            );
            self.external_textures.insert(
                slot,
                CachedExternalTexture {
                    texture,
                    bind_group,
                    width,
                    height,
                },
            );
        }
        &self
            .external_textures
            .get(&slot)
            .expect("外部纹理已按槽位建立")
            .texture
    }

    pub(crate) fn output_view(&self) -> &wgpu::TextureView {
        &self.output_view
    }

    pub(crate) fn output(&self) -> &wgpu::Texture {
        &self._output
    }

    pub(crate) fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &FrameScene,
    ) -> Result<()> {
        self.prepare_textures(device, queue, scene)?;
        let batches = build_batches(scene, self.width, self.height)?;
        let (vertices, batches) = upload_batches(batches);
        if !vertices.is_empty() {
            let bytes = bytemuck::cast_slice(&vertices);
            if bytes.len() as u64 > self.vertex_capacity {
                self.vertex_capacity = (bytes.len() as u64).next_power_of_two();
                self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("osu-beatmap-preview scene vertices"),
                    size: self.vertex_capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            // 同一 Queue 的写入与提交按序执行，上一帧读取结束后才会覆盖缓冲。
            queue.write_buffer(self.vertex_buffer.as_ref().unwrap(), 0, bytes);
        }
        // 每条 Legacy 滑条从空深度和模板开始, 中间 pass 保留未解析的 MSAA 样本.
        let mut remaining = batches.as_slice();
        let mut load = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        loop {
            let end = remaining
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, batch)| batch.kind == BatchKind::LegacyDepth)
                .map_or(remaining.len(), |(index, _)| index);
            let (group, rest) = remaining.split_at(end);
            let (view, resolve_target, store) = if !rest.is_empty() {
                (
                    self.msaa_view.as_ref().unwrap_or(&self.composite_view),
                    None,
                    wgpu::StoreOp::Store,
                )
            } else if let Some(view) = &self.msaa_view {
                (view, Some(&self.composite_view), wgpu::StoreOp::Discard)
            } else {
                (&self.composite_view, None, wgpu::StoreOp::Store)
            };
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target,
                ops: wgpu::Operations { load, store },
            })];
            let depth_stencil = Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_stencil_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Discard,
                }),
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("osu-beatmap-preview scene pass"),
                color_attachments: &attachments,
                depth_stencil_attachment: depth_stencil,
                ..Default::default()
            });
            if let Some(vertex_buffer) = &self.vertex_buffer {
                pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                for batch in group {
                    pass.set_scissor_rect(
                        batch.scissor[0],
                        batch.scissor[1],
                        batch.scissor[2],
                        batch.scissor[3],
                    );
                    pass.set_stencil_reference(stencil_reference(batch.kind) as u32);
                    match batch.kind {
                        BatchKind::Solid => pass.set_pipeline(&self.solid_pipeline),
                        BatchKind::Sprite(key) => {
                            pass.set_pipeline(&self.sprite_pipeline);
                            pass.set_bind_group(
                                0,
                                &self
                                    .textures
                                    .get(&key)
                                    .expect("场景纹理已在编码前上传")
                                    .bind_group,
                                &[],
                            );
                        }
                        BatchKind::SpriteAdditive(key) => {
                            pass.set_pipeline(&self.sprite_additive_pipeline);
                            pass.set_bind_group(
                                0,
                                &self
                                    .textures
                                    .get(&key)
                                    .expect("场景纹理已在编码前上传")
                                    .bind_group,
                                &[],
                            );
                        }
                        BatchKind::ExternalSprite(slot) => {
                            // 外部纹理会随渲染器重建（切分辨率）一起被清掉：
                            // 缺槽位时跳过本批而不是 panic，下一帧拷贝会重建。
                            match self.external_textures.get(&slot) {
                                Some(cached) => {
                                    pass.set_pipeline(&self.sprite_pipeline);
                                    pass.set_bind_group(0, &cached.bind_group, &[]);
                                }
                                None => continue,
                            }
                        }
                        BatchKind::Glyph(key) => {
                            pass.set_pipeline(&self.glyph_pipeline);
                            pass.set_bind_group(
                                0,
                                &self
                                    .textures
                                    .get(&key)
                                    .expect("场景字形已在编码前上传")
                                    .bind_group,
                                &[],
                            );
                        }
                        BatchKind::LegacyDepth => pass.set_pipeline(&self.legacy_depth_pipeline),
                        BatchKind::LegacyColor => pass.set_pipeline(&self.legacy_color_pipeline),
                        BatchKind::SliderBorderCoverage | BatchKind::SliderBodyCoverage => {
                            pass.set_pipeline(&self.slider_coverage_pipeline);
                        }
                        BatchKind::SliderBorderColor | BatchKind::SliderBodyColor => {
                            pass.set_pipeline(&self.slider_color_pipeline);
                        }
                    }
                    pass.draw(batch.vertices.clone(), 0..1);
                }
            }
            if rest.is_empty() {
                break;
            }
            remaining = rest;
            load = wgpu::LoadOp::Load;
        }
        {
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: &self.output_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("osu-beatmap-preview straight alpha resolve pass"),
                color_attachments: &attachments,
                ..Default::default()
            });
            pass.set_pipeline(&self.resolve_pipeline);
            pass.set_bind_group(0, &self.resolve_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        Ok(())
    }

    /// 上传场景引用的纹理并驱逐不再引用的条目；返回本次真正上传的张数。
    ///
    /// 跨帧命中条件是「同一图像实例」（[`ResourceKey`]）：同一 `Arc<Img>` 在
    /// 帧间复用同一张 GPU 纹理，只有换图才重新上传。暂时不可见的贴图在
    /// 字节预算内保留，超过预算后按最近使用顺序回收；当前帧纹理不能驱逐。
    fn prepare_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &FrameScene,
    ) -> Result<usize> {
        self.frames_seen += 1;
        let frames_seen = self.frames_seen;
        let mut uploads = 0;
        for (&id, image) in scene.resources.iter() {
            if image.w == 0
                || image.h == 0
                || image.data.len() != image.w as usize * image.h as usize * 4
            {
                return Err(PreviewError::render(format!(
                    "scene resource {} has invalid dimensions or RGBA length",
                    id.0
                )));
            }
            let key = ResourceKey::new(id, image);
            if is_cache_hit(self.textures.get(&key).map(|cached| &cached.image), image) {
                if let Some(cached) = self.textures.get_mut(&key) {
                    cached.last_used = frames_seen;
                }
                continue;
            }
            uploads += 1;
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("osu-beatmap-preview scene resource"),
                size: wgpu::Extent3d {
                    width: image.w,
                    height: image.h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TARGET_FORMAT,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &image.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.w * 4),
                    rows_per_image: Some(image.h),
                },
                wgpu::Extent3d {
                    width: image.w,
                    height: image.h,
                    depth_or_array_layers: 1,
                },
            );
            let view = texture.create_view(&Default::default());
            let bind_group = create_texture_bind_group(
                device,
                &self.texture_layout,
                &view,
                &self.sampler,
                "osu-beatmap-preview scene resource bind group",
            );
            self.textures.insert(
                key,
                CachedTexture {
                    _texture: texture,
                    bind_group,
                    image: Arc::clone(image),
                    last_used: frames_seen,
                },
            );
        }
        let mut bytes: usize = self
            .textures
            .values()
            .map(|cached| cached.image.data.len())
            .sum();
        let mut entries = self.textures.len();
        if bytes > TEXTURE_CACHE_BYTES || entries > TEXTURE_CACHE_ENTRIES {
            let mut idle: Vec<_> = self
                .textures
                .iter()
                .filter(|(_, cached)| cached.last_used != frames_seen)
                .map(|(&key, cached)| (key, cached.last_used, cached.image.data.len()))
                .collect();
            idle.sort_unstable_by_key(|(_, last_used, _)| *last_used);
            for (key, _, size) in idle {
                if bytes <= TEXTURE_CACHE_BYTES && entries <= TEXTURE_CACHE_ENTRIES {
                    break;
                }
                self.textures.remove(&key);
                bytes -= size;
                entries -= 1;
            }
        }
        Ok(uploads)
    }
}

fn create_target(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    sample_count: u32,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage,
        view_formats: &[],
    })
}

fn create_scene_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    sample_count: u32,
    spec: PipelineSpec<'_>,
) -> wgpu::RenderPipeline {
    let PipelineSpec {
        fragment_entry,
        stencil_mode,
        additive,
        label,
    } = spec;
    let (compare, pass_op, write_mask, color_write_mask) = match stencil_mode {
        StencilMode::Keep => (
            wgpu::CompareFunction::Always,
            wgpu::StencilOperation::Keep,
            0,
            wgpu::ColorWrites::ALL,
        ),
        StencilMode::LegacyDepth => (
            wgpu::CompareFunction::Always,
            wgpu::StencilOperation::Keep,
            0,
            wgpu::ColorWrites::empty(),
        ),
        StencilMode::Coverage => (
            wgpu::CompareFunction::NotEqual,
            wgpu::StencilOperation::Replace,
            0xff,
            wgpu::ColorWrites::empty(),
        ),
        StencilMode::Color | StencilMode::LegacyColor => (
            wgpu::CompareFunction::Equal,
            wgpu::StencilOperation::IncrementClamp,
            0xff,
            wgpu::ColorWrites::ALL,
        ),
    };
    let legacy = matches!(
        stencil_mode,
        StencilMode::LegacyDepth | StencilMode::LegacyColor
    );
    let mut buffer = GpuVertex::layout();
    if legacy {
        const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Float32
        ];
        buffer.attributes = &ATTRIBUTES;
    }
    let stencil_face = wgpu::StencilFaceState {
        compare,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if legacy {
                "legacy_vertex"
            } else {
                "scene_vertex"
            }),
            compilation_options: Default::default(),
            buffers: &[buffer],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            depth_write_enabled: Some(stencil_mode == StencilMode::LegacyDepth),
            depth_compare: Some(match stencil_mode {
                StencilMode::LegacyDepth => wgpu::CompareFunction::Less,
                StencilMode::LegacyColor => wgpu::CompareFunction::Equal,
                _ => wgpu::CompareFunction::Always,
            }),
            stencil: wgpu::StencilState {
                front: stencil_face,
                back: stencil_face,
                read_mask: 0xff,
                write_mask,
            },
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment_entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: TARGET_FORMAT,
                // 常规混合是预乘 alpha 的 src-over；加色混合（故事板 `P,,A`，
                // osu! 的 (SrcAlpha, One)）对预乘源就是 dst += src。
                blend: Some(if additive {
                    wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }
                } else {
                    wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }
                }),
                write_mask: color_write_mask,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_resolve_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("osu-beatmap-preview straight alpha resolve pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("resolve_vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("resolve_fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: TARGET_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_texture_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    label: &str,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn build_batches(
    scene: &FrameScene,
    target_width: u32,
    target_height: u32,
) -> Result<Vec<DrawBatch>> {
    let offset = [
        target_width.saturating_sub(scene.width()) as f32 / 2.0,
        target_height.saturating_sub(scene.height()) as f32 / 2.0,
    ];
    let mut clips = vec![SceneRect {
        x: 0.0,
        y: 0.0,
        width: scene.width() as f32,
        height: scene.height() as f32,
    }];
    let mut batches = Vec::new();
    for command in scene.commands.iter() {
        match command {
            DrawCommand::PushClip(rect) => {
                let parent = *clips.last().expect("裁剪栈始终保留场景边界");
                clips.push(intersection(parent, *rect));
            }
            DrawCommand::PopClip => {
                if clips.len() == 1 {
                    return Err(PreviewError::render(
                        "frame scene clip stack underflow".to_string(),
                    ));
                }
                clips.pop();
            }
            DrawCommand::Sprite {
                resource,
                destination,
                alpha,
            } => {
                let image = scene.resources.get(resource).ok_or_else(|| {
                    PreviewError::render(format!("frame scene resource {} is missing", resource.0))
                })?;
                push_textured_rect(
                    &mut batches,
                    BatchKind::Sprite(ResourceKey::new(*resource, image)),
                    scissor(
                        *clips.last().expect("裁剪栈始终非空"),
                        offset,
                        target_width,
                        target_height,
                    ),
                    *destination,
                    [1.0, 1.0, 1.0, alpha.clamp(0.0, 1.0)],
                    offset,
                    target_width,
                    target_height,
                );
            }
            DrawCommand::TransformedSprite {
                resource,
                position: sprite_position,
                origin,
                size,
                rotation,
                color,
                additive,
            } => {
                let image = scene.resources.get(resource).ok_or_else(|| {
                    PreviewError::render(format!("frame scene resource {} is missing", resource.0))
                })?;
                if color[3] == 0 || size[0] == 0.0 || size[1] == 0.0 {
                    continue;
                }
                let (sin, cos) = rotation.sin_cos();
                // 四角 = 锚点 + 旋转(尺寸 × (uv - 原点))，uv 顺序与 quad 一致。
                let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(u, v)| {
                    let local = [(u - origin[0]) * size[0], (v - origin[1]) * size[1]];
                    [
                        sprite_position[0] + local[0] * cos - local[1] * sin,
                        sprite_position[1] + local[0] * sin + local[1] * cos,
                    ]
                });
                let positions =
                    corners.map(|corner| position(corner, offset, target_width, target_height));
                let kind = if *additive {
                    BatchKind::SpriteAdditive(ResourceKey::new(*resource, image))
                } else {
                    BatchKind::Sprite(ResourceKey::new(*resource, image))
                };
                push_batch(
                    &mut batches,
                    kind,
                    scissor(
                        *clips.last().expect("裁剪栈始终非空"),
                        offset,
                        target_width,
                        target_height,
                    ),
                    quad(
                        positions,
                        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                        color_f32(*color),
                    ),
                );
            }
            DrawCommand::ExternalSprite {
                slot,
                destination,
                alpha,
            } => {
                push_textured_rect(
                    &mut batches,
                    BatchKind::ExternalSprite(*slot),
                    scissor(
                        *clips.last().expect("裁剪栈始终非空"),
                        offset,
                        target_width,
                        target_height,
                    ),
                    *destination,
                    [1.0, 1.0, 1.0, alpha.clamp(0.0, 1.0)],
                    offset,
                    target_width,
                    target_height,
                );
            }
            DrawCommand::Glyph {
                resource,
                destination,
                color,
            } => {
                let image = scene.resources.get(resource).ok_or_else(|| {
                    PreviewError::render(format!("frame scene glyph {} is missing", resource.0))
                })?;
                push_textured_rect(
                    &mut batches,
                    BatchKind::Glyph(ResourceKey::new(*resource, image)),
                    scissor(
                        *clips.last().expect("裁剪栈始终非空"),
                        offset,
                        target_width,
                        target_height,
                    ),
                    *destination,
                    color_f32(*color),
                    offset,
                    target_width,
                    target_height,
                );
            }
            DrawCommand::Rectangle { rect, color } => push_rectangle(
                &mut batches,
                current_scissor(&clips, offset, target_width, target_height),
                *rect,
                *color,
                offset,
                target_width,
                target_height,
            ),
            DrawCommand::Circle {
                center,
                radius,
                color,
            } => push_circle(
                &mut batches,
                current_scissor(&clips, offset, target_width, target_height),
                *center,
                *radius,
                *color,
                offset,
                target_width,
                target_height,
            ),
            DrawCommand::Ring {
                center,
                radius,
                thickness,
                color,
            } => push_ring(
                &mut batches,
                current_scissor(&clips, offset, target_width, target_height),
                *center,
                *radius,
                *thickness,
                *color,
                offset,
                target_width,
                target_height,
            ),
            DrawCommand::Line {
                from,
                to,
                thickness,
                color,
            } => push_line(
                &mut batches,
                current_scissor(&clips, offset, target_width, target_height),
                *from,
                *to,
                *thickness,
                *color,
                offset,
                target_width,
                target_height,
                false,
            ),
            DrawCommand::SliderMesh {
                vertices,
                thickness,
                inner_thickness,
                border,
                body,
                legacy,
            } => {
                let clip = current_scissor(&clips, offset, target_width, target_height);
                if *legacy {
                    if *thickness > 0.0 && border[3] != 0 && clip[2] != 0 && clip[3] != 0 {
                        let mesh = legacy_mesh(
                            vertices,
                            *thickness,
                            *inner_thickness,
                            *border,
                            *body,
                            offset,
                            target_width,
                            target_height,
                        );
                        push_slider_passes(
                            &mut batches,
                            clip,
                            mesh,
                            BatchKind::LegacyDepth,
                            BatchKind::LegacyColor,
                        );
                    }
                    continue;
                }
                push_slider_layer(
                    &mut batches,
                    clip,
                    vertices,
                    *thickness,
                    *border,
                    offset,
                    target_width,
                    target_height,
                    BatchKind::SliderBorderCoverage,
                    BatchKind::SliderBorderColor,
                );
                push_slider_layer(
                    &mut batches,
                    clip,
                    vertices,
                    *inner_thickness,
                    *body,
                    offset,
                    target_width,
                    target_height,
                    BatchKind::SliderBodyCoverage,
                    BatchKind::SliderBodyColor,
                );
            }
        }
    }
    if clips.len() != 1 {
        return Err(PreviewError::render(
            "frame scene clip stack is unbalanced".to_string(),
        ));
    }
    Ok(batches)
}

fn current_scissor(clips: &[SceneRect], offset: [f32; 2], width: u32, height: u32) -> [u32; 4] {
    scissor(
        *clips.last().expect("裁剪栈始终非空"),
        offset,
        width,
        height,
    )
}

// 该函数只负责把一个纹理矩形转换为 GPU 批次；参数分别对应绘制状态、几何体和目标尺寸，
// 保持拆开可避免在每个调用点构造短生命周期的临时配置对象。
#[allow(clippy::too_many_arguments)]
fn push_textured_rect(
    batches: &mut Vec<DrawBatch>,
    kind: BatchKind,
    scissor: [u32; 4],
    rect: SceneRect,
    color: [f32; 4],
    offset: [f32; 2],
    width: u32,
    height: u32,
) {
    if rect.width <= 0.0 || rect.height <= 0.0 || color[3] <= 0.0 {
        return;
    }
    let positions = rect_positions(rect, offset, width, height);
    push_batch(
        batches,
        kind,
        scissor,
        quad(
            positions,
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            color,
        ),
    );
}

fn push_rectangle(
    batches: &mut Vec<DrawBatch>,
    scissor: [u32; 4],
    rect: SceneRect,
    color: Rgba,
    offset: [f32; 2],
    width: u32,
    height: u32,
) {
    if rect.width <= 0.0 || rect.height <= 0.0 || color[3] == 0 {
        return;
    }
    push_batch(
        batches,
        BatchKind::Solid,
        scissor,
        quad(
            rect_positions(rect, offset, width, height),
            [[0.0; 2]; 4],
            color_f32(color),
        ),
    );
}

#[allow(clippy::too_many_arguments)]
fn push_circle(
    batches: &mut Vec<DrawBatch>,
    scissor: [u32; 4],
    center: [f32; 2],
    radius: f32,
    color: Rgba,
    offset: [f32; 2],
    width: u32,
    height: u32,
) {
    if radius <= 0.0 || color[3] == 0 {
        return;
    }
    let segments = circle_segments(radius);
    let mut vertices = Vec::with_capacity(segments * 3);
    let center_vertex = vertex(center, [0.0; 2], color_f32(color), offset, width, height);
    for index in 0..segments {
        let first = radial_point(center, radius, index, segments);
        let second = radial_point(center, radius, index + 1, segments);
        vertices.extend_from_slice(&[
            center_vertex,
            vertex(first, [0.0; 2], color_f32(color), offset, width, height),
            vertex(second, [0.0; 2], color_f32(color), offset, width, height),
        ]);
    }
    push_batch(batches, BatchKind::Solid, scissor, vertices);
}

#[allow(clippy::too_many_arguments)]
fn push_ring(
    batches: &mut Vec<DrawBatch>,
    scissor: [u32; 4],
    center: [f32; 2],
    outer_radius: f32,
    thickness: f32,
    color: Rgba,
    offset: [f32; 2],
    width: u32,
    height: u32,
) {
    if outer_radius <= 0.0 || thickness <= 0.0 || color[3] == 0 {
        return;
    }
    let inner_radius = (outer_radius - thickness).max(0.0);
    if inner_radius == 0.0 {
        push_circle(
            batches,
            scissor,
            center,
            outer_radius,
            color,
            offset,
            width,
            height,
        );
        return;
    }
    let segments = circle_segments(outer_radius);
    let color = color_f32(color);
    let mut vertices = Vec::with_capacity(segments * 6);
    for index in 0..segments {
        let outer_a = vertex(
            radial_point(center, outer_radius, index, segments),
            [0.0; 2],
            color,
            offset,
            width,
            height,
        );
        let outer_b = vertex(
            radial_point(center, outer_radius, index + 1, segments),
            [0.0; 2],
            color,
            offset,
            width,
            height,
        );
        let inner_a = vertex(
            radial_point(center, inner_radius, index, segments),
            [0.0; 2],
            color,
            offset,
            width,
            height,
        );
        let inner_b = vertex(
            radial_point(center, inner_radius, index + 1, segments),
            [0.0; 2],
            color,
            offset,
            width,
            height,
        );
        vertices.extend_from_slice(&[outer_a, outer_b, inner_b, outer_a, inner_b, inner_a]);
    }
    push_batch(batches, BatchKind::Solid, scissor, vertices);
}

#[allow(clippy::too_many_arguments)]
fn push_line(
    batches: &mut Vec<DrawBatch>,
    scissor: [u32; 4],
    from: [f32; 2],
    to: [f32; 2],
    thickness: f32,
    color: Rgba,
    offset: [f32; 2],
    width: u32,
    height: u32,
    round_caps: bool,
) {
    if thickness <= 0.0 || color[3] == 0 {
        return;
    }
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let length = dx.hypot(dy);
    if length <= f32::EPSILON {
        if round_caps {
            push_circle(
                batches,
                scissor,
                from,
                thickness / 2.0,
                color,
                offset,
                width,
                height,
            );
        }
        return;
    }
    let scale = thickness / (2.0 * length);
    let perpendicular = [-dy * scale, dx * scale];
    let points = [
        [from[0] + perpendicular[0], from[1] + perpendicular[1]],
        [to[0] + perpendicular[0], to[1] + perpendicular[1]],
        [to[0] - perpendicular[0], to[1] - perpendicular[1]],
        [from[0] - perpendicular[0], from[1] - perpendicular[1]],
    ];
    let positions = points.map(|point| position(point, offset, width, height));
    push_batch(
        batches,
        BatchKind::Solid,
        scissor,
        quad(positions, [[0.0; 2]; 4], color_f32(color)),
    );
    if round_caps {
        push_circle(
            batches,
            scissor,
            from,
            thickness / 2.0,
            color,
            offset,
            width,
            height,
        );
        push_circle(
            batches,
            scissor,
            to,
            thickness / 2.0,
            color,
            offset,
            width,
            height,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_slider_layer(
    batches: &mut Vec<DrawBatch>,
    scissor: [u32; 4],
    points: &[[f32; 2]],
    thickness: f32,
    color: Rgba,
    offset: [f32; 2],
    width: u32,
    height: u32,
    coverage_kind: BatchKind,
    color_kind: BatchKind,
) {
    if points.is_empty() || thickness <= 0.0 || color[3] == 0 || scissor[2] == 0 || scissor[3] == 0
    {
        return;
    }
    let mut path = Vec::with_capacity(points.len());
    for &point in points {
        if path
            .last()
            .is_none_or(|last: &[f32; 2]| (point[0] - last[0]).hypot(point[1] - last[1]) > 1e-4)
        {
            path.push(point);
        }
    }
    let mut vertices = Vec::new();
    let rgba = color_f32(color);
    for segment in path.windows(2) {
        let from = segment[0];
        let to = segment[1];
        let dx = to[0] - from[0];
        let dy = to[1] - from[1];
        let length = dx.hypot(dy);
        if length <= f32::EPSILON {
            continue;
        }
        let scale = thickness / (2.0 * length);
        let normal = [-dy * scale, dx * scale];
        let quad_points = [
            [from[0] + normal[0], from[1] + normal[1]],
            [to[0] + normal[0], to[1] + normal[1]],
            [to[0] - normal[0], to[1] - normal[1]],
            [from[0] - normal[0], from[1] - normal[1]],
        ];
        let positions =
            quad_points.map(|point| vertex(point, [0.0; 2], rgba, offset, width, height));
        vertices.extend_from_slice(&[
            positions[0],
            positions[1],
            positions[2],
            positions[0],
            positions[2],
            positions[3],
        ]);
    }
    // 圆形连接头和端帽保留 CPU 的 round join 外观；stencil coverage pass 会将重叠区域去重。
    let segments = circle_segments(thickness / 2.0);
    let unit_circle: Vec<_> = (0..=segments)
        .map(|index| radial_point([0.0; 2], 1.0, index, segments))
        .collect();
    for &center in &path {
        let center_vertex = vertex(center, [0.0; 2], rgba, offset, width, height);
        for index in 0..segments {
            vertices.extend_from_slice(&[
                center_vertex,
                vertex(
                    [
                        center[0] + unit_circle[index][0] * thickness / 2.0,
                        center[1] + unit_circle[index][1] * thickness / 2.0,
                    ],
                    [0.0; 2],
                    rgba,
                    offset,
                    width,
                    height,
                ),
                vertex(
                    [
                        center[0] + unit_circle[index + 1][0] * thickness / 2.0,
                        center[1] + unit_circle[index + 1][1] * thickness / 2.0,
                    ],
                    [0.0; 2],
                    rgba,
                    offset,
                    width,
                    height,
                ),
            ]);
        }
    }
    push_slider_passes(batches, scissor, vertices, coverage_kind, color_kind);
}

#[allow(clippy::too_many_arguments)]
fn legacy_mesh(
    points: &[[f32; 2]],
    thickness: f32,
    inner_thickness: f32,
    border: Rgba,
    body: Rgba,
    offset: [f32; 2],
    width: u32,
    height: u32,
) -> Vec<GpuVertex> {
    // 复用颜色槽的 16 字节, Legacy 管线按两个 Unorm8x4 和内外径比读取.
    let style = [
        f32::from_ne_bytes(border),
        f32::from_ne_bytes(body),
        (inner_thickness / thickness).clamp(0.0, 1.0),
        0.0,
    ];
    let radius = thickness * 0.5 * (64.0 / 59.0);
    let mut vertices = Vec::with_capacity(points.len() * 12);
    let mut emit = |corners: [[f32; 2]; 4], local: [[f32; 2]; 4]| {
        let positions = corners.map(|point| position(point, offset, width, height));
        vertices.extend([0, 1, 2, 0, 2, 3].map(|i| GpuVertex {
            position: positions[i],
            uv: local[i],
            color: style,
        }));
    };
    let mut previous: Option<[f32; 2]> = None;
    for &[x, y] in points {
        if let Some([px, py]) = previous {
            let dx = x - px;
            let dy = y - py;
            let length = dx.hypot(dy);
            if length <= 1e-4 {
                continue;
            }
            let nx = -dy * radius / length;
            let ny = dx * radius / length;
            emit(
                [
                    [px + nx, py + ny],
                    [x + nx, y + ny],
                    [x - nx, y - ny],
                    [px - nx, py - ny],
                ],
                [[1.0, 0.0], [1.0, 0.0], [-1.0, 0.0], [-1.0, 0.0]],
            );
        }
        let local = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        emit(local.map(|[u, v]| [x + radius * u, y + radius * v]), local);
        previous = Some([x, y]);
    }
    vertices
}

fn push_slider_passes(
    batches: &mut Vec<DrawBatch>,
    scissor: [u32; 4],
    vertices: Vec<GpuVertex>,
    coverage_kind: BatchKind,
    color_kind: BatchKind,
) {
    if vertices.is_empty() {
        return;
    }
    // 两遍绘制共用同一份几何与上传区间.
    let vertices = Arc::new(vertices);
    batches.push(DrawBatch {
        kind: coverage_kind,
        scissor,
        vertices: Arc::clone(&vertices),
    });
    batches.push(DrawBatch {
        kind: color_kind,
        scissor,
        vertices,
    });
}

fn push_batch(
    batches: &mut Vec<DrawBatch>,
    kind: BatchKind,
    scissor: [u32; 4],
    vertices: Vec<GpuVertex>,
) {
    if vertices.is_empty() || scissor[2] == 0 || scissor[3] == 0 {
        return;
    }
    if let Some(last) = batches.last_mut() {
        if last.kind == kind && last.scissor == scissor {
            Arc::make_mut(&mut last.vertices).extend(vertices);
            return;
        }
    }
    batches.push(DrawBatch {
        kind,
        scissor,
        vertices: Arc::new(vertices),
    });
}

fn upload_batches(batches: Vec<DrawBatch>) -> (Vec<GpuVertex>, Vec<UploadedBatch>) {
    let count = batches
        .iter()
        .enumerate()
        .filter(|(index, batch)| {
            *index == 0 || !Arc::ptr_eq(&batches[index - 1].vertices, &batch.vertices)
        })
        .map(|(_, batch)| batch.vertices.len())
        .sum();
    let mut previous: Option<Arc<Vec<GpuVertex>>> = None;
    let mut vertices = Vec::with_capacity(count);
    let mut uploaded: Vec<UploadedBatch> = Vec::with_capacity(batches.len());
    for batch in batches {
        let range = if previous
            .as_ref()
            .is_some_and(|last| Arc::ptr_eq(last, &batch.vertices))
        {
            uploaded.last().unwrap().vertices.clone()
        } else {
            let start = vertices.len() as u32;
            vertices.extend(batch.vertices.iter().copied());
            start..vertices.len() as u32
        };
        previous = Some(batch.vertices);
        uploaded.push(UploadedBatch {
            kind: batch.kind,
            scissor: batch.scissor,
            vertices: range,
        });
    }
    (vertices, uploaded)
}

fn stencil_reference(kind: BatchKind) -> u8 {
    match kind {
        BatchKind::SliderBorderCoverage | BatchKind::SliderBorderColor => 1,
        BatchKind::SliderBodyCoverage | BatchKind::SliderBodyColor => 3,
        _ => 0,
    }
}

fn rect_positions(rect: SceneRect, offset: [f32; 2], width: u32, height: u32) -> [[f32; 2]; 4] {
    [
        position([rect.x, rect.y], offset, width, height),
        position([rect.x + rect.width, rect.y], offset, width, height),
        position(
            [rect.x + rect.width, rect.y + rect.height],
            offset,
            width,
            height,
        ),
        position([rect.x, rect.y + rect.height], offset, width, height),
    ]
}

fn quad(positions: [[f32; 2]; 4], uv: [[f32; 2]; 4], color: [f32; 4]) -> Vec<GpuVertex> {
    [0, 1, 2, 0, 2, 3]
        .map(|index| GpuVertex {
            position: positions[index],
            uv: uv[index],
            color,
        })
        .to_vec()
}

fn vertex(
    point: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    offset: [f32; 2],
    width: u32,
    height: u32,
) -> GpuVertex {
    GpuVertex {
        position: position(point, offset, width, height),
        uv,
        color,
    }
}

fn position(point: [f32; 2], offset: [f32; 2], width: u32, height: u32) -> [f32; 2] {
    [
        (point[0] + offset[0]) * 2.0 / width as f32 - 1.0,
        1.0 - (point[1] + offset[1]) * 2.0 / height as f32,
    ]
}

fn color_f32(color: Rgba) -> [f32; 4] {
    color.map(|channel| channel as f32 / 255.0)
}

fn radial_point(center: [f32; 2], radius: f32, index: usize, segments: usize) -> [f32; 2] {
    let angle = index as f32 * TAU / segments as f32;
    [
        center[0] + angle.cos() * radius,
        center[1] + angle.sin() * radius,
    ]
}

fn circle_segments(radius: f32) -> usize {
    (radius * 2.0).ceil().clamp(24.0, 192.0) as usize
}

fn intersection(left: SceneRect, right: SceneRect) -> SceneRect {
    let x = left.x.max(right.x);
    let y = left.y.max(right.y);
    let right_edge = (left.x + left.width).min(right.x + right.width);
    let bottom_edge = (left.y + left.height).min(right.y + right.height);
    SceneRect {
        x,
        y,
        width: (right_edge - x).max(0.0),
        height: (bottom_edge - y).max(0.0),
    }
}

fn scissor(rect: SceneRect, offset: [f32; 2], width: u32, height: u32) -> [u32; 4] {
    let left = (rect.x + offset[0]).round().clamp(0.0, width as f32) as u32;
    let top = (rect.y + offset[1]).round().clamp(0.0, height as f32) as u32;
    let right = (rect.x + rect.width + offset[0])
        .round()
        .clamp(left as f32, width as f32) as u32;
    let bottom = (rect.y + rect.height + offset[1])
        .round()
        .clamp(top as f32, height as f32) as u32;
    [left, top, right - left, bottom - top]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use osu_beatmap_preview_core::render::scene::{ResourceId, SceneSize};

    #[test]
    #[ignore = "需要本机可用的 WGPU 适配器"]
    fn texture_cache_reuses_animation_frames_and_evicts_old_entries() {
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let adapter = instance.request_adapter(&Default::default()).await.unwrap();
            let (device, queue) = adapter.request_device(&Default::default()).await.unwrap();
            let mut renderer = SceneRasterizer::new(&device, 100, 50, 1);
            let image = Arc::new(Img::new(1, 1, [255; 4]));
            let mut frame = scene(vec![]);
            frame.resources = Arc::new(BTreeMap::from([(ResourceId(0), Arc::clone(&image))]));
            assert_eq!(
                renderer.prepare_textures(&device, &queue, &frame).unwrap(),
                1
            );
            for _ in 0..40 {
                renderer
                    .prepare_textures(&device, &queue, &scene(vec![]))
                    .unwrap();
            }
            assert_eq!(
                renderer.prepare_textures(&device, &queue, &frame).unwrap(),
                0
            );
            for _ in 0..TEXTURE_CACHE_ENTRIES {
                frame.resources = Arc::new(BTreeMap::from([(
                    ResourceId(0),
                    Arc::new(Img::new(1, 1, [0; 4])),
                )]));
                renderer.prepare_textures(&device, &queue, &frame).unwrap();
            }
            assert_eq!(renderer.textures.len(), TEXTURE_CACHE_ENTRIES);
            assert!(!renderer
                .textures
                .contains_key(&ResourceKey::new(ResourceId(0), &image)));
            let current = frame.resources.get(&ResourceId(0)).unwrap();
            assert!(renderer
                .textures
                .contains_key(&ResourceKey::new(ResourceId(0), current)));
        });
    }

    fn scene(commands: Vec<DrawCommand>) -> FrameScene {
        FrameScene {
            size: SceneSize {
                width: 100,
                height: 50,
            },
            absolute_time_ms: 0,
            commands: commands.into(),
            resources: Arc::new(BTreeMap::new()),
        }
    }

    /// 相邻同类命令会合并，且场景在目标中居中。
    #[test]
    fn adjacent_batches_merge_and_scene_is_centered() {
        let scene = scene(vec![
            DrawCommand::Rectangle {
                rect: SceneRect {
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                },
                color: [255, 0, 0, 255],
            },
            DrawCommand::Rectangle {
                rect: SceneRect {
                    x: 10.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                },
                color: [0, 255, 0, 255],
            },
        ]);
        let batches = build_batches(&scene, 200, 100).unwrap();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].vertices.len(), 12);
        assert_eq!(batches[0].scissor, [50, 25, 100, 50]);
        assert_eq!(batches[0].vertices[0].position, [-0.5, 0.5]);
    }

    /// 裁剪栈错误会在提交 GPU 前被拒绝。
    #[test]
    fn clip_stack_errors_are_rejected_before_submit() {
        let underflow = scene(vec![DrawCommand::PopClip]);
        assert!(build_batches(&underflow, 100, 50).is_err());
        let unbalanced = scene(vec![DrawCommand::PushClip(SceneRect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        })]);
        assert!(build_batches(&unbalanced, 100, 50).is_err());
    }

    /// 滑条网格生成两层圆角覆盖的并集。
    #[test]
    fn slider_mesh_generates_two_rounded_coverage_layers() {
        let points: Arc<[[f32; 2]]> = Arc::from([[10.0, 10.0], [40.0, 10.0], [40.0, 30.0]]);
        let scene = scene(vec![DrawCommand::SliderMesh {
            vertices: points,
            thickness: 12.0,
            legacy: false,
            inner_thickness: 9.6,
            border: [0, 0, 0, 255],
            body: [255, 0, 0, 255],
        }]);
        let batches = build_batches(&scene, 100, 50).unwrap();
        assert_eq!(batches.len(), 4);
        assert_eq!(batches[0].kind, BatchKind::SliderBorderCoverage);
        assert_eq!(batches[1].kind, BatchKind::SliderBorderColor);
        assert_eq!(batches[2].kind, BatchKind::SliderBodyCoverage);
        assert_eq!(batches[3].kind, BatchKind::SliderBodyColor);
        assert_eq!(batches[0].vertices.len(), batches[1].vertices.len());
        assert_eq!(batches[2].vertices.len(), batches[3].vertices.len());
        assert_eq!(stencil_reference(batches[0].kind), 1);
        assert_eq!(stencil_reference(batches[2].kind), 3);
        let expected = batches[0].vertices.len() + batches[2].vertices.len();
        let (vertices, uploaded) = upload_batches(batches);
        assert_eq!(vertices.len(), expected);
        assert_eq!(uploaded[0].vertices, uploaded[1].vertices);
        assert_eq!(uploaded[2].vertices, uploaded[3].vertices);
        assert!(uploaded[0].vertices.end <= uploaded[2].vertices.start);
    }

    /// 资源键只认图像实例：换图换键，同一张图跨帧（编号可变）复用同一键。
    #[test]
    fn resource_key_tracks_image_instance_only() {
        let first = Arc::new(Img::new(1, 1, [0, 0, 0, 0]));
        let second = Arc::new(Img::new(1, 1, [0, 0, 0, 0]));
        assert_ne!(
            ResourceKey::new(ResourceId(1), &first),
            ResourceKey::new(ResourceId(1), &second)
        );
        assert_eq!(
            ResourceKey::new(ResourceId(1), &first),
            ResourceKey::new(ResourceId(1), &first)
        );
        // 同一张图换编号仍命中同一键：场景编号每帧重排（可见精灵集合一变就整体
        // 平移），键若含编号会让故事板这类大贴图逐帧重传、帧率崩掉。
        assert_eq!(
            ResourceKey::new(ResourceId(1), &first),
            ResourceKey::new(ResourceId(9), &first)
        );
    }

    /// 缓存命中要求同一个图像实例。
    #[test]
    fn cache_hit_requires_same_image_instance() {
        let cached = Arc::new(Img::new(1, 1, [0, 0, 0, 0]));
        let same = Arc::clone(&cached);
        let other = Arc::new(Img::new(1, 1, [0, 0, 0, 0]));
        assert!(is_cache_hit(Some(&cached), &same));
        assert!(!is_cache_hit(Some(&cached), &other));
        assert!(!is_cache_hit(None, &same));
    }

    /// 缓存持有图像后，同号新图不会复用旧地址。
    #[test]
    fn cached_image_is_not_reused_for_same_id_new_image() {
        // 模拟早期帧的 0 号资源（时间标签）被缓存，缓存条目连同纹理持有它。
        let label = Arc::new(Img::new(4, 2, [0, 0, 0, 0]));
        let label_key = ResourceKey::new(ResourceId(0), &label);
        let cached = Arc::clone(&label);
        drop(label);
        // 之后到达的 0 号资源（谱面背景）必须落在别的地址上，否则会命中旧纹理。
        let background = Arc::new(Img::new(8, 4, [0, 0, 0, 0]));
        assert_ne!(label_key, ResourceKey::new(ResourceId(0), &background));
        assert_eq!(label_key, ResourceKey::new(ResourceId(0), &cached));
    }
}

//! 与具体后端无关的有序逐帧场景描述。

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::render::canvas::{Img, Rgba};
use crate::skin::{Skin, SkinSprite};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl SceneRect {
    pub(crate) fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Self {
            x,
            y,
            width: (self.x + self.width).min(other.x + other.width) - x,
            height: (self.y + self.height).min(other.y + other.height) - y,
        }
    }
}

/// 带组合变换的贴图绘制参数：几何与混合字段同 [`DrawCommand::TransformedSprite`]。
///
/// 打包成结构体，避免 [`FrameSceneBuilder::transformed_sprite`] 一长串参数传错位。
#[derive(Debug, Clone, Copy)]
pub struct SpriteSpec {
    pub position: [f32; 2],
    pub origin: [f32; 2],
    pub size: [f32; 2],
    pub rotation: f32,
    pub color: Rgba,
    pub additive: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum DrawCommand {
    PushClip(SceneRect),
    PopClip,
    Sprite {
        resource: ResourceId,
        destination: SceneRect,
        alpha: f32,
    },
    /// 变换精灵：按「锚点 + 尺寸 + 旋转」描述几何，供故事板这类带组合变换的贴图使用；
    /// CPU 与 WGPU 两条光栅路径按同一套几何语义实现。
    TransformedSprite {
        resource: ResourceId,
        /// 锚点位置（画布坐标）。
        position: [f32; 2],
        /// 原点在图像中的归一化偏移（0 / 0.5 / 1，已按翻转调整）。
        origin: [f32; 2],
        /// 缩放后的目标尺寸；负值表示翻转。
        size: [f32; 2],
        /// 顺时针旋转弧度。
        rotation: f32,
        /// 颜色调制（RGB）与不透明度（A）。
        color: Rgba,
        /// 加色混合（osu! 的 `P,,A`）。
        additive: bool,
    },
    /// 外部纹理精灵：纹理内容由渲染后端从外部源（如浏览器视频帧）直接拷入，
    /// 场景里只带槽位号——逐帧视频像素不进 CPU 内存。
    ExternalSprite {
        slot: u32,
        destination: SceneRect,
        alpha: f32,
    },
    Rectangle {
        rect: SceneRect,
        color: Rgba,
    },
    Circle {
        center: [f32; 2],
        radius: f32,
        color: Rgba,
    },
    Ring {
        center: [f32; 2],
        radius: f32,
        thickness: f32,
        color: Rgba,
    },
    /// 以外径为渐变范围，内径为零时绘制实心圆。
    GradientRing {
        center: [f32; 2],
        radius: f32,
        inner_radius: f32,
        colors: [Rgba; 2],
    },
    Line {
        from: [f32; 2],
        to: [f32; 2],
        thickness: f32,
        color: Rgba,
    },
    Glyph {
        resource: ResourceId,
        destination: SceneRect,
        color: Rgba,
    },
    SliderMesh {
        vertices: Arc<[[f32; 2]]>,
        thickness: f32,
        inner_thickness: f32,
        border: Rgba,
        body: Rgba,
        legacy: bool,
    },
}

/// 场景结构在各 crate 之间共享，调用方应优先把它交给渲染后端，避免自行改写命令顺序。
#[derive(Debug, Clone)]
pub struct FrameScene {
    pub size: SceneSize,
    pub absolute_time_ms: i64,
    pub commands: Arc<[DrawCommand]>,
    pub resources: Arc<BTreeMap<ResourceId, Arc<Img>>>,
}

pub struct FrameSceneBuilder {
    skin: Option<Arc<Skin>>,
    skin_clips: Vec<SceneRect>,
    size: SceneSize,
    absolute_time_ms: i64,
    commands: Vec<DrawCommand>,
    resources: BTreeMap<ResourceId, Arc<Img>>,
    resource_ids: HashMap<usize, ResourceId>,
    next_resource: u64,
}

impl FrameScene {
    pub fn new(size: SceneSize, absolute_time_ms: i64, commands: Vec<DrawCommand>) -> Self {
        Self {
            size,
            absolute_time_ms,
            commands: commands.into(),
            resources: Arc::new(BTreeMap::new()),
        }
    }

    pub fn clear(size: SceneSize, absolute_time_ms: i64, color: Rgba) -> Self {
        Self::new(
            size,
            absolute_time_ms,
            vec![DrawCommand::Rectangle {
                rect: SceneRect {
                    x: 0.0,
                    y: 0.0,
                    width: size.width as f32,
                    height: size.height as f32,
                },
                color,
            }],
        )
    }

    pub fn width(&self) -> u32 {
        self.size.width
    }

    pub fn height(&self) -> u32 {
        self.size.height
    }

    pub fn absolute_time_ms(&self) -> i64 {
        self.absolute_time_ms
    }

    /// 使用单张图像构造场景，适合宿主测试或简单的图像管线。
    pub fn from_image(image: Img, absolute_time_ms: i64) -> Self {
        let size = SceneSize {
            width: image.w,
            height: image.h,
        };
        let resource = ResourceId(0);
        let mut resources = BTreeMap::new();
        resources.insert(resource, Arc::new(image));
        Self {
            size,
            absolute_time_ms,
            commands: Arc::new([DrawCommand::Sprite {
                resource,
                destination: SceneRect {
                    x: 0.0,
                    y: 0.0,
                    width: size.width as f32,
                    height: size.height as f32,
                },
                alpha: 1.0,
            }]),
            resources: Arc::new(resources),
        }
    }
}

#[allow(dead_code)]
impl FrameSceneBuilder {
    pub fn new(width: u32, height: u32, absolute_time_ms: i64) -> Self {
        Self {
            skin: None,
            skin_clips: Vec::new(),
            size: SceneSize { width, height },
            absolute_time_ms,
            commands: Vec::new(),
            resources: BTreeMap::new(),
            resource_ids: HashMap::new(),
            next_resource: 0,
        }
    }

    pub(crate) fn with_skin(mut self, skin: Option<&Arc<Skin>>) -> Self {
        self.skin = skin.cloned();
        self
    }

    pub(crate) fn skin(&self) -> Option<&Arc<Skin>> {
        self.skin.as_ref()
    }

    pub(crate) fn skin_time_ms(&self) -> i64 {
        self.absolute_time_ms
    }

    fn skin_clip(&self) -> SceneRect {
        self.skin_clips.last().copied().unwrap_or(SceneRect {
            x: 0.0,
            y: 0.0,
            width: self.width() as f32,
            height: self.height() as f32,
        })
    }

    pub(crate) fn skin_sprite(&mut self, sprite: &SkinSprite, spec: SpriteSpec) {
        if !sprite.transparent && super::skin::visible(&spec, self.skin_clip()) {
            self.transformed_sprite(Arc::clone(&sprite.image), spec);
        }
    }

    pub(crate) fn skin_sprite_clipped(
        &mut self,
        sprite: &SkinSprite,
        spec: SpriteSpec,
        clip: SceneRect,
    ) {
        let clip = self.skin_clip().intersect(clip);
        if !sprite.transparent && super::skin::visible(&spec, clip) {
            self.push_clip(clip);
            if let Some(strips) = &sprite.strips {
                // 只有 Mania 主体允许超高贴图。按原图坐标分片，保留反向滚动时的有符号高度。
                let image = &sprite.image;
                let scale = spec.size[1] / image.h as f32;
                let start = spec.position[1] - spec.origin[1] * spec.size[1];
                for (index, strip) in strips.iter().enumerate() {
                    let y = index as u32 * crate::skin::STRIP_HEIGHT;
                    let end = (y + crate::skin::STRIP_HEIGHT).min(image.h);
                    let mut part = spec;
                    part.origin[1] = 0.0;
                    part.position[1] = start + y as f32 * scale;
                    part.size[1] = (end - y) as f32 * scale;
                    if super::skin::visible(&part, clip) {
                        let texture =
                            strip.get_or_init(|| Arc::new(image.crop(0, y, image.w, end)));
                        self.transformed_sprite(Arc::clone(texture), part);
                    }
                }
            } else {
                self.transformed_sprite(Arc::clone(&sprite.image), spec);
            }
            self.pop_clip();
        }
    }

    /// 画布宽度；绘制阶段需要据此把越界矩形夹回场景内。
    pub fn width(&self) -> u32 {
        self.size.width
    }

    /// 画布高度；与 [`Self::width`] 一起用于裁剪越界绘制。
    pub fn height(&self) -> u32 {
        self.size.height
    }

    pub fn rectangle(&mut self, rect: SceneRect, color: Rgba) {
        self.commands.push(DrawCommand::Rectangle { rect, color });
    }

    pub fn push_clip(&mut self, rect: SceneRect) {
        if self.skin.is_some() {
            self.skin_clips.push(self.skin_clip().intersect(rect));
        }
        self.commands.push(DrawCommand::PushClip(rect));
    }

    pub fn pop_clip(&mut self) {
        self.skin_clips.pop();
        self.commands.push(DrawCommand::PopClip);
    }

    pub fn circle(&mut self, center: [f32; 2], radius: f32, color: Rgba) {
        self.commands.push(DrawCommand::Circle {
            center,
            radius,
            color,
        });
    }

    pub fn ring(&mut self, center: [f32; 2], radius: f32, thickness: f32, color: Rgba) {
        self.commands.push(DrawCommand::Ring {
            center,
            radius,
            thickness,
            color,
        });
    }

    pub fn gradient_ring(
        &mut self,
        center: [f32; 2],
        radius: f32,
        inner_radius: f32,
        colors: [Rgba; 2],
    ) {
        self.commands.push(DrawCommand::GradientRing {
            center,
            radius,
            inner_radius,
            colors,
        });
    }

    pub fn line(&mut self, from: [f32; 2], to: [f32; 2], thickness: f32, color: Rgba) {
        self.commands.push(DrawCommand::Line {
            from,
            to,
            thickness,
            color,
        });
    }

    pub fn sprite(&mut self, image: Arc<Img>, destination: SceneRect, alpha: f32) {
        let resource = self.insert_resource(image);
        self.commands.push(DrawCommand::Sprite {
            resource,
            destination,
            alpha,
        });
    }

    /// 绘制带组合变换的贴图（旋转、缩放/翻转、颜色调制、加色混合）。
    pub fn transformed_sprite(&mut self, image: Arc<Img>, spec: SpriteSpec) {
        let resource = self.insert_resource(image);
        self.commands.push(DrawCommand::TransformedSprite {
            resource,
            position: spec.position,
            origin: spec.origin,
            size: spec.size,
            rotation: spec.rotation,
            color: spec.color,
            additive: spec.additive,
        });
    }

    /// 绘制外部纹理槽位（如浏览器视频帧）；纹理由渲染后端按槽位号填充。
    pub fn external_sprite(&mut self, slot: u32, destination: SceneRect, alpha: f32) {
        self.commands.push(DrawCommand::ExternalSprite {
            slot,
            destination,
            alpha,
        });
    }

    pub fn glyph(&mut self, image: Arc<Img>, destination: SceneRect, color: Rgba) {
        let resource = self.insert_resource(image);
        self.commands.push(DrawCommand::Glyph {
            resource,
            destination,
            color,
        });
    }

    pub fn slider_mesh(
        &mut self,
        vertices: Arc<[[f32; 2]]>,
        thickness: f32,
        inner_thickness: f32,
        border: Rgba,
        body: Rgba,
    ) {
        self.commands.push(DrawCommand::SliderMesh {
            vertices,
            thickness,
            inner_thickness,
            border,
            body,
            legacy: self
                .skin
                .as_ref()
                .is_some_and(|skin| skin.uses_legacy_slider()),
        });
    }

    pub fn append(&mut self, scene: &FrameScene, offset: [f32; 2]) {
        self.append_scaled(scene, offset, 1.0);
    }

    pub fn append_scaled(&mut self, scene: &FrameScene, offset: [f32; 2], scale: f32) {
        assert!(scale.is_finite() && scale > 0.0, "场景缩放必须为正有限数");
        let remapped = scene
            .resources
            .iter()
            .map(|(&source, image)| (source, self.insert_resource(Arc::clone(image))))
            .collect::<BTreeMap<_, _>>();
        for command in scene.commands.iter() {
            self.commands
                .push(transform_command(command, &remapped, offset, scale));
        }
    }

    pub fn finish(self) -> FrameScene {
        FrameScene {
            size: self.size,
            absolute_time_ms: self.absolute_time_ms,
            commands: self.commands.into(),
            resources: Arc::new(self.resources),
        }
    }

    fn insert_resource(&mut self, image: Arc<Img>) -> ResourceId {
        // 同一贴图可能被数千个故事板粒子引用。资源表持有 Arc，构建期间地址
        // 不会复用；只登记一次可避免重复排序、合并映射和纹理缓存查询。
        let identity = Arc::as_ptr(&image) as usize;
        if let Some(&resource) = self.resource_ids.get(&identity) {
            return resource;
        }
        let resource = ResourceId(self.next_resource);
        self.next_resource = self
            .next_resource
            .checked_add(1)
            .expect("单帧资源编号不会耗尽 u64");
        self.resources.insert(resource, image);
        self.resource_ids.insert(identity, resource);
        resource
    }
}

fn transform_command(
    command: &DrawCommand,
    resources: &BTreeMap<ResourceId, ResourceId>,
    offset: [f32; 2],
    scale: f32,
) -> DrawCommand {
    let rect = |rect: SceneRect| SceneRect {
        x: rect.x * scale + offset[0],
        y: rect.y * scale + offset[1],
        width: rect.width * scale,
        height: rect.height * scale,
    };
    let point = |point: [f32; 2]| [point[0] * scale + offset[0], point[1] * scale + offset[1]];
    match command {
        DrawCommand::PushClip(value) => DrawCommand::PushClip(rect(*value)),
        DrawCommand::PopClip => DrawCommand::PopClip,
        DrawCommand::Sprite {
            resource,
            destination,
            alpha,
        } => DrawCommand::Sprite {
            resource: resources[resource],
            destination: rect(*destination),
            alpha: *alpha,
        },
        // 均匀缩放不改变旋转角与原点比例；尺寸按同样倍率缩放（负值=翻转保留符号）。
        DrawCommand::TransformedSprite {
            resource,
            position,
            origin,
            size,
            rotation,
            color,
            additive,
        } => DrawCommand::TransformedSprite {
            resource: resources[resource],
            position: point(*position),
            origin: *origin,
            size: [size[0] * scale, size[1] * scale],
            rotation: *rotation,
            color: *color,
            additive: *additive,
        },
        DrawCommand::ExternalSprite {
            slot,
            destination,
            alpha,
        } => DrawCommand::ExternalSprite {
            slot: *slot,
            destination: rect(*destination),
            alpha: *alpha,
        },
        DrawCommand::Rectangle { rect: value, color } => DrawCommand::Rectangle {
            rect: rect(*value),
            color: *color,
        },
        DrawCommand::Circle {
            center,
            radius,
            color,
        } => DrawCommand::Circle {
            center: point(*center),
            radius: *radius * scale,
            color: *color,
        },
        DrawCommand::Ring {
            center,
            radius,
            thickness,
            color,
        } => DrawCommand::Ring {
            center: point(*center),
            radius: *radius * scale,
            thickness: *thickness * scale,
            color: *color,
        },
        DrawCommand::GradientRing {
            center,
            radius,
            inner_radius,
            colors,
        } => DrawCommand::GradientRing {
            center: point(*center),
            radius: *radius * scale,
            inner_radius: *inner_radius * scale,
            colors: *colors,
        },
        DrawCommand::Line {
            from,
            to,
            thickness,
            color,
        } => DrawCommand::Line {
            from: point(*from),
            to: point(*to),
            thickness: *thickness * scale,
            color: *color,
        },
        DrawCommand::Glyph {
            resource,
            destination,
            color,
        } => DrawCommand::Glyph {
            resource: resources[resource],
            destination: rect(*destination),
            color: *color,
        },
        DrawCommand::SliderMesh {
            vertices,
            thickness,
            inner_thickness,
            border,
            body,
            legacy,
        } => DrawCommand::SliderMesh {
            vertices: if scale == 1.0 && offset == [0.0, 0.0] {
                Arc::clone(vertices)
            } else {
                vertices
                    .iter()
                    .map(|&vertex| point(vertex))
                    .collect::<Vec<_>>()
                    .into()
            },
            thickness: *thickness * scale,
            inner_thickness: *inner_thickness * scale,
            border: *border,
            body: *body,
            legacy: *legacy,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_sprites_and_merged_scenes_share_image_resources() {
        let image = Arc::new(Img::new(2, 2, [255; 4]));
        let mut builder = FrameSceneBuilder::new(10, 10, 0);
        let rect = SceneRect {
            x: 0.0,
            y: 0.0,
            width: 2.0,
            height: 2.0,
        };
        builder.sprite(Arc::clone(&image), rect, 1.0);
        builder.sprite(Arc::clone(&image), rect, 0.5);
        let source = builder.finish();
        let mut merged = FrameSceneBuilder::new(10, 10, 0);
        merged.append(&source, [0.0; 2]);
        merged.append(&source, [2.0; 2]);
        merged.sprite(Arc::new((*image).clone()), rect, 1.0);
        let scene = merged.finish();
        assert_eq!(scene.resources.len(), 2);
        for command in &scene.commands[..4] {
            assert!(matches!(
                command,
                DrawCommand::Sprite {
                    resource: ResourceId(0),
                    ..
                }
            ));
        }
        assert!(matches!(
            scene.commands[4],
            DrawCommand::Sprite {
                resource: ResourceId(1),
                ..
            }
        ));
    }

    #[test]
    fn slider_transform_reuses_only_unchanged_geometry() {
        let vertices: Arc<[[f32; 2]]> = Arc::from([[1.0, 2.0], [3.0, 4.0]]);
        let command = DrawCommand::SliderMesh {
            vertices: Arc::clone(&vertices),
            thickness: 3.0,
            inner_thickness: 2.0,
            border: [0; 4],
            body: [255; 4],
            legacy: false,
        };
        for (scale, offset) in [(1.0, [0.0, 0.0]), (1.5, [2.0, 3.0])] {
            let DrawCommand::SliderMesh {
                vertices: result,
                thickness,
                ..
            } = transform_command(&command, &BTreeMap::new(), offset, scale)
            else {
                unreachable!()
            };
            assert_eq!(Arc::ptr_eq(&vertices, &result), scale == 1.0);
            assert_eq!(thickness, 3.0 * scale);
            for (source, target) in vertices.iter().zip(result.iter()) {
                assert_eq!(
                    *target,
                    [source[0] * scale + offset[0], source[1] * scale + offset[1]]
                );
            }
        }
    }

    /// 图像场景使用稳定资源编号和有序命令。
    #[test]
    fn image_scene_uses_stable_ids_and_ordered_commands() {
        let scene = FrameScene::from_image(Img::new(2, 3, [1, 2, 3, 4]), -50);
        assert_eq!((scene.width(), scene.height()), (2, 3));
        assert_eq!(scene.absolute_time_ms(), -50);
        assert_eq!(scene.resources.len(), 1);
        assert_eq!(scene.commands.len(), 1);
    }

    /// 场景合并会平移命令并重新编号资源。
    #[test]
    fn scene_merge_translates_commands_and_renumbers_resources() {
        let source = FrameScene::from_image(Img::new(2, 3, [1, 2, 3, 4]), 10);
        let mut builder = FrameSceneBuilder::new(10, 10, 10);
        builder.rectangle(
            SceneRect {
                x: 0.0,
                y: 0.0,
                width: 10.0,
                height: 10.0,
            },
            [0, 0, 0, 255],
        );
        builder.append(&source, [4.0, 5.0]);
        let scene = builder.finish();
        assert_eq!(scene.resources.len(), 1);
        let DrawCommand::Sprite { destination, .. } = &scene.commands[1] else {
            panic!("第二条命令必须是平移后的精灵");
        };
        assert_eq!((destination.x, destination.y), (4.0, 5.0));
    }
}

//! RGBA8 图像类型，提供兼容 PIL 的 alpha 合成、Lanczos 缩放、旋转和二维绘图原语。

use wide::{f32x4, CmpGe};

#[derive(Debug, Clone)]
pub struct Img {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>, // RGBA, row-major
}

pub type Rgba = [u8; 4];

pub const BLACK_OPAQUE: Rgba = [0, 0, 0, 255];

/// 对非负颜色通道饱和取整，保持标量 `round().clamp()` 的半整数行为。
#[inline]
pub(crate) fn round_channels(values: f32x4) -> f32x4 {
    let values = values.max(f32x4::ZERO).min(f32x4::splat(255.0));
    let integers = values.trunc_int().round_float();
    integers
        + (values - integers)
            .cmp_ge(f32x4::splat(0.5))
            .blend(f32x4::ONE, f32x4::ZERO)
}

#[inline]
fn round_pixel_channels(values: f32x4) -> Rgba {
    round_channels(values)
        .trunc_int()
        .to_array()
        .map(|value| value as u8)
}

impl Img {
    pub fn new(w: u32, h: u32, color: Rgba) -> Self {
        let pixel_bytes = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        let mut data = vec![0u8; pixel_bytes];
        if color != [0, 0, 0, 0] && !data.is_empty() {
            // 先写入一个像素，再按倍增方式复制，避免逐像素调用 copy_from_slice。
            // 这只改变初始化方式，不改变 RGBA 字节顺序和最终像素内容。
            data[..4].copy_from_slice(&color);
            let mut initialized = 4;
            while initialized < data.len() {
                let copy_len = initialized.min(data.len() - initialized);
                data.copy_within(..copy_len, initialized);
                initialized += copy_len;
            }
        }
        Img { w, h, data }
    }

    #[inline]
    pub fn idx(&self, x: u32, y: u32) -> usize {
        ((y * self.w + x) * 4) as usize
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> Rgba {
        let i = self.idx(x, y);
        [
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]
    }

    #[inline]
    pub fn put(&mut self, x: u32, y: u32, c: Rgba) {
        let i = self.idx(x, y);
        self.data[i..i + 4].copy_from_slice(&c);
    }

    /// 对单个像素执行 straight-alpha 的 src-over 混合。
    #[inline]
    pub fn blend_px(&mut self, x: i64, y: i64, c: Rgba) {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return;
        }
        let i = self.idx(x as u32, y as u32);
        blend_into(&mut self.data[i..i + 4], c);
    }

    /// 对应 PIL Image.alpha_composite：将 `src` 以 src-over 方式合成到 `(ox, oy)`。
    pub fn alpha_composite(&mut self, src: &Img, ox: i64, oy: i64) {
        self.alpha_composite_scaled(src, ox, oy, 1.0);
    }

    /// 与 [`Self::alpha_composite`] 相同，但额外把 `src` 的 alpha 乘以 `factor`。
    ///
    /// 逐帧连续变化的透明度（例如跟随点的淡入淡出）不适合像
    /// [`Self::with_alpha`] 那样按 alpha 派生并缓存图像，这里用查表在合成时
    /// 直接乘 alpha，既不产生新缓存项也不会因为量化而跳变。
    pub fn alpha_composite_scaled(&mut self, src: &Img, ox: i64, oy: i64, factor: f64) {
        let x0 = ox.max(0);
        let y0 = oy.max(0);
        let x1 = (ox + src.w as i64).min(self.w as i64);
        let y1 = (oy + src.h as i64).min(self.h as i64);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let factor = factor.clamp(0.0, 1.0);
        let mut lut = [0u8; 256];
        for (value, entry) in lut.iter_mut().enumerate() {
            *entry = (value as f64 * factor).round() as u8;
        }
        for y in y0..y1 {
            let sy = (y - oy) as u32;
            let drow = ((y as u32 * self.w + x0 as u32) * 4) as usize;
            let srow = ((sy * src.w + (x0 - ox) as u32) * 4) as usize;
            let count = (x1 - x0) as usize;
            let dst = &mut self.data[drow..drow + count * 4];
            let sp = &src.data[srow..srow + count * 4];
            for (d, s) in dst.chunks_exact_mut(4).zip(sp.chunks_exact(4)) {
                let sa = lut[s[3] as usize];
                if sa == 255 {
                    d.copy_from_slice(s);
                } else if sa != 0 {
                    blend_into(d, [s[0], s[1], s[2], sa]);
                }
            }
        }
    }

    pub fn crop(&self, x0: u32, y0: u32, x1: u32, y1: u32) -> Img {
        let w = x1.saturating_sub(x0);
        let h = y1.saturating_sub(y0);
        let mut out = Img::new(w, h, [0, 0, 0, 0]);
        for y in 0..h {
            let si = (((y0 + y) * self.w + x0) * 4) as usize;
            let di = ((y * w) * 4) as usize;
            out.data[di..di + (w * 4) as usize]
                .copy_from_slice(&self.data[si..si + (w * 4) as usize]);
        }
        out
    }

    /// 非零 alpha 的包围盒，类似 PIL 对 alpha 通道执行 getbbox()。
    pub fn alpha_bbox(&self) -> Option<(u32, u32, u32, u32)> {
        let mut min_x = self.w;
        let mut min_y = self.h;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut found = false;
        for y in 0..self.h {
            for x in 0..self.w {
                if self.data[self.idx(x, y) + 3] != 0 {
                    found = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        if found {
            Some((min_x, min_y, max_x + 1, max_y + 1))
        } else {
            None
        }
    }

    /// 将 alpha 通道乘以给定因子（0..=1）。
    pub fn scale_alpha(&self, factor: f64) -> Img {
        let mut out = self.clone();
        let f = factor.clamp(0.0, 1.0);
        let mut lut = [0u8; 256];
        for (v, e) in lut.iter_mut().enumerate() {
            *e = (v as f64 * f) as u8;
        }
        for px in out.data.chunks_exact_mut(4) {
            px[3] = lut[px[3] as usize];
        }
        out
    }

    /// 使用 Lanczos-3 算法缩放（对应 PIL Image.LANCZOS）。
    pub fn resize(&self, nw: u32, nh: u32) -> Img {
        if nw == 0 || nh == 0 {
            return Img::new(nw.max(1), nh.max(1), [0, 0, 0, 0]);
        }
        if nw == self.w && nh == self.h {
            return self.clone();
        }
        let horizontal = resample_axis(self, nw, true);
        resample_axis(&horizontal, nh, false)
    }

    /// 快速双线性缩放：给「每帧都要处理」的路径用（如逐帧视频背景）。
    ///
    /// [`Img::resize`] 的 Lanczos3 质量更高，但每帧要几十毫秒（实测 32ms/帧
    /// 占了背景视频合成的七成耗时）；背景视频是暗化 70% 的装饰层，双线性与
    /// Lanczos 的差别看不出来，速度差一个量级。
    pub fn resize_bilinear(&self, nw: u32, nh: u32) -> Img {
        let (w, h) = (self.w.max(1), self.h.max(1));
        let (nw, nh) = (nw.max(1), nh.max(1));
        if w == nw && h == nh {
            return self.clone();
        }
        let mut out = Img::new(nw, nh, [0, 0, 0, 255]);
        let (sx_ratio, sy_ratio) = (w as f32 / nw as f32, h as f32 / nh as f32);
        // 横向采样位置与行号无关，预计算后复用；保留原来的权重与累加顺序，
        // 避免浮点舍入变化影响视频背景的最终像素。
        let columns: Vec<_> = (0..nw)
            .map(|x| {
                let sx = ((x as f32 + 0.5) * sx_ratio - 0.5).clamp(0.0, (w - 1) as f32);
                let x0 = sx.floor() as usize;
                (x0, (x0 + 1).min(w as usize - 1), sx - x0 as f32)
            })
            .collect();
        for y in 0..nh {
            // 像素中心对齐的采样坐标，边界截断到有效范围。
            let sy = ((y as f32 + 0.5) * sy_ratio - 0.5).clamp(0.0, (h - 1) as f32);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(h as usize - 1);
            let fy = sy - y0 as f32;
            for (x, &(x0, x1, fx)) in columns.iter().enumerate() {
                let mut acc = wide::f32x4::ZERO;
                for (row, wy) in [(y0, 1.0 - fy), (y1, fy)] {
                    for (col, wx) in [(x0, 1.0 - fx), (x1, fx)] {
                        let weight = wy * wx;
                        if weight <= 0.0 {
                            continue;
                        }
                        let pixel = &self.data[(row * w as usize + col) * 4..][..4];
                        acc +=
                            wide::f32x4::new(std::array::from_fn(|channel| pixel[channel] as f32))
                                * wide::f32x4::splat(weight);
                    }
                }
                let base = (y as usize * nw as usize + x) * 4;
                out.data[base..base + 4].copy_from_slice(&round_pixel_channels(acc));
            }
        }
        out
    }

    /// 逆时针旋转 `angle_deg` 度，使用 expand=true 和双线性采样。
    pub fn rotate_expand(&self, angle_deg: f64) -> Img {
        let theta = angle_deg.to_radians();
        let (sin_t, cos_t) = theta.sin_cos();
        let w = self.w as f64;
        let h = self.h as f64;
        let nw = (w * cos_t.abs() + h * sin_t.abs()).round().max(1.0) as u32;
        let nh = (w * sin_t.abs() + h * cos_t.abs()).round().max(1.0) as u32;
        let cx = w / 2.0;
        let cy = h / 2.0;
        let ncx = nw as f64 / 2.0;
        let ncy = nh as f64 / 2.0;
        let mut out = Img::new(nw, nh, [0, 0, 0, 0]);
        for y in 0..nh {
            for x in 0..nw {
                let dx = x as f64 + 0.5 - ncx;
                let dy = y as f64 + 0.5 - ncy;
                // 逆向旋转（图像逆时针旋转对应坐标顺时针旋转）。
                let sx = dx * cos_t - dy * sin_t + cx - 0.5;
                let sy = dx * sin_t + dy * cos_t + cy - 0.5;
                let c = self.sample_bilinear(sx, sy);
                if c[3] != 0 {
                    out.put(x, y, c);
                }
            }
        }
        out
    }

    fn sample_bilinear(&self, x: f64, y: f64) -> Rgba {
        if x < -1.0 || y < -1.0 || x > self.w as f64 || y > self.h as f64 {
            return [0, 0, 0, 0];
        }
        let x0 = x.floor() as i64;
        let y0 = y.floor() as i64;
        let fx = x - x0 as f64;
        let fy = y - y0 as f64;
        let mut acc = [0.0f64; 4];
        let mut weight_total = 0.0;
        for (dy, wy) in [(0i64, 1.0 - fy), (1, fy)] {
            for (dx, wx) in [(0i64, 1.0 - fx), (1, fx)] {
                let px = x0 + dx;
                let py = y0 + dy;
                let w = wx * wy;
                if w <= 0.0 {
                    continue;
                }
                weight_total += w;
                if px >= 0 && py >= 0 && px < self.w as i64 && py < self.h as i64 {
                    let c = self.get(px as u32, py as u32);
                    let a = c[3] as f64;
                    acc[0] += c[0] as f64 * a * w;
                    acc[1] += c[1] as f64 * a * w;
                    acc[2] += c[2] as f64 * a * w;
                    acc[3] += a * w;
                }
            }
        }
        if weight_total <= 0.0 || acc[3] <= 0.0 {
            return [0, 0, 0, 0];
        }
        let a = acc[3] / weight_total;
        [
            (acc[0] / acc[3]).round().clamp(0.0, 255.0) as u8,
            (acc[1] / acc[3]).round().clamp(0.0, 255.0) as u8,
            (acc[2] / acc[3]).round().clamp(0.0, 255.0) as u8,
            a.round().clamp(0.0, 255.0) as u8,
        ]
    }

    // ─── 绘图原语 ───

    pub fn fill_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: Rgba) {
        let xa = x0.clamp(0, self.w as i64) as u32;
        let ya = y0.clamp(0, self.h as i64) as u32;
        let xb = x1.saturating_add(1).clamp(0, self.w as i64) as u32;
        let yb = y1.saturating_add(1).clamp(0, self.h as i64) as u32;
        if xa >= xb || ya >= yb {
            return;
        }
        if color[3] == 255 {
            for y in ya..yb {
                let i = self.idx(xa, y);
                for px in self.data[i..i + ((xb - xa) * 4) as usize].chunks_exact_mut(4) {
                    px.copy_from_slice(&color);
                }
            }
        } else if color[3] > 0 {
            for y in ya..yb {
                let i = self.idx(xa, y);
                for px in self.data[i..i + ((xb - xa) * 4) as usize].chunks_exact_mut(4) {
                    blend_into(px, color);
                }
            }
        }
    }

    /// 按左上角和尺寸填充半开矩形，宽高为非正数时不绘制。
    pub fn fill_rect_size(&mut self, x: i64, y: i64, width: i64, height: i64, color: Rgba) {
        if width <= 0 || height <= 0 {
            return;
        }
        self.fill_rect(
            x,
            y,
            x.saturating_add(width - 1),
            y.saturating_add(height - 1),
            color,
        );
    }

    /// 覆盖矩形像素（不混合），类似 RGBA 上的 ImageDraw。
    pub fn set_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: Rgba) {
        let xa = x0.max(0) as u32;
        let ya = y0.max(0) as u32;
        let xb = (x1 + 1).clamp(0, self.w as i64) as u32;
        let yb = (y1 + 1).clamp(0, self.h as i64) as u32;
        self.set_rect_unchecked(xa, ya, xb, yb, color);
    }

    /// 按左上角和尺寸覆盖半开矩形，避免调用方重复处理闭区间末端。
    pub fn set_rect_size(&mut self, x: i64, y: i64, width: i64, height: i64, color: Rgba) {
        if width <= 0 || height <= 0 {
            return;
        }
        self.set_rect(
            x,
            y,
            x.saturating_add(width - 1),
            y.saturating_add(height - 1),
            color,
        );
    }

    /// 与 `set_rect` 类似，但调用方保证 `xa < xb`、`ya < yb`，且所有坐标位于
    /// `[0, w)` / `[0, h)`。用于 mania 渲染的热点路径。
    #[inline]
    pub fn set_rect_unchecked(&mut self, xa: u32, ya: u32, xb: u32, yb: u32, color: Rgba) {
        let row_bytes = ((xb - xa) * 4) as usize;
        // 对单像素宽的列（轨道分隔线、节拍线）使用紧凑的逐行写入，
        // 避免 chunks_exact_mut 的额外开销。
        if row_bytes == 4 {
            for y in ya..yb {
                let i = self.idx(xa, y);
                self.data[i..i + 4].copy_from_slice(&color);
            }
            return;
        }
        // 窄矩形（音符头约 38px）可以摊薄分块开销；宽矩形则用预构建的行模式填充。
        if row_bytes >= 64 {
            // 构建一整行模式，再逐行复制（memcpy）。
            let pattern: Vec<u8> = std::iter::repeat_n(&color[..], (xb - xa) as usize)
                .flatten()
                .copied()
                .collect();
            for y in ya..yb {
                let i = self.idx(xa, y);
                self.data[i..i + row_bytes].copy_from_slice(&pattern);
            }
        } else {
            for y in ya..yb {
                let i = self.idx(xa, y);
                for px in self.data[i..i + row_bytes].chunks_exact_mut(4) {
                    px.copy_from_slice(&color);
                }
            }
        }
    }

    /// 在包围盒 [x0,y0,x1,y1] 内绘制填充椭圆（含端点，遵循 PIL 语义），覆盖原像素。
    pub fn fill_ellipse(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, color: Rgba) {
        let cx = (x0 + x1) / 2.0;
        let cy = (y0 + y1) / 2.0;
        let rx = (x1 - x0) / 2.0;
        let ry = (y1 - y0) / 2.0;
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let ya = (cy - ry).floor().max(0.0) as i64;
        let yb = (cy + ry).ceil().min(self.h as f64 - 1.0) as i64;
        for y in ya..=yb {
            let dy = (y as f64 - cy) / ry;
            let rem = 1.0 - dy * dy;
            if rem < 0.0 {
                continue;
            }
            let half = rem.sqrt() * rx;
            let xa = ((cx - half).ceil().max(0.0)) as i64;
            let xb2 = ((cx + half).floor().min(self.w as f64 - 1.0)) as i64;
            for x in xa..=xb2 {
                if x >= 0 && y >= 0 {
                    self.put_unchecked(x, y, color);
                }
            }
        }
    }

    /// 绘制带抗锯齿的填充圆盘并进行混合。
    pub fn fill_circle_aa(&mut self, cx: f64, cy: f64, r: f64, color: Rgba) {
        if r <= 0.0 {
            return;
        }
        let ya = (cy - r - 1.0).floor().max(0.0) as i64;
        let yb = (cy + r + 1.0).ceil().min(self.h as f64 - 1.0) as i64;
        let xa = (cx - r - 1.0).floor().max(0.0) as i64;
        let xb = (cx + r + 1.0).ceil().min(self.w as f64 - 1.0) as i64;
        for y in ya..=yb {
            for x in xa..=xb {
                let dx = x as f64 + 0.5 - cx;
                let dy = y as f64 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = (r - d + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let mut c = color;
                    c[3] = (color[3] as f64 * cov) as u8;
                    self.blend_px(x, y, c);
                }
            }
        }
    }

    /// 沿外径做垂直渐变，颜色每行只插值一次。
    pub fn gradient_ring_aa(
        &mut self,
        cx: f64,
        cy: f64,
        radius: f64,
        inner: f64,
        [top, bottom]: [Rgba; 2],
    ) {
        if radius <= 0.0 || inner >= radius {
            return;
        }
        let left = (cx - radius - 1.0).floor().max(0.0) as i64;
        let right = (cx + radius + 1.0).ceil().min(self.w as f64) as i64;
        let start = (cy - radius - 1.0).floor().max(0.0) as i64;
        let end = (cy + radius + 1.0).ceil().min(self.h as f64) as i64;
        for y in start..end {
            let dy = y as f64 + 0.5 - cy;
            let t = (0.5 + dy / (2.0 * radius)).clamp(0.0, 1.0);
            let row: Rgba = std::array::from_fn(|i| {
                (top[i] as f64 + (bottom[i] as f64 - top[i] as f64) * t).round() as u8
            });
            for x in left..right {
                let dx = x as f64 + 0.5 - cx;
                let distance = (dx * dx + dy * dy).sqrt();
                let mut coverage = (radius - distance + 0.5).clamp(0.0, 1.0);
                if inner > 0.0 {
                    coverage *= (distance - inner + 0.5).clamp(0.0, 1.0);
                }
                if coverage > 0.0 {
                    let mut color = row;
                    color[3] = (row[3] as f64 * coverage).round() as u8;
                    self.blend_px(x, y, color);
                }
            }
        }
    }

    /// 绘制带抗锯齿的圆环，混合到当前图像上。
    pub fn stroke_circle_aa(
        &mut self,
        cx: f64,
        cy: f64,
        outer_r: f64,
        thickness: f64,
        color: Rgba,
    ) {
        if outer_r <= 0.0 || thickness <= 0.0 || color[3] == 0 {
            return;
        }
        let inner_r = (outer_r - thickness).max(0.0);
        let ya = (cy - outer_r - 1.0).floor().max(0.0) as i64;
        let yb = (cy + outer_r + 1.0).ceil().min(self.h as f64 - 1.0) as i64;
        let xa = (cx - outer_r - 1.0).floor().max(0.0) as i64;
        let xb = (cx + outer_r + 1.0).ceil().min(self.w as f64 - 1.0) as i64;
        for y in ya..=yb {
            for x in xa..=xb {
                let dx = x as f64 + 0.5 - cx;
                let dy = y as f64 + 0.5 - cy;
                let dist = (dx * dx + dy * dy).sqrt();
                let coverage =
                    (outer_r - dist + 0.5).clamp(0.0, 1.0) * (dist - inner_r + 0.5).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend_px(
                        x,
                        y,
                        [
                            color[0],
                            color[1],
                            color[2],
                            (color[3] as f64 * coverage) as u8,
                        ],
                    );
                }
            }
        }
    }

    #[inline]
    fn put_unchecked(&mut self, x: i64, y: i64, c: Rgba) {
        if x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h {
            self.put(x as u32, y as u32, c);
        }
    }

    /// 绘制近似 1px 的覆盖线，类似 PIL draw.line width=w 且不带连接点。
    pub fn draw_line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, width: f64, color: Rgba) {
        self.stroke_polyline(&[(x0, y0), (x1, y1)], width, color, false);
    }

    /// 以 src-over 混合绘制单段抗锯齿粗线。
    ///
    /// [`Self::draw_line`] 按 PIL 语义覆盖像素，只适合画在空图层上；HUD 叠加层
    /// 画在已经合成好的画面上，半透明元素必须混合才不会抹掉底下的物件。
    pub fn blend_line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, width: f64, color: Rgba) {
        if width <= 0.0 || color[3] == 0 {
            return;
        }
        let half = width / 2.0;
        let xa = (x0.min(x1) - half - 1.0).floor().max(0.0) as i64;
        let ya = (y0.min(y1) - half - 1.0).floor().max(0.0) as i64;
        let xb = (x0.max(x1) + half + 1.0).ceil().min(self.w as f64 - 1.0) as i64;
        let yb = (y0.max(y1) + half + 1.0).ceil().min(self.h as f64 - 1.0) as i64;
        let dx = x1 - x0;
        let dy = y1 - y0;
        let length_sq = dx * dx + dy * dy;
        for y in ya..=yb {
            for x in xa..=xb {
                let px = x as f64 + 0.5;
                let py = y as f64 + 0.5;
                let t = if length_sq <= 1e-12 {
                    0.0
                } else {
                    (((px - x0) * dx + (py - y0) * dy) / length_sq).clamp(0.0, 1.0)
                };
                let distance = ((px - (x0 + t * dx)).powi(2) + (py - (y0 + t * dy)).powi(2)).sqrt();
                let coverage = (half - distance + 0.5).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend_px(
                        x,
                        y,
                        [
                            color[0],
                            color[1],
                            color[2],
                            (f64::from(color[3]) * coverage).round() as u8,
                        ],
                    );
                }
            }
        }
    }

    /// 绘制带可选圆角连接/端帽的粗折线（PIL joint="curve" + 端部椭圆）。
    /// 像素直接覆盖（不混合），匹配空图层上的 ImageDraw 行为。
    pub fn stroke_polyline(
        &mut self,
        pts: &[(f64, f64)],
        width: f64,
        color: Rgba,
        round_caps: bool,
    ) {
        if pts.is_empty() {
            return;
        }
        let half = width / 2.0;
        if pts.len() == 1 {
            if round_caps {
                self.fill_ellipse(
                    pts[0].0 - half,
                    pts[0].1 - half,
                    pts[0].0 + half,
                    pts[0].1 + half,
                    color,
                );
            }
            return;
        }
        // 计算整体包围盒。
        let mut min_x = f64::MAX;
        let mut min_y = f64::MAX;
        let mut max_x = f64::MIN;
        let mut max_y = f64::MIN;
        for &(x, y) in pts {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        let xa = (min_x - half - 1.0).floor().max(0.0) as i64;
        let ya = (min_y - half - 1.0).floor().max(0.0) as i64;
        let xb = (max_x + half + 1.0).ceil().min(self.w as f64 - 1.0) as i64;
        let yb = (max_y + half + 1.0).ceil().min(self.h as f64 - 1.0) as i64;
        if xa > xb || ya > yb {
            return;
        }

        // 在网格上按点到折线距离进行光栅化；长路径使用逐线段包围盒，避免 O(area * segments)。
        let grid_w = (xb - xa + 1) as usize;
        let grid_h = (yb - ya + 1) as usize;
        let mut covered = vec![false; grid_w * grid_h];
        let half_sq = half * half;

        // 长滑条大量回绕：完全覆盖的 16×16 网格块不再逐像素检查。
        // 计数只在像素首次覆盖时递减，因此跳过不会改变线段并集和半透明叠加结果。
        let tile_size = if pts.len() > 256 {
            16
        } else {
            grid_w.max(grid_h)
        };
        let tiles_w = grid_w.div_ceil(tile_size);
        let tiles_h = grid_h.div_ceil(tile_size);
        let mut remaining: Vec<usize> = (0..tiles_h)
            .flat_map(|ty| {
                (0..tiles_w).map(move |tx| {
                    (grid_w - tx * tile_size).min(tile_size)
                        * (grid_h - ty * tile_size).min(tile_size)
                })
            })
            .collect();
        let mut mark_segment = |covered: &mut Vec<bool>, a: (f64, f64), b: (f64, f64)| {
            let sx0 = ((a.0.min(b.0) - half - 1.0).floor().max(xa as f64)) as i64;
            let sy0 = ((a.1.min(b.1) - half - 1.0).floor().max(ya as f64)) as i64;
            let sx1 = ((a.0.max(b.0) + half + 1.0).ceil().min(xb as f64)) as i64;
            let sy1 = ((a.1.max(b.1) + half + 1.0).ceil().min(yb as f64)) as i64;
            let abx = b.0 - a.0;
            let aby = b.1 - a.1;
            let len_sq = abx * abx + aby * aby;
            if sx0 > sx1 || sy0 > sy1 {
                return;
            }
            for ty in (sy0 - ya) as usize / tile_size..=(sy1 - ya) as usize / tile_size {
                for tx in (sx0 - xa) as usize / tile_size..=(sx1 - xa) as usize / tile_size {
                    let tile = ty * tiles_w + tx;
                    if remaining[tile] == 0 {
                        continue;
                    }
                    let tile_x = xa + (tx * tile_size) as i64;
                    let tile_y = ya + (ty * tile_size) as i64;
                    for y in sy0.max(tile_y)..=sy1.min(tile_y + tile_size as i64 - 1) {
                        let py = y as f64 + 0.5;
                        for x in sx0.max(tile_x)..=sx1.min(tile_x + tile_size as i64 - 1) {
                            let gi = (y - ya) as usize * grid_w + (x - xa) as usize;
                            if covered[gi] {
                                continue;
                            }
                            let px = x as f64 + 0.5;
                            let dist_sq = if len_sq <= 1e-12 {
                                (px - a.0).powi(2) + (py - a.1).powi(2)
                            } else {
                                let t = (((px - a.0) * abx + (py - a.1) * aby) / len_sq)
                                    .clamp(0.0, 1.0);
                                (px - (a.0 + t * abx)).powi(2) + (py - (a.1 + t * aby)).powi(2)
                            };
                            if dist_sq <= half_sq {
                                covered[gi] = true;
                                remaining[tile] -= 1;
                            }
                        }
                    }
                }
            }
        };

        for win in pts.windows(2) {
            mark_segment(&mut covered, win[0], win[1]);
        }
        if !round_caps {
            // 通过线段距离重叠仍能得到圆角连接；端帽近似方形，
            // 在当前线宽下与 PIL 的 butt 端帽差异可忽略。
        }
        for gy in 0..grid_h {
            for gx in 0..grid_w {
                if covered[gy * grid_w + gx] {
                    self.put_unchecked(xa + gx as i64, ya + gy as i64, color);
                }
            }
        }
    }

    /// 绘制圆角矩形填充（PIL rounded_rectangle）。
    pub fn fill_rounded_rect(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        radius: f64,
        color: Rgba,
    ) {
        let r = radius.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        let ya = y0.floor().max(0.0) as i64;
        let yb = y1.ceil().min(self.h as f64 - 1.0) as i64;
        for y in ya..=yb {
            let py = y as f64 + 0.5;
            if py < y0 || py > y1 {
                continue;
            }
            let dy = if py < y0 + r {
                y0 + r - py
            } else if py > y1 - r {
                py - (y1 - r)
            } else {
                0.0
            };
            let inset = if dy > 0.0 {
                r - (r * r - dy * dy).max(0.0).sqrt()
            } else {
                0.0
            };
            let xa = ((x0 + inset).floor().max(0.0)) as i64;
            let xb = ((x1 - inset).ceil().min(self.w as f64 - 1.0)) as i64;
            for x in xa..=xb {
                let px = x as f64 + 0.5;
                if px >= x0 + inset && px <= x1 - inset {
                    self.put_unchecked(x, y, color);
                }
            }
        }
    }

    #[allow(dead_code)]
    pub fn to_rgb_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity((self.w * self.h * 3) as usize);
        for px in self.data.chunks_exact(4) {
            out.extend_from_slice(&px[..3]);
        }
        out
    }
}

#[inline]
fn blend_into(dst: &mut [u8], src: Rgba) {
    let sa = src[3] as u32;
    if sa == 0 {
        return;
    }
    let da = dst[3] as u32;
    if sa == 255 || da == 0 {
        dst.copy_from_slice(&src);
        return;
    }
    if da == 255 {
        // 不透明背景的输出 alpha 恒为 255，可约去通用公式中的公因子，
        // 避免每个通道做动态除法；整数舍入与通用 src-over 公式完全相同。
        for c in 0..3 {
            dst[c] = ((src[c] as u32 * sa + dst[c] as u32 * (255 - sa) + 127) / 255) as u8;
        }
        return;
    }
    let out_a = sa * 255 + da * (255 - sa); // scaled by 255
    for c in 0..3 {
        let sc = src[c] as u32;
        let dc = dst[c] as u32;
        dst[c] = ((sc * sa * 255 + dc * da * (255 - sa) + out_a / 2) / out_a) as u8;
    }
    dst[3] = ((out_a + 127) / 255) as u8;
}

// ─── Lanczos-3 可分离重采样 ───

fn lanczos3(x: f64) -> f64 {
    if x.abs() >= 3.0 {
        return 0.0;
    }
    if x == 0.0 {
        return 1.0;
    }
    let pix = std::f64::consts::PI * x;
    3.0 * (pix.sin() * (pix / 3.0).sin()) / (pix * pix)
}

fn resample_axis(src: &Img, new_size: u32, horizontal: bool) -> Img {
    let (old_size, other) = if horizontal {
        (src.w, src.h)
    } else {
        (src.h, src.w)
    };
    if old_size == new_size {
        return src.clone();
    }
    let scale = old_size as f64 / new_size as f64;
    let filter_scale = scale.max(1.0);
    let support = 3.0 * filter_scale;

    // 为每个输出坐标预计算权重。
    let mut all_weights: Vec<(i64, Vec<f64>)> = Vec::with_capacity(new_size as usize);
    for o in 0..new_size {
        let center = (o as f64 + 0.5) * scale;
        let lo = (center - support).floor().max(0.0) as i64;
        let hi = ((center + support).ceil() as i64).min(old_size as i64);
        let mut weights = Vec::with_capacity((hi - lo) as usize);
        let mut sum = 0.0;
        for i in lo..hi {
            let w = lanczos3((i as f64 + 0.5 - center) / filter_scale);
            weights.push(w);
            sum += w;
        }
        if sum != 0.0 {
            for w in &mut weights {
                *w /= sum;
            }
        }
        all_weights.push((lo, weights));
    }

    let (nw, nh) = if horizontal {
        (new_size, other)
    } else {
        (other, new_size)
    };
    let mut out = Img::new(nw, nh, [0, 0, 0, 0]);

    for j in 0..other {
        for (o, (lo, weights)) in all_weights.iter().enumerate() {
            let mut acc = [0.0f64; 4];
            for (k, &w) in weights.iter().enumerate() {
                let i = (*lo + k as i64) as u32;
                let c = if horizontal {
                    src.get(i, j)
                } else {
                    src.get(j, i)
                };
                // 预乘 alpha，避免透明像素产生光晕。
                let a = c[3] as f64;
                acc[0] += c[0] as f64 * a * w;
                acc[1] += c[1] as f64 * a * w;
                acc[2] += c[2] as f64 * a * w;
                acc[3] += a * w;
            }
            let a = acc[3];
            let px = if a <= 0.0 {
                [0, 0, 0, 0]
            } else {
                [
                    (acc[0] / a).round().clamp(0.0, 255.0) as u8,
                    (acc[1] / a).round().clamp(0.0, 255.0) as u8,
                    (acc[2] / a).round().clamp(0.0, 255.0) as u8,
                    a.round().clamp(0.0, 255.0) as u8,
                ]
            };
            if horizontal {
                out.put(o as u32, j, px);
            } else {
                out.put(j, o as u32, px);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::Img;

    #[test]
    fn opaque_blending_matches_general_src_over_rounding() {
        for alpha in 0..=255u32 {
            for source in 0..=255u32 {
                for destination in 0..=255u32 {
                    let mut pixel = [destination as u8; 4];
                    pixel[3] = 255;
                    super::blend_into(
                        &mut pixel,
                        [source as u8, source as u8, source as u8, alpha as u8],
                    );
                    let out_a = alpha * 255 + 255 * (255 - alpha);
                    let expected =
                        ((source * alpha * 255 + destination * 255 * (255 - alpha) + out_a / 2)
                            / out_a) as u8;
                    assert_eq!(pixel, [expected, expected, expected, 255]);
                }
            }
        }
    }

    #[test]
    fn size_rectangles_draw_exact_half_open_dimensions() {
        let background = [0, 0, 0, 0];
        let fill = [10, 20, 30, 128];
        let set = [40, 50, 60, 255];
        let mut image = Img::new(10, 10, background);

        image.fill_rect_size(2, 3, 4, 2, fill);
        image.set_rect_size(1, 7, 3, 2, set);

        let filled = (0..image.h)
            .flat_map(|y| (0..image.w).map(move |x| (x, y)))
            .filter(|&(x, y)| image.get(x, y) == fill)
            .count();
        let overwritten = (0..image.h)
            .flat_map(|y| (0..image.w).map(move |x| (x, y)))
            .filter(|&(x, y)| image.get(x, y) == set)
            .count();

        assert_eq!(filled, 8);
        assert_eq!(overwritten, 6);
        assert_eq!(image.get(6, 4), background);
        assert_eq!(image.get(4, 8), background);
    }

    #[test]
    fn size_rectangles_ignore_non_positive_dimensions() {
        let background = [1, 2, 3, 255];
        let mut image = Img::new(4, 4, background);

        image.fill_rect_size(0, 0, 0, 3, [255, 0, 0, 255]);
        image.set_rect_size(0, 0, 3, -1, [255, 0, 0, 255]);

        assert!(image.data.chunks_exact(4).all(|pixel| pixel == background));
    }

    #[test]
    fn fill_rect_clips_offscreen_and_reversed_bounds() {
        let background = [1, 2, 3, 255];
        for alpha in [128, 255] {
            let mut image = Img::new(4, 4, background);
            let color = [255, 0, 0, alpha];
            for (x0, y0, x1, y1) in [
                (5, 0, 8, 3),
                (-8, 0, -5, 3),
                (0, 5, 3, 8),
                (0, -8, 3, -5),
                (3, 0, 1, 3),
            ] {
                image.fill_rect(x0, y0, x1, y1, color);
            }
            assert!(image.data.chunks_exact(4).all(|pixel| pixel == background));
            image.fill_rect(3, 3, i64::MAX, i64::MAX, color);
            assert_ne!(image.get(3, 3), background);
            assert_eq!(image.get(2, 3), background);
        }
    }
    #[test]
    fn tiled_polyline_matches_pixel_distance_union() {
        // 密集回绕、透明颜色、退化线段及越界端点都必须保持原来的覆盖并集。
        let mut points: Vec<_> = (0..400)
            .map(|i| (((i * 37) % 96) as f64 - 16.0, ((i * 23) % 80) as f64 - 16.0))
            .collect();
        points.extend_from_slice(&[(20.0, 20.0), (20.0, 20.0)]);
        for width in [1.0, 7.5, 32.0] {
            let color = [12, 34, 56, 123];
            let mut image = Img::new(67, 49, [0; 4]);
            image.stroke_polyline(&points, width, color, true);
            for y in 0..image.h {
                for x in 0..image.w {
                    let covered = points.windows(2).any(|pair| {
                        let (a, b) = (pair[0], pair[1]);
                        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                        let length = dx * dx + dy * dy;
                        let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                        let t = if length <= 1e-12 {
                            0.0
                        } else {
                            (((px - a.0) * dx + (py - a.1) * dy) / length).clamp(0.0, 1.0)
                        };
                        (px - (a.0 + t * dx)).powi(2) + (py - (a.1 + t * dy)).powi(2)
                            <= width * width / 4.0
                    });
                    assert_eq!(image.get(x, y), if covered { color } else { [0; 4] });
                }
            }
        }
    }
}

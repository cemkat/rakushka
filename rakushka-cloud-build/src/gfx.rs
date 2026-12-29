//! Рисование: стекло, текст, векторные значки, вывод в слоистые окна.
use std::collections::HashMap;
use std::ffi::c_void;
use tiny_skia::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub type C = [u8; 4];
pub const WHITE: C = [255, 255, 255, 255];
pub fn a(c: C, k: f32) -> C {
    [c[0], c[1], c[2], (c[3] as f32 * k) as u8]
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}
impl R {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.
    }
    pub fn inset(&self, d: f32) -> R {
        r(self.x + d, self.y + d, self.w - 2. * d, self.h - 2. * d)
    }
}

/// Уменьшенная размытая картинка того, что лежит под стеклом.
pub struct Backdrop {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 3]>,
    pub ox: f32,
    pub oy: f32,
    pub k: f32, // пикселей экрана на один пиксель картинки
}
impl Backdrop {
    pub fn solid() -> Self {
        let (w, h) = (64, 36);
        let mut px = vec![];
        for y in 0..h {
            for x in 0..w {
                let t = (x + y) as f32 / (w + h) as f32;
                px.push([(24. + 40. * t) as u8, (60. + 70. * t) as u8, (110. + 90. * t) as u8]);
            }
        }
        Backdrop { w, h, px, ox: 0., oy: 0., k: 40. }
    }
    pub fn blur(&mut self, rad: usize) {
        for _ in 0..2 {
            let (w, h) = (self.w, self.h);
            let mut tmp = vec![[0u8; 3]; w * h];
            pass(&self.px, &mut tmp, w, h, rad);
            pass(&tmp, &mut self.px, h, w, rad);
        }
        // Проход размывает строки и сразу транспонирует: два прохода = обе оси.
        fn pass(src: &[[u8; 3]], dst: &mut [[u8; 3]], w: usize, h: usize, rad: usize) {
            let n = (2 * rad + 1) as i32;
            for y in 0..h {
                let row = &src[y * w..(y + 1) * w];
                let at = |i: i32| row[i.clamp(0, w as i32 - 1) as usize];
                let mut s = [0i32; 3];
                for i in -(rad as i32)..=rad as i32 {
                    for c in 0..3 {
                        s[c] += at(i)[c] as i32;
                    }
                }
                for x in 0..w {
                    dst[x * h + y] = [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8];
                    let (o, i) = (at(x as i32 - rad as i32), at(x as i32 + rad as i32 + 1));
                    for c in 0..3 {
                        s[c] += i[c] as i32 - o[c] as i32;
                    }
                }
            }
        }
    }
    #[inline]
    pub fn at(&self, sx: f32, sy: f32) -> [f32; 3] {
        let x = ((sx - self.ox) / self.k - 0.5).clamp(0., self.w as f32 - 1.001);
        let y = ((sy - self.oy) / self.k - 0.5).clamp(0., self.h as f32 - 1.001);
        let (xi, yi) = (x as usize, y as usize);
        let (fx, fy) = (x - xi as f32, y - yi as f32);
        let x2 = (xi + 1).min(self.w - 1);
        let y2 = (yi + 1).min(self.h - 1);
        let (p, q, s, t) = (
            self.px[yi * self.w + xi],
            self.px[yi * self.w + x2],
            self.px[y2 * self.w + xi],
            self.px[y2 * self.w + x2],
        );
        let mut o = [0.; 3];
        for c in 0..3 {
            let u = p[c] as f32 * (1. - fx) + q[c] as f32 * fx;
            let v = s[c] as f32 * (1. - fx) + t[c] as f32 * fx;
            o[c] = u * (1. - fy) + v * fy;
        }
        o
    }
}

#[derive(Clone, Copy)]
pub struct Glass {
    pub tint: [u8; 3],
    pub a: f32,
    pub shadow: f32,
}

struct TMask {
    w: usize,
    h: usize,
    d: Vec<u8>,
}
/// Текст рисует GDI в тройном размере, затем он сжимается: гладкие буквы и
/// системная подстановка шрифтов для любого языка.
pub struct Text {
    dc: HDC,
    fonts: HashMap<(i32, bool), HFONT>,
    cache: HashMap<(String, i32, bool), TMask>,
    face: HSTRING,
}
impl Text {
    pub fn new() -> Self {
        unsafe { Text { dc: CreateCompatibleDC(None), fonts: HashMap::new(), cache: HashMap::new(), face: h!("Segoe UI").clone() } }
    }
    fn font(&mut self, px3: i32, bold: bool) -> HFONT {
        let face = &self.face;
        *self.fonts.entry((px3, bold)).or_insert_with(|| unsafe {
            CreateFontW(-px3, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, ANTIALIASED_QUALITY.0 as u32, 0, face)
        })
    }
    pub fn width(&mut self, s: &str, px: f32, bold: bool) -> f32 {
        if s.is_empty() {
            return 0.;
        }
        let f = self.font((px * 3.).round() as i32, bold);
        let u: Vec<u16> = s.encode_utf16().collect();
        let mut z = SIZE::default();
        unsafe {
            SelectObject(self.dc, f);
            let _ = GetTextExtentPoint32W(self.dc, &u, &mut z);
        }
        z.cx as f32 / 3.
    }
    fn mask(&mut self, s: &str, px: f32, bold: bool) -> &TMask {
        let p3 = (px * 3.).round() as i32;
        let key = (s.to_string(), p3, bold);
        if self.cache.len() > 400 {
            self.cache.clear();
        }
        if !self.cache.contains_key(&key) {
            let f = self.font(p3, bold);
            let u: Vec<u16> = s.encode_utf16().collect();
            let m = unsafe {
                SelectObject(self.dc, f);
                let mut z = SIZE::default();
                let _ = GetTextExtentPoint32W(self.dc, &u, &mut z);
                let (w, h) = ((z.cx as usize / 3 + 3).min(4000), z.cy as usize / 3 + 1);
                let (bw, bh) = (w * 3, h * 3);
                let mut bits: *mut c_void = std::ptr::null_mut();
                let bi = dib(bw as i32, bh as i32);
                let mut d = vec![0u8; w * h];
                if let Ok(bmp) = CreateDIBSection(self.dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                    let old = SelectObject(self.dc, bmp);
                    SetBkMode(self.dc, TRANSPARENT);
                    SetTextColor(self.dc, COLORREF(0xffffff));
                    let _ = TextOutW(self.dc, 3, 0, &u);
                    let _ = GdiFlush();
                    let src = std::slice::from_raw_parts(bits as *const [u8; 4], bw * bh);
                    for y in 0..h {
                        for x in 0..w {
                            let mut t = 0u32;
                            for j in 0..3 {
                                for i in 0..3 {
                                    t += src[(y * 3 + j) * bw + x * 3 + i][1] as u32;
                                }
                            }
                            d[y * w + x] = (t / 9) as u8;
                        }
                    }
                    SelectObject(self.dc, old);
                    let _ = DeleteObject(bmp);
                }
                TMask { w, h, d }
            };
            self.cache.insert(key.clone(), m);
        }
        &self.cache[&key]
    }
    pub fn fit(&mut self, s: &str, px: f32, bold: bool, max: f32) -> String {
        let s: String = s.chars().take(200).map(|c| if c.is_control() { ' ' } else { c }).collect();
        if self.width(&s, px, bold) <= max {
            return s;
        }
        let ch: Vec<char> = s.chars().collect();
        let (mut lo, mut hi) = (0, ch.len());
        while lo + 1 < hi {
            let m = (lo + hi) / 2;
            let t: String = ch[..m].iter().collect::<String>() + "…";
            if self.width(&t, px, bold) <= max {
                lo = m
            } else {
                hi = m
            }
        }
        ch[..lo].iter().collect::<String>().trim_end().to_string() + "…"
    }
}

pub fn dib(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    }
}

/// Холст. Все координаты логические, `s` — масштаб экрана.
pub struct Cv {
    pub pm: Pixmap,
    pub s: f32,
}
impl Cv {
    pub fn new(w: f32, h: f32, s: f32) -> Self {
        Cv { pm: Pixmap::new(((w * s).ceil() as u32).max(1), ((h * s).ceil() as u32).max(1)).unwrap(), s }
    }
    fn paint(c: C) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color_rgba8(c[0], c[1], c[2], c[3]);
        p.anti_alias = true;
        p
    }
    pub fn rr(&mut self, q: R, rad: f32, c: C) {
        if let Some(p) = rr_path(q, rad) {
            self.pm.fill_path(&p, &Self::paint(c), FillRule::Winding, Transform::from_scale(self.s, self.s), None);
        }
    }
    pub fn rr_stroke(&mut self, q: R, rad: f32, w: f32, c: C) {
        if let Some(p) = rr_path(q, rad) {
            let st = Stroke { width: w, ..Default::default() };
            self.pm.stroke_path(&p, &Self::paint(c), &st, Transform::from_scale(self.s, self.s), None);
        }
    }
    pub fn dot(&mut self, x: f32, y: f32, rad: f32, c: C) {
        self.rr(r(x - rad, y - rad, rad * 2., rad * 2.), rad, c);
    }
    /// Почти невидимая заливка: Windows пропускает мышь только сквозь полностью прозрачные пиксели.
    pub fn touchable(&mut self) {
        for p in self.pm.pixels_mut() {
            if p.alpha() == 0 {
                *p = PremultipliedColorU8::from_rgba(0, 0, 0, 1).unwrap();
            }
        }
    }
    pub fn glass(&mut self, q: R, rad: f32, bd: &Backdrop, ox: f32, oy: f32, g: Glass) {
        let s = self.s;
        let (cx, cy) = (q.cx() * s, q.cy() * s);
        let (hw, hh) = (q.w * s / 2., q.h * s / 2.);
        let rad = (rad * s).min(hw).min(hh);
        let sh = if g.shadow > 0. { 12. * s } else { 1. };
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let x0 = ((cx - hw - sh) as i32).max(0);
        let x1 = ((cx + hw + sh) as i32 + 1).min(pw);
        let y0 = ((cy - hh - sh) as i32).max(0);
        let y1 = ((cy + hh + sh) as i32 + 1).min(ph);
        let edge = (rad * 0.8).min(16. * s).max(4.);
        let t = [g.tint[0] as f32, g.tint[1] as f32, g.tint[2] as f32];
        let px = self.pm.pixels_mut();
        for yi in y0..y1 {
            for xi in x0..x1 {
                let (dx, dy) = (xi as f32 + 0.5 - cx, yi as f32 + 0.5 - cy);
                let (qx, qy) = (dx.abs() - hw + rad, dy.abs() - hh + rad);
                let d = if qx > 0. && qy > 0. { (qx * qx + qy * qy).sqrt() - rad } else { qx.max(qy) - rad };
                let i = (yi * pw + xi) as usize;
                if d >= 0.5 {
                    if g.shadow > 0. && d < sh {
                        let k = 1. - d / sh;
                        over(&mut px[i], [0., 0., 0.], g.shadow * k * k);
                    }
                    continue;
                }
                let depth = -d;
                let (mut sx, mut sy) = (xi as f32 + ox, yi as f32 + oy);
                let mut rim = 0.;
                if depth < edge {
                    let (nx, ny) = if qx > 0. && qy > 0. {
                        let l = (qx * qx + qy * qy).sqrt().max(0.001);
                        (qx / l * dx.signum(), qy / l * dy.signum())
                    } else if qx > qy {
                        (dx.signum(), 0.)
                    } else {
                        (0., dy.signum())
                    };
                    let k = 1. - depth.max(0.) / edge;
                    // Край работает как линза: тянет картинку изнутри наружу.
                    let bend = k * k * k * edge * 1.9;
                    sx -= nx * bend;
                    sy -= ny * bend;
                    let l = (nx * -0.5 + ny * -0.866).abs();
                    let line = (1. - (depth - 0.6 * s).abs() / (0.9 * s)).max(0.);
                    rim = line * (0.16 + 0.5 * l * l) + k * k * 0.07;
                }
                let mut c = bd.at(sx, sy);
                let lum = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
                let sheen = 0.05 * (1. - (dy + hh) / (2. * hh)).max(0.);
                for j in 0..3 {
                    let v = lum + (c[j] - lum) * 1.25;
                    let v = v * (1. - g.a) + t[j] * g.a;
                    c[j] = (v + (255. - v) * (rim + sheen)).clamp(0., 255.);
                }
                over(&mut px[i], c, (0.5 - d).clamp(0., 1.));
            }
        }
    }
    pub fn text(&mut self, t: &mut Text, s: &str, x: f32, cy: f32, size: f32, bold: bool, c: C) {
        if s.is_empty() {
            return;
        }
        let m = t.mask(s, size * self.s, bold);
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let x0 = (x * self.s).round() as i32 - 1;
        let y0 = (cy * self.s - m.h as f32 / 2.).round() as i32;
        let col = [c[0] as f32, c[1] as f32, c[2] as f32];
        let al = c[3] as f32 / 255.;
        let px = self.pm.pixels_mut();
        for y in 0..m.h as i32 {
            let yy = y0 + y;
            if yy < 0 || yy >= ph {
                continue;
            }
            for x in 0..m.w as i32 {
                let v = m.d[y as usize * m.w + x as usize];
                let xx = x0 + x;
                if v > 0 && xx >= 0 && xx < pw {
                    over(&mut px[(yy * pw + xx) as usize], col, (v as f32 / 255.).powf(0.85) * al);
                }
            }
        }
    }
    pub fn text_c(&mut self, t: &mut Text, s: &str, cx: f32, cy: f32, size: f32, bold: bool, c: C) {
        let w = t.width(s, size * self.s, bold) / self.s;
        self.text(t, s, cx - w / 2., cy, size, bold, c);
    }
    pub fn tw(&self, t: &mut Text, s: &str, size: f32, bold: bool) -> f32 {
        t.width(s, size * self.s, bold) / self.s
    }
    pub fn img(&mut self, p: &Pixmap, q: R, op: f32) {
        let k = q.w * self.s / p.width() as f32;
        let ky = q.h * self.s / p.height() as f32;
        let pp = PixmapPaint { opacity: op, quality: FilterQuality::Bilinear, ..Default::default() };
        self.pm.draw_pixmap(0, 0, p.as_ref(), &pp, Transform::from_row(k, 0., 0., ky, q.x * self.s, q.y * self.s), None);
    }
    pub fn icon(&mut self, name: &str, cx: f32, cy: f32, size: f32, c: C) {
        let k = size / 24. * self.s;
        let tr = Transform::from_row(k, 0., 0., k, (cx - size / 2.) * self.s, (cy - size / 2.) * self.s);
        let st = Stroke { width: 1.9, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        for (fill, d) in glyph(name) {
            if let Some(p) = parse(d) {
                if *fill {
                    self.pm.fill_path(&p, &Self::paint(c), FillRule::Winding, tr, None);
                } else {
                    self.pm.stroke_path(&p, &Self::paint(c), &st, tr, None);
                }
            }
        }
    }
}

#[inline]
fn over(p: &mut PremultipliedColorU8, c: [f32; 3], al: f32) {
    if al <= 0. {
        return;
    }
    let i = 1. - al;
    let na = (255. * al + p.alpha() as f32 * i + 0.5).min(255.) as u8;
    let f = |s: f32, d: u8| ((s * al + d as f32 * i + 0.5) as u8).min(na);
    *p = PremultipliedColorU8::from_rgba(f(c[0], p.red()), f(c[1], p.green()), f(c[2], p.blue()), na).unwrap();
}

pub fn rr_path(q: R, rad: f32) -> Option<Path> {
    let rad = rad.min(q.w / 2.).min(q.h / 2.).max(0.);
    let mut b = PathBuilder::new();
    push_rr(&mut b, q, rad);
    b.finish()
}
fn push_rr(b: &mut PathBuilder, q: R, rad: f32) {
    let k = rad * 0.5523;
    let (l, t, rr, bt) = (q.x, q.y, q.x + q.w, q.y + q.h);
    b.move_to(l + rad, t);
    b.line_to(rr - rad, t);
    b.cubic_to(rr - rad + k, t, rr, t + rad - k, rr, t + rad);
    b.line_to(rr, bt - rad);
    b.cubic_to(rr, bt - rad + k, rr - rad + k, bt, rr - rad, bt);
    b.line_to(l + rad, bt);
    b.cubic_to(l + rad - k, bt, l, bt - rad + k, l, bt - rad);
    b.line_to(l, t + rad);
    b.cubic_to(l, t + rad - k, l + rad - k, t, l + rad, t);
    b.close();
}

fn parse(d: &str) -> Option<Path> {
    let mut b = PathBuilder::new();
    let mut it = d.split_whitespace();
    let n = |it: &mut std::str::SplitWhitespace| it.next().unwrap().parse::<f32>().unwrap();
    while let Some(c) = it.next() {
        match c {
            "M" => { let v = [n(&mut it), n(&mut it)]; b.move_to(v[0], v[1]) }
            "L" => { let v = [n(&mut it), n(&mut it)]; b.line_to(v[0], v[1]) }
            "Q" => { let v = [n(&mut it), n(&mut it), n(&mut it), n(&mut it)]; b.quad_to(v[0], v[1], v[2], v[3]) }
            "C" => { let v = [n(&mut it), n(&mut it), n(&mut it), n(&mut it), n(&mut it), n(&mut it)]; b.cubic_to(v[0], v[1], v[2], v[3], v[4], v[5]) }
            "O" => { let v = [n(&mut it), n(&mut it), n(&mut it)]; b.push_circle(v[0], v[1], v[2]) }
            "R" => { let v = [n(&mut it), n(&mut it), n(&mut it), n(&mut it), n(&mut it)]; push_rr(&mut b, r(v[0], v[1], v[2], v[3]), v[4]) }
            _ => b.close(),
        }
    }
    b.finish()
}

fn glyph(n: &str) -> &'static [(bool, &'static str)] {
    match n {
        "logo" => &[(false, "M 12 20.5 C 4 17 1.5 10.5 4.5 7 C 7.5 3 16.5 3 19.5 7 C 22.5 10.5 20 17 12 20.5 Z M 12 20 L 12 4.5 M 12 20 L 7.3 5.2 M 12 20 L 16.7 5.2")],
        "wifi" => &[(false, "M 3 9.5 Q 12 1.5 21 9.5 M 6.5 13.6 Q 12 8.6 17.5 13.6"), (true, "O 12 18 2")],
        "bt" => &[(false, "M 7 7.5 L 17 16.5 L 12 21 L 12 3 L 17 7.5 L 7 16.5")],
        "vol0" => &[(true, "M 3 9 L 7 9 L 12 5 L 12 19 L 7 15 L 3 15 Z"), (false, "M 15.5 9.5 L 20.5 14.5 M 20.5 9.5 L 15.5 14.5")],
        "vol1" => &[(true, "M 3 9 L 7 9 L 12 5 L 12 19 L 7 15 L 3 15 Z"), (false, "M 15 9.5 Q 17 12 15 14.5")],
        "vol2" => &[(true, "M 3 9 L 7 9 L 12 5 L 12 19 L 7 15 L 3 15 Z"), (false, "M 15 9.5 Q 17 12 15 14.5 M 18 7 Q 21.6 12 18 17")],
        "search" => &[(false, "O 10.5 10.5 6.3 M 15.2 15.2 L 20.5 20.5")],
        "controls" => &[(false, "R 3 4 18 7 3.5 R 3 13.5 18 7 3.5"), (true, "O 17.2 7.5 2.2 O 6.8 17 2.2")],
        "play" => &[(true, "M 7 4.5 L 20 12 L 7 19.5 Z")],
        "pause" => &[(true, "R 6 5 4 14 1.2 R 14 5 4 14 1.2")],
        "next" => &[(true, "M 3.5 6 L 12 12 L 3.5 18 Z M 12 6 L 20.5 12 L 12 18 Z")],
        "prev" => &[(true, "M 20.5 6 L 12 12 L 20.5 18 Z M 12 6 L 3.5 12 L 12 18 Z")],
        "moon" => &[(true, "M 14 3.5 C 8.5 3 4 7 4 12.3 C 4 17.3 8 21 12.8 21 C 16.3 21 19.2 19 20.5 16 C 13.5 17.5 10 10 14 3.5 Z")],
        "sun" => &[(true, "O 12 12 4"), (false, "M 12 2.8 L 12 4.6 M 12 19.4 L 12 21.2 M 2.8 12 L 4.6 12 M 19.4 12 L 21.2 12 M 5.5 5.5 L 6.8 6.8 M 17.2 17.2 L 18.5 18.5 M 18.5 5.5 L 17.2 6.8 M 6.8 17.2 L 5.5 18.5")],
        "contrast" => &[(false, "O 12 12 8.5"), (true, "M 12 3.5 C 16.7 3.5 20.5 7.3 20.5 12 C 20.5 16.7 16.7 20.5 12 20.5 Z")],
        "shot" => &[(false, "R 3.5 4.5 12.5 10 2.4"), (true, "R 8.5 9.5 12.5 10.5 2.4")],
        "rec" => &[(false, "O 12 12 8.7"), (true, "O 12 12 4.8")],
        "calc" => &[(false, "R 5 3 14 18 3"), (true, "R 8 6 8 3.4 1 O 9 13 1.2 O 12 13 1.2 O 15 13 1.2 O 9 17 1.2 O 12 17 1.2 O 15 17 1.2")],
        "gear" => &[(false, "O 12 12 6.2 O 12 12 2.2 M 12 2.6 L 12 5.4 M 12 18.6 L 12 21.4 M 2.6 12 L 5.4 12 M 18.6 12 L 21.4 12 M 5.4 5.4 L 7.4 7.4 M 16.6 16.6 L 18.6 18.6 M 18.6 5.4 L 16.6 7.4 M 7.4 16.6 L 5.4 18.6")],
        "lock" => &[(true, "R 5.5 10.5 13 10 2.6"), (false, "M 8.5 11 L 8.5 8 C 8.5 3.3 15.5 3.3 15.5 8 L 15.5 11")],
        "chev" => &[(false, "M 9 5.5 L 15.5 12 L 9 18.5")],
        "chevl" => &[(false, "M 15 5.5 L 8.5 12 L 15 18.5")],
        "check" => &[(false, "M 5 12.5 L 10 17.5 L 19 7")],
        "globe" => &[(false, "O 12 12 8.7 M 3.3 12 L 20.7 12 M 12 3.3 C 6.5 8 6.5 16 12 20.7 C 17.5 16 17.5 8 12 3.3")],
        "clip" => &[(false, "R 5 5 14 16 2.6"), (true, "R 8.5 3 7 4.4 1.6")],
        "file" => &[(false, "M 6 3 L 14 3 L 19 8 L 19 21 L 6 21 Z M 14 3 L 14 8 L 19 8")],
        "apps" => &[(true, "R 4 4 7 7 2 R 13 4 7 7 2 R 4 13 7 7 2 R 13 13 7 7 2")],
        "mic" => &[(true, "R 9 2.5 6 12 3"), (false, "M 5.8 11.5 C 5.8 19.5 18.2 19.5 18.2 11.5 M 12 17.5 L 12 21")],
        "cam" => &[(true, "R 2.5 6.5 13 11 2.8 M 16.8 10.8 L 21.5 8 L 21.5 16 L 16.8 13.2 Z")],
        "note" => &[(true, "O 8 17.5 3 O 17.5 15.5 3"), (false, "M 10.2 17.5 L 10.2 6 L 19.7 4 L 19.7 15.5")],
        "x" => &[(false, "M 6.5 6.5 L 17.5 17.5 M 17.5 6.5 L 6.5 17.5")],
        _ => &[(false, "O 12 12 6")],
    }
}

/// Окно с попиксельной прозрачностью.
pub struct Surf {
    pub hwnd: HWND,
    pub x: i32,
    pub y: i32,
    w: i32,
    h: i32,
    dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
}
impl Surf {
    pub fn new(hwnd: HWND) -> Self {
        unsafe { Surf { hwnd, x: 0, y: 0, w: 0, h: 0, dc: CreateCompatibleDC(None), bmp: HBITMAP::default(), bits: std::ptr::null_mut() } }
    }
    pub fn present(&mut self, pm: &Pixmap, x: i32, y: i32, al: u8) {
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        unsafe {
            if w != self.w || h != self.h {
                let mut bits: *mut c_void = std::ptr::null_mut();
                let bi = dib(w, h);
                let Ok(b) = CreateDIBSection(self.dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else { return };
                SelectObject(self.dc, b);
                if !self.bmp.is_invalid() {
                    let _ = DeleteObject(self.bmp);
                }
                self.bmp = b;
                self.bits = bits as *mut u8;
                self.w = w;
                self.h = h;
            }
            let dst = std::slice::from_raw_parts_mut(self.bits as *mut u32, (w * h) as usize);
            for (d, s) in dst.iter_mut().zip(pm.data().chunks_exact(4)) {
                *d = u32::from_le_bytes([s[2], s[1], s[0], s[3]]);
            }
        }
        #[cfg(feature = "dump")]
        {
            let mut v = Vec::new();
            for n in [x, y, w, h] {
                v.extend(n.to_le_bytes());
            }
            v.extend(pm.data());
            let _ = std::fs::write(format!("Z:\\tmp\\dump\\{:x}.raw", self.hwnd.0 as usize), v);
        }
        self.shift(x, y, al);
    }
    pub fn shift(&mut self, x: i32, y: i32, al: u8) {
        self.x = x;
        self.y = y;
        unsafe {
            let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: al, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(self.hwnd, None, Some(&POINT { x, y }), Some(&SIZE { cx: self.w, cy: self.h }), self.dc, Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA);
        }
    }
    pub fn free(&mut self) {
        // Закрытая панель не должна держать память.
        unsafe {
            if !self.bmp.is_invalid() {
                let d = CreateCompatibleDC(None);
                let _ = DeleteDC(self.dc);
                self.dc = d;
                let _ = DeleteObject(self.bmp);
            }
        }
        #[cfg(feature = "dump")]
        let _ = std::fs::remove_file(format!("Z:\\tmp\\dump\\{:x}.raw", self.hwnd.0 as usize));
        self.bmp = HBITMAP::default();
        self.w = 0;
        self.h = 0;
    }
}

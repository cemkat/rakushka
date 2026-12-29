//! Стили значков дока.
use crate::gfx::*;
use tiny_skia::*;

fn plate(n: u32, top: [f32; 4], bot: [f32; 4]) -> Pixmap {
    let mut p = Pixmap::new(n, n).unwrap();
    let f = n as f32;
    let c = |v: [f32; 4]| Color::from_rgba(v[0], v[1], v[2], v[3]).unwrap();
    let mut pt = Paint::default();
    pt.anti_alias = true;
    pt.shader = LinearGradient::new(Point::from_xy(0., 0.), Point::from_xy(0., f), vec![GradientStop::new(0., c(top)), GradientStop::new(1., c(bot))], SpreadMode::Pad, Transform::identity()).unwrap();
    let q = r(f * 0.02, f * 0.02, f * 0.96, f * 0.96);
    p.fill_path(&rr_path(q, f * 0.235).unwrap(), &pt, FillRule::Winding, Transform::identity(), None);
    p
}
fn rim(p: &mut Pixmap, k: f32) {
    let f = p.width() as f32;
    let mut pt = Paint::default();
    pt.anti_alias = true;
    let c = |a: f32| Color::from_rgba(1., 1., 1., a).unwrap();
    pt.shader = LinearGradient::new(Point::from_xy(0., 0.), Point::from_xy(f, f), vec![GradientStop::new(0., c(0.55 * k)), GradientStop::new(0.5, c(0.06 * k)), GradientStop::new(1., c(0.4 * k))], SpreadMode::Pad, Transform::identity()).unwrap();
    let st = Stroke { width: (f / 56.).max(1.), ..Default::default() };
    let i = f * 0.02 + st.width / 2.;
    p.stroke_path(&rr_path(r(i, i, f - 2. * i, f - 2. * i), f * 0.225).unwrap(), &pt, &st, Transform::identity(), None);
}
/// Значок уже нарисован на сплошной плитке?
fn full(p: &Pixmap) -> bool {
    let n = p.width();
    let px = p.pixels();
    let at = |x: f32, y: f32| px[((y * n as f32) as u32 * n + (x * n as f32) as u32) as usize].alpha() > 200;
    [(0.14, 0.14), (0.86, 0.14), (0.14, 0.86), (0.86, 0.86), (0.5, 0.06), (0.5, 0.94), (0.06, 0.5), (0.94, 0.5)].iter().all(|q| at(q.0, q.1))
}
fn rgb(c: PremultipliedColorU8) -> ([f32; 3], f32) {
    let d = c.demultiply();
    ([d.red() as f32, d.green() as f32, d.blue() as f32], d.alpha() as f32 / 255.)
}
/// Одноцветный силуэт: контраст рисунка превращается в прозрачность.
fn mono(p: &Pixmap, f: bool) -> Pixmap {
    let n = p.width();
    let px = p.pixels();
    let mut o = Pixmap::new(n, n).unwrap();
    let dist = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
    let mut bg = [0f32; 3];
    if f {
        let pts = [(0.14, 0.2), (0.86, 0.2), (0.14, 0.8), (0.86, 0.8), (0.14, 0.5), (0.86, 0.5)];
        for q in pts {
            let c = rgb(px[((q.1 * n as f32) as u32 * n + (q.0 * n as f32) as u32) as usize]).0;
            for i in 0..3 {
                bg[i] += c[i] / 6.;
            }
        }
    }
    let lum = |c: [f32; 3]| (0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]) / 255.;
    let (mut lo, mut hi) = (1f32, 0f32);
    for c in px {
        let (c, a) = rgb(*c);
        if a > 0.6 {
            let v = if f { dist(c, bg) / 255. } else { lum(c) };
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    let span = (hi - lo).max(0.02);
    for (d, c) in o.pixels_mut().iter_mut().zip(px) {
        let (c, a) = rgb(*c);
        let k = if f {
            ((dist(c, bg) / 255. / hi.max(0.15) - 0.12) / 0.6).clamp(0., 1.)
        } else if hi - lo < 0.12 {
            1.
        } else {
            0.38 + 0.62 * ((lum(c) - lo) / span)
        };
        let v = (a * k * 255.) as u8;
        *d = PremultipliedColorU8::from_rgba(v, v, v, v).unwrap();
    }
    o
}
fn clip(p: &mut Pixmap) {
    let f = p.width() as f32;
    let mut m = Mask::new(p.width(), p.width()).unwrap();
    m.fill_path(&rr_path(r(f * 0.02, f * 0.02, f * 0.96, f * 0.96), f * 0.235).unwrap(), FillRule::Winding, true, Transform::identity());
    p.apply_mask(&m);
}
pub fn style(raw: &Pixmap, st: u8, tint: [u8; 3]) -> Pixmap {
    if st == 0 {
        return raw.clone();
    }
    let n = raw.width();
    let f = full(raw);
    let t = [tint[0] as f32 / 255., tint[1] as f32 / 255., tint[2] as f32 / 255.];
    let mut o = match st {
        1 => plate(n, [0.99, 0.99, 1., 1.], [0.86, 0.88, 0.92, 1.]),
        2 => plate(n, [0.24, 0.25, 0.28, 1.], [0.10, 0.11, 0.13, 1.]),
        3 => plate(n, [1., 1., 1., 0.26], [1., 1., 1., 0.14]),
        _ => plate(n, [(t[0] + 0.12).min(1.), (t[1] + 0.12).min(1.), (t[2] + 0.12).min(1.), 0.97], [t[0] * 0.9, t[1] * 0.9, t[2] * 0.9, 0.97]),
    };
    let put = |o: &mut Pixmap, p: &Pixmap, k: f32| {
        let d = n as f32 * (1. - k) / 2.;
        o.draw_pixmap(0, 0, p.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0., 0., k, d, d), None);
    };
    if st >= 3 {
        put(&mut o, &mono(raw, f), if f { 0.94 } else { 0.66 });
    } else {
        put(&mut o, raw, if f { 1.02 } else { 0.70 });
        if st == 2 && f {
            let mut pt = Paint::default();
            pt.set_color_rgba8(0, 0, 0, 90);
            o.fill_rect(Rect::from_xywh(0., 0., n as f32, n as f32).unwrap(), &pt, Transform::identity(), None);
        }
    }
    clip(&mut o);
    rim(&mut o, if st == 1 { 0.6 } else { 1. });
    o
}

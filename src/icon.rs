//! App icon drawn in code: a dark rounded square with an orange keycap. Returns straight RGBA.

fn rounded_rect_alpha(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    // signed distance to a rounded rectangle, turned into 1px anti-aliased coverage
    let cx = x.clamp(x0 + r, x1 - r);
    let cy = y.clamp(y0 + r, y1 - r);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
    (0.5 - d).clamp(0.0, 1.0)
}

fn blend(dst: &mut [f32; 4], src: [f32; 3], a: f32) {
    let out_a = a + dst[3] * (1.0 - a);
    if out_a > 0.0 {
        for i in 0..3 {
            dst[i] = (src[i] * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
        }
    }
    dst[3] = out_a;
}

pub fn rgba(size: u32) -> Vec<u8> {
    let s = size as f32 / 32.0;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
            let mut c = [0.0f32; 4];
            // base plate
            blend(&mut c, [0.106, 0.122, 0.157], rounded_rect_alpha(x, y, 1.0 * s, 1.0 * s, 31.0 * s, 31.0 * s, 7.0 * s));
            // keycap skirt (darker orange) and top (bright orange)
            blend(&mut c, [0.78, 0.45, 0.08], rounded_rect_alpha(x, y, 7.0 * s, 8.0 * s, 25.0 * s, 26.0 * s, 4.0 * s));
            blend(&mut c, [1.0, 0.608, 0.157], rounded_rect_alpha(x, y, 9.0 * s, 9.0 * s, 23.0 * s, 21.5 * s, 3.0 * s));
            out.extend_from_slice(&[(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (c[3] * 255.0) as u8]);
        }
    }
    out
}

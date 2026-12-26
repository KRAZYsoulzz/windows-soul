//! Colours: the accent taken from the wallpaper and the palettes built from it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}

impl Color {
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0);
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsl(self) -> (f32, f32, f32) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(rgb)
    }
}

/// The hue covering the most of an image, weighted towards colours that read as colours.
/// `None` for a grey image.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    let mut w = [0f32; 36];
    let mut sum = [(0f32, 0f32, 0f32); 36];
    let mut n = 0f32;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let c = Color { r: p[0] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[2] as f32 / 255.0, a: 1.0 };
        let (h, s, l) = c.hsl();
        n += 1.0;
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % 36;
        w[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    let smooth = |i: usize| w[i] + 0.6 * (w[(i + 1) % 36] + w[(i + 35) % 36]);
    let i = (0..36).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))?;
    if w[i] < n * 0.004 || w[i] == 0.0 {
        return None;
    }
    let c = Color { r: sum[i].0 / w[i], g: sum[i].1 / w[i], b: sum[i].2 / w[i], a: 1.0 };
    Some(vivid(c))
}

/// Same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    let mut out = Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68));
    // Blues and violets look darker than their lightness says.
    for _ in 0..8 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

/// Hand-curated glass material profiles: each tunes tint depth, backdrop saturation,
/// optical grain, and specular rim sheen as a cohesive physical surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Material {
    /// Follows wallpaper tone with balanced glass body.
    #[default]
    Adaptive,
    /// Deep smoked obsidian glass with crisp silver rim and high contrast.
    Obsidian,
    /// Frosted mineral quartz with higher tactile grain and luminous edge.
    Quartz,
    /// Ultra-clear refractive glass with vibrant saturation and glossy rim.
    Liquid,
    /// Cozy amber-espresso warmth with golden rim sheen.
    WarmHearth,
    /// Deep sapphire-indigo slate with cool steel highlights.
    Midnight,
}

impl Material {
    pub const ALL: &'static [Material] = &[Material::Adaptive, Material::Obsidian, Material::Quartz, Material::Liquid, Material::WarmHearth, Material::Midnight];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub card: Color,
    /// Buttons and the empty part of sliders, rings and switches.
    pub track: Color,
    /// What fields and pickers sit in, and what lies on top there: the chosen item.
    pub well: Color,
    pub raised: Color,
    /// Under the pointer.
    pub glow: Color,
    pub line: Color,
    pub accent: Color,
    /// Secondary harmonic accent derived from the primary accent.
    pub accent2: Color,
    pub on_accent: Color,
    /// Glass tint, top and bottom.
    pub tint: (Color, Color),
    /// The opaque fallback when Windows' transparency effects are off.
    pub solid: Color,
    pub rim: Color,
    /// Soft top-edge inner specular sheen.
    pub sheen: Color,
    /// Live backdrop saturation boost (1.0 = neutral).
    pub sat: f32,
    /// Subtle optical micro-grain opacity (0.0 = none).
    pub grain: f32,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

impl Palette {
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        Self::with_material(dark, accent, strength, Material::Adaptive)
    }

    pub fn with_material(dark: bool, accent: Color, strength: f32, material: Material) -> Self {
        let (h, s, l) = accent.hsl();
        let strength = strength.clamp(0.3, 0.95);
        let accent2 = vivid(Color::from_hsl((h + 34.0) % 360.0, (s * 0.95).clamp(0.45, 0.85), l.clamp(0.54, 0.66)));
        let on_accent = if accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
        if dark {
            let (base_h, base_s, base_l, deep_l, s_mul, sat, grain, rim_a, sheen_a, rim_tint) = match material {
                Material::Adaptive => (h, 0.16, 0.075, 0.055, 1.0, 1.55, 0.022, 0.17, 0.065, Color::WHITE),
                Material::Obsidian => (h, 0.08, 0.042, 0.026, 1.12, 1.72, 0.018, 0.23, 0.085, rgb(0xe8eefc)),
                Material::Quartz => (h, 0.12, 0.115, 0.085, 0.96, 1.28, 0.036, 0.26, 0.105, Color::WHITE),
                Material::Liquid => (h, 0.18, 0.065, 0.048, 0.72, 1.88, 0.012, 0.34, 0.13, rgb(0xf0f6ff)),
                Material::WarmHearth => (28.0, 0.24, 0.078, 0.052, 1.04, 1.48, 0.026, 0.22, 0.08, rgb(0xffecd2)),
                Material::Midnight => (226.0, 0.28, 0.072, 0.044, 1.06, 1.62, 0.022, 0.22, 0.085, rgb(0xdbe8ff)),
            };
            let base = Color::from_hsl(base_h, base_s, base_l);
            let deep = Color::from_hsl(base_h, (base_s + 0.04).min(0.45), deep_l);
            let top_a = (strength * s_mul).clamp(0.26, 0.95);
            let bot_a = (top_a + 0.08).min(0.97);
            Self {
                dark,
                text: rgb(0xf6f6f8),
                dim: Color::WHITE.alpha(0.68),
                faint: Color::WHITE.alpha(0.44),
                card: rim_tint.alpha(if material == Material::Obsidian { 0.058 } else { 0.068 }),
                track: rim_tint.alpha(0.125),
                well: rim_tint.alpha(0.065),
                raised: rim_tint.alpha(0.18),
                glow: rim_tint.alpha(0.072),
                line: rim_tint.alpha(0.095),
                accent,
                accent2,
                on_accent,
                tint: (base.alpha(top_a), deep.alpha(bot_a)),
                solid: Color::from_hsl(base_h, (base_s * 0.7).min(0.24), (base_l + 0.015).max(0.06)),
                rim: rim_tint.alpha(rim_a),
                sheen: rim_tint.alpha(sheen_a),
                sat,
                grain,
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
            }
        } else {
            let (base_h, base_s, s_mul, sat, grain, rim_a, sheen_a) = match material {
                Material::Adaptive => (h, 0.28, 1.0, 1.35, 0.016, 0.72, 0.24),
                Material::Obsidian => (h, 0.14, 1.06, 1.45, 0.014, 0.78, 0.26),
                Material::Quartz => (h, 0.18, 1.04, 1.20, 0.028, 0.85, 0.30),
                Material::Liquid => (h, 0.24, 0.78, 1.65, 0.010, 0.92, 0.36),
                Material::WarmHearth => (32.0, 0.34, 1.02, 1.32, 0.020, 0.76, 0.26),
                Material::Midnight => (224.0, 0.34, 1.02, 1.42, 0.018, 0.78, 0.26),
            };
            // White glass needs more body than black, or a dark wallpaper makes it look dirty.
            let strength = (1.0 - (1.0 - strength) * 0.62) * s_mul;
            let strength = strength.clamp(0.42, 0.95);
            let base = Color::from_hsl(base_h, base_s, 0.97);
            let mut accent = accent;
            while accent.contrast(Color::WHITE) < 4.5 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            let mut accent2 = accent2;
            while accent2.contrast(Color::WHITE) < 4.0 {
                accent2 = accent2.mix(Color::BLACK, 0.06);
            }
            Self {
                dark,
                text: rgb(0x16161a),
                dim: Color::BLACK.alpha(0.62),
                faint: Color::BLACK.alpha(0.44),
                card: Color::WHITE.alpha(0.48),
                track: Color::BLACK.alpha(0.085),
                well: Color::BLACK.alpha(0.058),
                raised: Color::WHITE.alpha(0.90),
                glow: Color::BLACK.alpha(0.05),
                line: Color::BLACK.alpha(0.085),
                accent,
                accent2,
                on_accent: Color::WHITE,
                tint: (base.alpha(strength), base.mix(Color::from_hsl(base_h, (base_s + 0.06).min(0.45), 0.90), 0.6).alpha((strength + 0.06).min(0.97))),
                solid: Color::from_hsl(base_h, 0.16, 0.95),
                rim: Color::WHITE.alpha(rim_a),
                sheen: Color::WHITE.alpha(sheen_a),
                sat,
                grain,
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xdc2626),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hsl_round_trip() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex());
        }
    }
    #[test]
    fn accent_follows_the_image() {
        let img = |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
    }
    #[test]
    fn text_is_readable_on_every_accent() {
        for mat in Material::ALL {
            for h in (0..360).step_by(30) {
                for dark in [true, false] {
                    let p = Palette::with_material(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7, *mat);
                    assert!(p.text.contrast(p.solid) > 7.0, "{mat:?} hue {h} dark {dark}");
                    assert!(p.on_accent.contrast(p.accent) > 3.0, "{mat:?} hue {h} dark {dark}: {}", p.on_accent.contrast(p.accent));
                }
            }
        }
    }
}

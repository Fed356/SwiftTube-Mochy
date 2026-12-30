// SwiftTube: los colores del neón sacados de la carátula, para las letras de la app y las del overlay

pub(crate) type Rgb = [f32; 3];

pub(crate) const CYAN: Rgb = [57.0, 246.0, 255.0];

// tono (0 a 360), saturación y luz de un color de 0 a 1
fn hsl(c: Rgb) -> (f32, f32, f32) {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
    let h = if max == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    (h * 60.0, s.min(1.0), l)
}

// el mismo tono encendido como un tubo de neón, de 0 a 255. Una carátula gris da un neón casi blanco, no rojo
fn glow(hue: f32, sat: f32) -> Rgb {
    let s = if sat < 0.12 { sat } else { 1.0 };
    let l = 0.64;
    let c = (1.0 - (2.0f32 * l - 1.0).abs()) * s;
    let h = hue.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [(r + m) * 255.0, (g + m) * 255.0, (b + m) * 255.0]
}

// tres colores de la carátula (sus trozos, de 0 a 1). El primero es el que más destaca; los otros dos, los siguientes
// que sean de otro tono, y si la carátula es casi de un solo color, tonos vecinos del primero
pub(crate) fn palette(cells: &[Rgb]) -> [Rgb; 3] {
    let score = |c: &Rgb| {
        let (_, s, l) = hsl(*c);
        (0.05 + s) * (1.15 - (l - 0.45).abs() * 1.6).max(0.1)
    };
    let mut sorted: Vec<Rgb> = cells.to_vec();
    sorted.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let Some(first) = sorted.first().map(|c| hsl(*c)) else { return [CYAN; 3] };
    let mut picked: Vec<(f32, f32)> = vec![(first.0, first.1)];
    for c in &sorted[1..] {
        let (h, s, l) = hsl(*c);
        let apart = |other: f32| {
            let d = (h - other).rem_euclid(360.0);
            d.min(360.0 - d)
        };
        if picked.len() < 3 && s >= 0.2 && l > 0.1 && l < 0.9 && picked.iter().all(|p| apart(p.0) >= 40.0) {
            picked.push((h, s));
        }
    }
    for shift in [45.0, -45.0] {
        if picked.len() < 3 {
            picked.push((picked[0].0 + shift, picked[0].1));
        }
    }
    [glow(picked[0].0, picked[0].1), glow(picked[1].0, picked[1].1), glow(picked[2].0, picked[2].1)]
}

// el color en un punto del degradado, con t de 0 (izquierda) a 1 (derecha). Cada color de la carátula ocupa su tramo y el
// cambio es corto, así solo se ven los colores de la canción y no una mezcla apagada entre ellos
pub(crate) fn blend(tones: [Rgb; 3], t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0) * 2.0;
    let (a, b, u) = if t < 1.0 { (tones[0], tones[1], t) } else { (tones[1], tones[2], t - 1.0) };
    let u = ((u - 0.3) / 0.4).clamp(0.0, 1.0);
    let u = u * u * (3.0 - 2.0 * u);
    [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u, a[2] + (b[2] - a[2]) * u]
}

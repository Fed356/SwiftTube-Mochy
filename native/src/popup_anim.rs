// SwiftTube: las animaciones de la notificación que se eligen en Ajustes. Solo hacen cuentas con píxeles: reciben la
// foto de la ventanita (`shot`) y pintan el fotograma en `out`, un lienzo más grande con `margin` píxeles libres
// alrededor. Los colores llevan la transparencia ya multiplicada, como los pide windows.

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Book,
    Slide,
    Spiral,
    Quake,
    Fish,
}

impl Kind {
    // 0 es la animación de siempre
    pub(crate) fn from_code(code: u8) -> Option<Kind> {
        match code {
            1 => Some(Kind::Book),
            2 => Some(Kind::Slide),
            3 => Some(Kind::Spiral),
            4 => Some(Kind::Quake),
            5 => Some(Kind::Fish),
            _ => None,
        }
    }

    // segundos que dura al irse
    pub(crate) fn secs(self) -> f32 {
        match self {
            Kind::Book => 0.9,
            Kind::Slide => 0.55,
            Kind::Spiral => 1.2,
            Kind::Quake => 2.1,
            Kind::Fish => 2.4,
        }
    }
}

struct Scene<'a> {
    shot: &'a [u32],
    width: i32,
    height: i32,
    margin: i32,
    out_width: i32,
    out_height: i32,
    scale: f32,
}

// un número de 0 a 1 que parece al azar pero siempre es el mismo para el mismo trocito
fn noise(x: i32, y: i32, salt: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x8DA6_B343) ^ (y as u32).wrapping_mul(0xD816_3841) ^ salt.wrapping_mul(0xCB1A_B31F);
    n = (n ^ (n >> 13)).wrapping_mul(0x5BD1_E995);
    ((n ^ (n >> 15)) & 0xFFFF) as f32 / 65536.0
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// multiplica el color por `light` y todo el píxel por `alpha`
fn shade(color: u32, light: f32, alpha: f32) -> u32 {
    let c = |shift: u32, k: f32| (((color >> shift) & 255) as f32 * k).round().clamp(0.0, 255.0) as u32;
    let a = alpha.clamp(0.0, 1.0);
    (c(24, a) << 24) | (c(16, a * light) << 16) | (c(8, a * light) << 8) | c(0, a * light)
}

// el color de la foto en un punto intermedio, mezclando los cuatro píxeles vecinos; fuera de ella no hay nada
fn sample(s: &Scene, x: f32, y: f32) -> u32 {
    if x <= -1.0 || y <= -1.0 || x >= s.width as f32 || y >= s.height as f32 {
        return 0;
    }
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |x: i32, y: i32| if x >= 0 && y >= 0 && x < s.width && y < s.height { s.shot[(y * s.width + x) as usize] } else { 0 };
    let (x0, y0) = (x0 as i32, y0 as i32);
    let corners = [(at(x0, y0), (1.0 - fx) * (1.0 - fy)), (at(x0 + 1, y0), fx * (1.0 - fy)), (at(x0, y0 + 1), (1.0 - fx) * fy), (at(x0 + 1, y0 + 1), fx * fy)];
    let mut value = 0;
    for shift in [0u32, 8, 16, 24] {
        let v: f32 = corners.iter().map(|(c, w)| ((c >> shift) & 255) as f32 * w).sum();
        value |= (v.round().min(255.0) as u32) << shift;
    }
    value
}

// pinta encima de lo que ya hay
fn over(out: &mut u32, top: u32) {
    let keep = 255 - (top >> 24);
    let mut value = 0;
    for shift in [0u32, 8, 16, 24] {
        let v = ((top >> shift) & 255) + (((*out >> shift) & 255) * keep + 127) / 255;
        value |= v.min(255) << shift;
    }
    *out = value;
}

// como un libro que se cierra: la mitad derecha pasa como una hoja sobre la izquierda y el libro cerrado se va de canto
fn book(s: &Scene, out: &mut [u32], t: f32) {
    let half = s.width as f32 / 2.0;
    let spine = s.margin as f32 + half;
    let middle = s.margin as f32 + s.height as f32 / 2.0;
    // la distancia a la que se mira, para que la hoja que se acerca se vea más grande
    let eye = s.width as f32 * 2.2;
    let turn = smooth(t / 0.65) * std::f32::consts::PI;
    let shut = smooth((t - 0.65) / 0.35);
    let alpha = 1.0 - shut * shut;

    // un punto de una hoja que gira sobre el lomo: a qué distancia del lomo y a qué altura cae en la foto
    let leaf = |x: f32, y: f32, angle: f32| -> Option<(f32, f32)> {
        let (sin, cos) = angle.sin_cos();
        let below = eye * cos + x * sin;
        if below.abs() < 1.0 {
            return None;
        }
        let along = x * eye / below;
        if along < 0.0 || along > half {
            return None;
        }
        Some((along, y * (eye - along * sin) / eye))
    };

    for py in 0..s.out_height {
        for px in 0..s.out_width {
            let (x, y) = (px as f32 - spine + 0.5, py as f32 - middle + 0.5);
            let pixel = &mut out[(py * s.out_width + px) as usize];
            let row = |v: f32| v + s.height as f32 / 2.0 - 0.5;
            // la mitad izquierda, que al final gira hasta quedar de canto
            if let Some((along, v)) = leaf(-x, y, shut * std::f32::consts::FRAC_PI_2) {
                let shadow = 1.0 - 0.35 * (turn / std::f32::consts::PI);
                *pixel = shade(sample(s, half - along - 0.5, row(v)), shadow, alpha);
            }
            if t >= 0.65 {
                // ya cerrado: encima queda la tapa
                if let Some((along, v)) = leaf(-x, y, shut * std::f32::consts::FRAC_PI_2) {
                    let cover = sample(s, half + along - 0.5, row(v));
                    over(pixel, shade(cover, if along < 5.0 * s.scale { 0.25 } else { 0.5 }, alpha));
                }
                continue;
            }
            // la hoja derecha, pasando
            if let Some((along, v)) = leaf(x, y, turn) {
                let back = turn > std::f32::consts::FRAC_PI_2;
                let light = if back { 0.5 } else { 1.0 - 0.45 * turn.sin() };
                over(pixel, shade(sample(s, half + along - 0.5, row(v)), light, 1.0));
            }
        }
    }
}

// se desliza hacia abajo y se mete por su propio borde inferior
fn slide(s: &Scene, out: &mut [u32], t: f32) {
    let drop = s.height as f32 * t * t;
    for py in 0..(s.margin + s.height).min(s.out_height) {
        for x in 0..s.width {
            let value = sample(s, x as f32, (py - s.margin) as f32 - drop);
            out[(py * s.out_width + s.margin + x) as usize] = shade(value, 1.0, 1.0 - t * t * 0.6);
        }
    }
}

// un remolino en el centro que se traga todo
fn spiral(s: &Scene, out: &mut [u32], t: f32) {
    let (cx, cy) = (s.width as f32 / 2.0, s.height as f32 / 2.0);
    let reach = cx.hypot(cy);
    let pull = t * t * (3.0 - 2.0 * t) * t.sqrt();
    let hole = (t * std::f32::consts::PI).sin() * 30.0 * s.scale;
    for py in 0..s.out_height {
        for px in 0..s.out_width {
            let (dx, dy) = ((px - s.margin) as f32 + 0.5 - cx, (py - s.margin) as f32 + 0.5 - cy);
            let r = dx.hypot(dy);
            if r > reach + 2.0 {
                continue;
            }
            // cada punto muestra lo que estaba más afuera y girado: todo cae hacia el centro
            let from = r + reach * 1.05 * pull;
            let angle = dy.atan2(dx) - t * t * 9.0 * (1.0 - 0.7 * (r / reach).min(1.0));
            let value = sample(s, cx + angle.cos() * from - 0.5, cy + angle.sin() * from - 0.5);
            let pixel = &mut out[(py * s.out_width + px) as usize];
            *pixel = shade(value, 1.0 - 0.5 * t * (1.0 - (r / reach).min(1.0)), 1.0);
            if hole > 0.5 {
                // el agujero negro, con un aro claro alrededor
                let dark = ((hole - r) / (6.0 * s.scale) + 0.5).clamp(0.0, 1.0);
                over(pixel, shade(0xFF08_0410, 1.0, dark));
                let ring = (1.0 - (r - hole).abs() / (3.0 * s.scale)).max(0.0) * 0.8;
                over(pixel, shade(0xFFC9_B0FF, 1.0, ring));
            }
        }
    }
}

// un gran temblor hacia arriba y abajo y después todo se vuelve polvo, como con el chasquido
fn quake(s: &Scene, out: &mut [u32], t: f32) {
    const BREAK: f32 = 0.4;
    if t < BREAK {
        let grow = t / BREAK;
        let shake = (grow * std::f32::consts::TAU * 7.0).sin() * (6.0 + 30.0 * grow) * grow.sqrt() * s.scale;
        for py in 0..s.out_height {
            for x in 0..s.width {
                out[(py * s.out_width + s.margin + x) as usize] = sample(s, x as f32, (py - s.margin) as f32 - shake);
            }
        }
        return;
    }
    let time = (t - BREAK) / (1.0 - BREAK);
    let cell = (3.0 * s.scale).round().max(2.0) as i32;
    for cy in (0..s.height).step_by(cell as usize) {
        for cx in (0..s.width).step_by(cell as usize) {
            let color = s.shot[((cy + cell / 2).min(s.height - 1) * s.width + (cx + cell / 2).min(s.width - 1)) as usize];
            if color >> 24 == 0 {
                continue;
            }
            let (a, b, c) = (noise(cx, cy, 5), noise(cx, cy, 6), noise(cx, cy, 7));
            // cada grano vive distinto; todos acaban antes del final
            let life = (time / (0.55 + 0.45 * a)).min(1.0);
            if life >= 1.0 {
                continue;
            }
            // primero el estallido desde el centro y luego el viento se lleva el polvo hacia arriba y a la derecha
            let (dx, dy) = ((cx - s.width / 2) as f32, (cy - s.height / 2) as f32);
            let angle = dy.atan2(dx) + (b - 0.5) * 1.8;
            let burst = (25.0 + 130.0 * c * c) * s.scale * (1.0 - (1.0 - life).powi(4));
            let wind = life * life * s.scale;
            let x = s.margin + cx + (angle.cos() * burst + wind * (30.0 + 80.0 * b)).round() as i32;
            let y = s.margin + cy + (angle.sin() * burst - wind * (20.0 + 60.0 * a)).round() as i32;
            let size = (cell as f32 * (1.0 - 0.7 * life)).round().max(1.0) as i32;
            // destello al estallar y luego se vuelve ceniza
            let spark = (1.0 - life * 5.0).max(0.0) * 0.7;
            let ash = smooth((life - 0.2) / 0.6);
            let alpha = 1.0 - life * life;
            let channel = |shift: u32, tone: f32| {
                let v = ((color >> shift) & 255) as f32;
                let v = v + (tone - v) * ash * 0.8;
                ((v + (255.0 - v) * spark) * alpha).round() as u32
            };
            let value = (((alpha * 255.0).round() as u32) << 24) | (channel(16, 150.0) << 16) | (channel(8, 118.0) << 8) | channel(0, 92.0);
            for py in y.max(0)..(y + size).min(s.out_height) {
                for px in x.max(0)..(x + size).min(s.out_width) {
                    out[(py * s.out_width + px) as usize] = value;
                }
            }
        }
    }
}

// una línea gruesa con las puntas redondas; con los dos puntos iguales es un círculo
fn stroke(s: &Scene, out: &mut [u32], a: (f32, f32), b: (f32, f32), radius: f32, color: u32, alpha: f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = (dx * dx + dy * dy).max(0.001);
    let edge = |v: f32, most: i32| (v.max(0.0) as i32).min(most);
    for y in edge(a.1.min(b.1) - radius - 1.0, s.out_height)..edge(a.1.max(b.1) + radius + 2.0, s.out_height) {
        for x in edge(a.0.min(b.0) - radius - 1.0, s.out_width)..edge(a.0.max(b.0) + radius + 2.0, s.out_width) {
            let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
            let along = ((px * dx + py * dy) / length).clamp(0.0, 1.0);
            let cover = (radius + 0.5 - (px - dx * along).hypot(py - dy * along)).clamp(0.0, 1.0);
            if cover > 0.0 {
                over(&mut out[(y * s.out_width + x) as usize], shade(color, 1.0, cover * alpha));
            }
        }
    }
}

// un muñeco en un bote lanza la caña, engancha la ventanita y se la lleva; al entrar se ve al revés y la trae
fn fish(s: &Scene, out: &mut [u32], t: f32) {
    let (w, h, m, k) = (s.width as f32, s.height as f32, s.margin as f32, s.scale);
    let cast = smooth(t / 0.3);
    let pull = smooth((t - 0.35) / 0.55);
    let boat = smooth(t / 0.08) * (1.0 - smooth((t - 0.9) / 0.1));
    let (bx, by) = (m * 0.48, m + h * 0.9 + (t * 18.0).sin() * 3.0 * k);
    let at = |x: f32, y: f32| (bx + x * k, by + y * k);
    let tip = at(78.0, -112.0);

    // la ventanita viaja hacia el bote y se encoge
    let size = 1.0 - 0.9 * pull;
    let from = (m + w / 2.0, m + h / 2.0);
    let to = at(70.0, -20.0);
    let centre = (from.0 + (to.0 - from.0) * pull, from.1 + (to.1 - from.1) * pull - (pull * std::f32::consts::PI).sin() * 60.0 * k);
    let fade = 1.0 - smooth((t - 0.86) / 0.08);
    let (left, top) = (centre.0 - w * size / 2.0, centre.1 - h * size / 2.0);
    for py in (top.max(0.0) as i32)..((top + h * size + 1.0) as i32).min(s.out_height) {
        for px in (left.max(0.0) as i32)..((left + w * size + 1.0) as i32).min(s.out_width) {
            let value = sample(s, (px as f32 + 0.5 - left) / size - 0.5, (py as f32 + 0.5 - top) / size - 0.5);
            over(&mut out[(py * s.out_width + px) as usize], shade(value, 1.0, fade));
        }
    }

    // todo lleva un borde oscuro para verse sobre cualquier fondo
    let hook = (tip.0 + (centre.0 - tip.0) * cast, tip.1 + (top - tip.1) * cast - (cast * std::f32::consts::PI).sin() * 50.0 * k);
    for (extra, ink) in [(1.6, 0xFF10_0C14u32), (0.0, 0xFFFF_FFFFu32)] {
        let mut line = |a, b, r: f32, color: u32| stroke(s, out, a, b, (r + extra) * k, if extra > 0.0 { ink } else { color }, boat);
        line(tip, hook, 0.6, ink);
        line(hook, hook, 3.0, ink);
        line(at(6.0, -30.0), tip, 1.6, 0xFFD9_A066); // la caña
        line(at(-20.0, -58.0), at(-20.0, -58.0), 9.0, ink); // cabeza
        line(at(-20.0, -48.0), at(-18.0, -20.0), 2.4, ink); // cuerpo
        line(at(-20.0, -40.0), at(8.0, -31.0), 2.2, ink); // brazos
        line(at(-18.0, -20.0), at(2.0, -12.0), 2.2, ink); // pierna
        line(at(-52.0, -10.0), at(42.0, -10.0), 4.0, 0xFFB5_6A36); // borde del bote
        line(at(-40.0, 4.0), at(30.0, 4.0), 8.0, 0xFF8A_4B22); // casco
        line(at(-52.0, -10.0), at(-40.0, 4.0), 5.0, 0xFF8A_4B22);
        line(at(42.0, -10.0), at(30.0, 4.0), 5.0, 0xFF8A_4B22);
        line(at(-68.0, 18.0), at(62.0, 18.0), 2.0, 0xFF5F_C8FF); // agua
    }
}

// el fotograma en el momento `t`, de 0 (la ventanita entera) a 1 (ya no queda nada)
pub(crate) fn frame(kind: Kind, out: &mut [u32], out_width: i32, shot: &[u32], width: i32, margin: i32, t: f32, scale: f32) {
    out.fill(0);
    let (width, out_width) = (width.max(1), out_width.max(1));
    let s = Scene { shot, width, height: shot.len() as i32 / width, margin, out_width, out_height: out.len() as i32 / out_width, scale };
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        return;
    }
    match kind {
        Kind::Book => book(&s, out, t),
        Kind::Slide => slide(&s, out, t),
        Kind::Spiral => spiral(&s, out, t),
        Kind::Quake => quake(&s, out, t),
        Kind::Fish => fish(&s, out, t),
    }
}

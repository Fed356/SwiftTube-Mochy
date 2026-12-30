// SwiftTube: las animaciones de la notificación que se eligen en Ajustes. Solo hacen cuentas con píxeles: reciben la
// foto de la ventanita (`shot`) y pintan el fotograma en `out`, un lienzo más grande con `margin` píxeles libres
// alrededor. Los colores llevan la transparencia ya multiplicada, como los pide windows.

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Book,
    Slide,
    Spiral,
    Quake,
    Tnt,
    Melt,
}

impl Kind {
    // 0 es la animación de siempre
    pub(crate) fn from_code(code: u8) -> Option<Kind> {
        match code {
            1 => Some(Kind::Book),
            2 => Some(Kind::Slide),
            3 => Some(Kind::Spiral),
            4 => Some(Kind::Quake),
            5 => Some(Kind::Tnt),
            6 => Some(Kind::Melt),
            _ => None,
        }
    }

    // segundos que dura al irse
    pub(crate) fn secs(self) -> f32 {
        match self {
            Kind::Book => 0.9,
            Kind::Slide => 0.55,
            Kind::Spiral => 1.4,
            Kind::Quake => 2.1,
            Kind::Tnt => 1.9,
            Kind::Melt => 1.6,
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

// un portal que se abre detrás de la ventanita y se la traga girando; al llegar, al revés, la expulsa
fn spiral(s: &Scene, out: &mut [u32], t: f32) {
    let (w, h, m) = (s.width as f32, s.height as f32, s.margin as f32);
    let (cx, cy) = (m + w / 2.0, m + h / 2.0);
    let open = smooth(t / 0.25) * (1.0 - smooth((t - 0.8) / 0.2));
    let gulp = smooth((t - 0.2) / 0.6);
    let radius = (h * 0.55).max(1.0) * open * (1.0 + 0.06 * (t * 40.0).sin());
    // el destello en el momento de tragar o de expulsar
    let flash = (1.0 - (t - 0.8).abs() / 0.12).max(0.0);
    let ring = h * 0.2 + (t - 0.68).max(0.0) * h * 3.0;
    let size = 1.0 - gulp;
    let (sin, cos) = (gulp * gulp * 9.0).sin_cos();
    for py in 0..s.out_height {
        for px in 0..s.out_width {
            let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
            let r = dx.hypot(dy);
            let pixel = &mut out[(py * s.out_width + px) as usize];
            if radius > 1.0 && r < radius * 1.5 {
                let d = r / radius;
                // brazos de energía que giran hacia el centro
                let arm = ((dy.atan2(dx) * 3.0 + d * 8.0 + t * 28.0).sin() * 0.5 + 0.5).powi(3);
                if d < 1.0 {
                    let color = if arm > 0.55 { 0xFF38_D6FF } else if arm > 0.2 { 0xFF7A_2BE0 } else { 0xFF14_0428 };
                    over(pixel, shade(color, 0.35 + 0.65 * d, ((1.0 - d) * 12.0).min(1.0)));
                }
                let rim = (1.0 - (d - 1.0).abs() / 0.13).max(0.0);
                over(pixel, shade(0xFFF2_FBFF, 1.0, rim));
                let halo = (1.0 - (d - 1.0).abs() / 0.5).max(0.0) * (0.4 + 0.6 * arm);
                over(pixel, shade(0xFF9A_4DFF, 1.0, halo * 0.6));
            }
            if size > 0.01 {
                let (x, y) = ((dx * cos + dy * sin) / size, (dy * cos - dx * sin) / size);
                if x.abs() <= w / 2.0 && y.abs() <= h / 2.0 {
                    over(pixel, sample(s, x + w / 2.0 - 0.5, y + h / 2.0 - 0.5));
                }
            }
            if flash > 0.0 {
                let wave = (1.0 - (r - ring).abs() / (8.0 * s.scale)).max(0.0);
                over(pixel, shade(0xFFDF_F4FF, 1.0, wave * flash));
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

// un cuadrado de un solo color, para que todo se vea hecho de bloques
fn square(s: &Scene, out: &mut [u32], x: f32, y: f32, w: f32, h: f32, color: u32, alpha: f32) {
    let edge = |v: f32, most: i32| (v.round().max(0.0) as i32).min(most);
    for py in edge(y, s.out_height)..edge(y + h, s.out_height) {
        for px in edge(x, s.out_width)..edge(x + w, s.out_width) {
            over(&mut out[(py * s.out_width + px) as usize], shade(color, 1.0, alpha));
        }
    }
}

// cae un bloque de TNT, parpadea y explota: la ventanita sale volando en cubos
fn tnt(s: &Scene, out: &mut [u32], t: f32) {
    let (w, h, m, k) = (s.width as f32, s.height as f32, s.margin as f32, s.scale);
    let (cx, cy) = (m + w / 2.0, m + h / 2.0);
    let boom = ((t - 0.6) / 0.4).max(0.0);
    let blink = t > 0.15 && boom == 0.0 && ((t - 0.15) * 14.0) as i32 % 2 == 0;

    // la ventanita, partida en cubos que solo se separan al explotar
    let cell = (28.0 * k).max(4.0);
    for row in 0..(h / cell).ceil() as i32 {
        for column in 0..(w / cell).ceil() as i32 {
            let (x, y) = (column as f32 * cell, row as f32 * cell);
            let (away_x, away_y) = ((x + cell / 2.0) / w - 0.5, (y + cell / 2.0) / h - 0.5);
            let speed = 0.7 + noise(column, row, 7);
            let size = 1.0 - 0.5 * boom;
            let left = m + x + away_x * boom * speed * m * 3.0;
            let top = m + y + away_y * boom * speed * m * 2.0 - boom * m * 0.6 + boom * boom * m * 1.4;
            let (wide, high) = (cell.min(w - x) * size, cell.min(h - y) * size);
            for py in (top.round().max(0.0) as i32)..((top + high).round() as i32).min(s.out_height) {
                for px in (left.round().max(0.0) as i32)..((left + wide).round() as i32).min(s.out_width) {
                    let value = sample(s, x + (px as f32 + 0.5 - left) / size - 0.5, y + (py as f32 + 0.5 - top) / size - 0.5);
                    over(&mut out[(py * s.out_width + px) as usize], shade(value, 1.0, 1.0 - boom * boom));
                }
            }
        }
    }

    if boom == 0.0 {
        // el bloque: 16 por 16 cuadritos, como en el juego
        let fall = 1.0 - smooth(t / 0.15);
        let unit = 7.0 * k * (1.0 + 0.18 * ((t - 0.45) / 0.15).clamp(0.0, 1.0));
        let (left, top) = (cx - unit * 8.0, cy - unit * 8.0 - fall * m);
        let alpha = smooth(t / 0.08);
        let mut block = |x: i32, y: i32, wide: i32, high: i32, color: u32| {
            let color = if blink { 0xFFFF_FFFF } else { color };
            square(s, out, left + x as f32 * unit, top + y as f32 * unit, wide as f32 * unit + 0.5, high as f32 * unit + 0.5, color, alpha);
        };
        block(0, 0, 16, 16, 0xFFD9_2B1C);
        for stripe in 0..4 {
            block(stripe * 4 + 3, 0, 1, 16, 0xFF8E_160E);
        }
        block(0, 5, 16, 6, 0xFFEC_E7DF);
        // las letras T N T
        for start in [1, 11] {
            block(start, 6, 4, 1, 0xFF15_1212);
            block(start + 1, 7, 2, 3, 0xFF15_1212);
        }
        block(6, 6, 1, 4, 0xFF15_1212);
        block(9, 6, 1, 4, 0xFF15_1212);
        block(7, 7, 1, 1, 0xFF15_1212);
        block(8, 8, 1, 1, 0xFF15_1212);
        // la mecha
        block(7, -3, 2, 3, 0xFF3A_3330);
    } else {
        // humo y fuego cuadrados
        for i in 0..70 {
            let angle = noise(i, 1, 3) * std::f32::consts::TAU;
            let far = (0.3 + noise(i, 2, 5)) * m * 1.1 * (1.0 - (1.0 - boom).powi(3));
            let side = (10.0 + 22.0 * noise(i, 3, 9)) * k * (1.0 - 0.5 * boom);
            let color = [0xFFFF_FFFF, 0xFFFF_B21E, 0xFFE8_4A12, 0xFF8C_8C8C, 0xFF55_5555][i as usize % 5];
            square(s, out, cx + angle.cos() * far * 1.3 - side / 2.0, cy + angle.sin() * far - side / 2.0, side, side, color, 1.0 - boom);
        }
    }
}

// se derrite como un líquido y gotea hasta un charco; al llegar, al revés, vuelve a tomar forma
fn melt(s: &Scene, out: &mut [u32], t: f32) {
    let (w, h, m) = (s.width as f32, s.height as f32, s.margin as f32);
    let floor = m + h + m * 0.7;
    let fade = 1.0 - smooth((t - 0.8) / 0.2);
    for px in 0..s.out_width {
        // cada columna empieza a caer en un momento distinto, y eso forma las gotas
        let x = (px - s.margin) as f32 / s.scale.max(0.01);
        let late = ((x * 0.045).sin() * 0.5 + (x * 0.113 + 2.0).sin() * 0.3 + 0.8).clamp(0.0, 1.6) * 0.2;
        let gone = ((t - late * 0.7) / (1.0 - late * 0.7)).clamp(0.0, 1.0);
        let top = m + gone * gone * (floor - m - 7.0 * s.scale);
        let bottom = m + h + smooth(gone * 1.7) * (floor - m - h) * (1.0 - late);
        let bottom = bottom.max(top + 7.0 * s.scale * fade);
        for py in (top.max(0.0) as i32)..(bottom.ceil() as i32).min(s.out_height) {
            let down = ((py as f32 + 0.5 - top) / (bottom - top).max(1.0)).clamp(0.0, 1.0);
            // ondas de lado, más fuertes cuanto más líquido está
            let wave = (py as f32 * 0.07 / s.scale.max(0.01) + t * 14.0).sin() * 9.0 * s.scale * gone;
            let from_x = (px - s.margin) as f32 + wave;
            if from_x < -0.5 || from_x > w - 0.5 {
                continue;
            }
            let value = sample(s, from_x, down * (h - 1.0));
            let shine = 1.0 + 0.25 * gone * (1.0 - (down - 0.1).abs() * 8.0).max(0.0);
            over(&mut out[(py * s.out_width + px) as usize], shade(value, shine, fade));
        }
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
        Kind::Tnt => tnt(&s, out, t),
        Kind::Melt => melt(&s, out, t),
    }
}

// SwiftTube: los cuadros de una imagen o un GIF, para la mascota y para el personaje propio
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, RgbaImage};
use std::io::Cursor;

pub(crate) struct Frames {
    pub width: u32,
    pub height: u32,
    // rgba sin premultiplicar, todos del mismo tamaño
    pub images: Vec<Vec<u8>>,
    // segundos por cuadro
    pub secs: f32,
}

fn fitted(width: u32, height: u32, side: u32) -> (u32, u32) {
    let scale = (side as f32 / width.max(height).max(1) as f32).min(1.0);
    (((width as f32 * scale).round() as u32).max(1), ((height as f32 * scale).round() as u32).max(1))
}

// un GIF o webp animado (o una imagen fija, que da un solo cuadro), sin pasar de `side` píxeles ni de `most` cuadros
#[allow(dead_code)]
pub(crate) fn animated(bytes: &[u8], side: u32, most: usize) -> Option<Frames> {
    let frames = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Gif => Some(image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok()?.into_frames()),
        image::ImageFormat::WebP => {
            let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
            decoder.has_animation().then(|| decoder.into_frames())
        }
        _ => None,
    };
    let mut images = Vec::new();
    let mut size = (0, 0);
    let mut total_ms = 0.0f32;
    let mut add = |picture: RgbaImage, images: &mut Vec<Vec<u8>>| {
        if images.is_empty() {
            size = fitted(picture.width(), picture.height(), side);
        }
        images.push(imageops::resize(&picture, size.0, size.1, FilterType::Triangle).into_raw());
    };
    match frames {
        Some(frames) => {
            for frame in frames.map_while(Result::ok).take(most) {
                let (numer, denom) = frame.delay().numer_denom_ms();
                let ms = numer as f32 / denom.max(1) as f32;
                // como los navegadores: un retardo casi nulo se toma como 100 ms
                total_ms += if ms < 20.0 { 100.0 } else { ms };
                add(frame.into_buffer(), &mut images);
            }
        }
        None => add(image::load_from_memory(bytes).ok()?.to_rgba8(), &mut images),
    }
    if images.is_empty() {
        return None;
    }
    let secs = (total_ms / 1000.0 / images.len() as f32).max(0.02);
    Some(Frames { width: size.0, height: size.1, images, secs })
}

// los cuadros de una hoja de sprites, cada uno de `height` píxeles de alto
#[allow(dead_code)]
pub(crate) fn sheet(bytes: &[u8], cols: u32, rows: u32, count: u32, height: u32, secs: f32) -> Option<Frames> {
    let all = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (cell_w, cell_h) = (all.width() / cols.max(1), all.height() / rows.max(1));
    if cell_w == 0 || cell_h == 0 {
        return None;
    }
    let width = ((cell_w as f32 * height as f32 / cell_h as f32).round() as u32).max(1);
    let images = (0..count.min(cols * rows))
        .map(|i| {
            let cell = imageops::crop_imm(&all, i % cols * cell_w, i / cols * cell_h, cell_w, cell_h).to_image();
            imageops::resize(&cell, width, height, FilterType::Triangle).into_raw()
        })
        .collect();
    Some(Frames { width, height, images, secs })
}

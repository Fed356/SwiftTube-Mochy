// SwiftTube: la vista previa de las animaciones de la ventanita, en Ajustes → Notificaciones. Cada animación se ve
// quieta y, al pasar el cursor por encima, se mueve con la canción que suena. Si no suena ninguna, usa a Pou y la
// canción "Prueba". La ventanita se dibuja una vez en un hilo y los cuadros se calculan solo mientras hay cursor encima.
use crate::gfx::{Gpu, ImageId, Renderer};
use crate::popup::{self, Shot};
use crate::popup_anim::{self, Kind};
use std::sync::{Arc, Mutex};
use std::time::Instant;

// la ventanita se dibuja a esta escala, con este margen alrededor para que quepan las animaciones (en píxeles de la vista previa)
pub(crate) const SCALE: f32 = 0.5;
pub(crate) const MARGIN: i32 = 70;

// la imagen de cuando no suena nada: cámbiala por la tuya en native/assets/preview/pou.png
static POU: &[u8] = include_bytes!("../../assets/preview/pou.png");

// segundos que se queda quieta la ventanita entre que llega y se va, y la pausa en blanco antes de repetir
const HOLD: f32 = 0.9;
const GAP: f32 = 0.4;

// la canción que se muestra: título, artistas y carátula
pub(crate) type Song = (String, String, String);

type Slot = Arc<Mutex<Option<(String, Shot)>>>;

pub(crate) struct AnimPreview {
    wake: Arc<dyn Fn() + Send + Sync>,
    slot: Slot,
    // de qué canción es lo que hay ahora, para saber cuándo rehacerlo
    key: Option<String>,
    shot: Option<Shot>,
    still: Option<ImageId>,
    live: Option<ImageId>,
    canvas: Vec<u32>,
    rgba: Vec<u8>,
    // Ajustes lo marca en cada cuadro en que se ven las vistas; si no se marca, se suelta todo
    seen: bool,
    hover: Option<usize>,
    playing: Option<(usize, Instant)>,
}

fn to_rgba(src: &[u32], dst: &mut Vec<u8>) {
    dst.clear();
    dst.reserve(src.len() * 4);
    for p in src {
        dst.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]);
    }
}

impl AnimPreview {
    pub(crate) fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            wake,
            slot: Arc::new(Mutex::new(None)),
            key: None,
            shot: None,
            still: None,
            live: None,
            canvas: Vec::new(),
            rgba: Vec::new(),
            seen: false,
            hover: None,
            playing: None,
        }
    }

    // Ajustes avisa de que las vistas se están dibujando y de cuál tiene el cursor encima
    pub(crate) fn show(&mut self, hover: Option<usize>) {
        self.seen = true;
        self.hover = hover;
    }

    // lo que mide cada vista, en píxeles lógicos
    pub(crate) fn size(&self) -> Option<(f32, f32)> {
        self.shot.as_ref().map(|s| ((s.width + 2 * MARGIN) as f32, (s.height + 2 * MARGIN) as f32))
    }

    // la imagen de la animación `index`: quieta, o en movimiento si es la que tiene el cursor encima
    pub(crate) fn image(&self, index: usize) -> Option<ImageId> {
        match (self.playing, self.live) {
            (Some((i, _)), Some(live)) if i == index => Some(live),
            _ => self.still,
        }
    }

    // se llama en cada cuadro; `song` da la que suena ahora y solo se pide cuando las vistas se están viendo
    pub(crate) fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer, song: impl FnOnce() -> Option<Song>) {
        if !std::mem::take(&mut self.seen) {
            self.release(renderer);
            return;
        }
        let song = song();
        let key = match &song {
            Some((title, artist, cover)) => format!("{title}\u{1}{artist}\u{1}{cover}"),
            None => "pou".to_string(),
        };
        if self.key.as_deref() != Some(key.as_str()) {
            self.key = Some(key.clone());
            self.drop_images(renderer);
            self.shot = None;
            self.prepare(key, song);
        }
        let arrived = self.slot.lock().ok().and_then(|mut slot| slot.take());
        if let Some((from, shot)) = arrived {
            if self.key.as_deref() == Some(from.as_str()) {
                self.shot = Some(shot);
                self.upload_still(gpu, renderer);
            }
        }
        self.step(gpu, renderer);
    }

    // arma la ventanita en un hilo, porque bajar la carátula y dibujar tarda un poco
    fn prepare(&self, key: String, song: Option<Song>) {
        let slot = self.slot.clone();
        let wake = self.wake.clone();
        let _ = std::thread::Builder::new().name("swifttube-vista-previa".into()).spawn(move || {
            let (title, artist, cover) = match song {
                Some((title, artist, cover)) => (title, artist, crate::notify::cover_bytes(&cover)),
                None => ("Prueba".to_string(), "SwiftTube".to_string(), None),
            };
            // sin canción, o si no se pudo bajar su carátula, sale Pou
            let cover = cover.unwrap_or_else(|| POU.to_vec());
            if let Some(shot) = popup::preview_shot(&title, &artist, Some(&cover), SCALE) {
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some((key, shot));
                }
                wake();
            }
        });
    }

    // la ventanita quieta, en el centro de un lienzo del mismo tamaño que el de la animación
    fn upload_still(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        let Some(shot) = &self.shot else { return };
        let (width, height) = (shot.width + 2 * MARGIN, shot.height + 2 * MARGIN);
        let mut canvas = vec![0u32; (width * height) as usize];
        for y in 0..shot.height {
            let from = (y * shot.width) as usize;
            let to = ((y + MARGIN) * width + MARGIN) as usize;
            canvas[to..to + shot.width as usize].copy_from_slice(&shot.pixels[from..from + shot.width as usize]);
        }
        to_rgba(&canvas, &mut self.rgba);
        self.still = Some(renderer.upload_image_premul(gpu, width as u32, height as u32, &self.rgba));
    }

    // mientras hay cursor encima: llega, se queda quieta, se va y vuelve a empezar, como la de verdad
    fn step(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        let Some(index) = self.hover.take() else {
            self.playing = None;
            return;
        };
        if self.playing.map(|p| p.0) != Some(index) {
            self.playing = Some((index, Instant::now()));
        }
        let (Some((_, start)), Some(shot)) = (self.playing, &self.shot) else { return };
        // las animaciones se numeran desde 1, igual que en la ventanita
        let Some(kind) = Kind::from_code(index as u8 + 1) else { return };
        let (width, height) = (shot.width + 2 * MARGIN, shot.height + 2 * MARGIN);
        let secs = kind.secs();
        let at = start.elapsed().as_secs_f32() % (secs * 2.0 + HOLD + GAP);
        let t = if at < secs {
            1.0 - at / secs
        } else if at < secs + HOLD {
            0.0
        } else {
            ((at - secs - HOLD) / secs).min(1.0)
        };
        self.canvas.resize((width * height) as usize, 0);
        popup_anim::frame(kind, &mut self.canvas, width, &shot.pixels, shot.width, MARGIN, t, SCALE);
        to_rgba(&self.canvas, &mut self.rgba);
        match self.live {
            Some(id) => {
                renderer.update_image_premul(gpu, id, width as u32, height as u32, &self.rgba);
            }
            None => self.live = Some(renderer.upload_image_premul(gpu, width as u32, height as u32, &self.rgba)),
        }
    }

    fn drop_images(&mut self, renderer: &mut Renderer) {
        for id in [self.still.take(), self.live.take()].into_iter().flatten() {
            renderer.remove_image(id);
        }
    }

    // al salir de Ajustes no se queda nada en memoria
    fn release(&mut self, renderer: &mut Renderer) {
        if self.key.is_none() && self.still.is_none() && self.live.is_none() {
            return;
        }
        self.drop_images(renderer);
        self.key = None;
        self.shot = None;
        self.playing = None;
        self.hover = None;
        self.canvas = Vec::new();
        self.rgba = Vec::new();
    }
}

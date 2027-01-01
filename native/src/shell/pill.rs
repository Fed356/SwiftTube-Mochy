// the floating player pill with the song, the transport, the modes and the panes, and the progress along its bottom edge

use super::{Metrics, PaneTab, Shell};
use crate::gfx::{Color, Gpu, Layer, Rect, Renderer, RuntimeShader, Scene, TextSystem};
use crate::theme::{font, GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, SURFACE, SWITCH_ON, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, image, paint, row, text, El, Id, Painter, Ui};
use crate::transport::{play_glyph, skip_glyph};
use crate::widgets::{bounce, hover};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

// SwiftTube: en Windows y Android el cambio entre la barra completa y la guardada usa la animacion 4, temblor y polvo:
// la que se va tiembla y se deshace, y la que llega se arma desde el polvo
const OUT: f32 = 1.0;
const IN: f32 = 0.8;

#[derive(Clone, Copy)]
struct Change {
    from: bool,
    to: bool,
    start: Instant,
}

thread_local! {
    static DUST: RefCell<Option<Rc<RuntimeShader>>> = RefCell::new(None);
    static SEEN: Cell<Option<bool>> = Cell::new(None);
    static CHANGE: Cell<Option<Change>> = Cell::new(None);
}

pub(super) fn prepare(gpu: &Gpu, renderer: &mut Renderer) {
    DUST.with(|dust| {
        if dust.borrow().is_none() {
            *dust.borrow_mut() = renderer.shader(gpu, DUST_SRC).ok();
        }
    });
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, m: &Metrics) {
    let target = shell.pill_hidden;
    if !cfg!(any(windows, target_os = "android")) || !super::settings_prefs::bar_dust_enabled(&shell.settings) {
        SEEN.with(|s| s.set(Some(target)));
        CHANGE.with(|c| c.set(None));
        bar(shell, ui, scene, text_system, main, m, target);
        return;
    }
    let mut change = CHANGE.with(Cell::get);
    if change.is_none() {
        let flipped = SEEN.with(Cell::get) == Some(!target);
        if flipped && super::settings_prefs::animations_enabled(&shell.settings) {
            change = Some(Change { from: !target, to: target, start: Instant::now() });
            CHANGE.with(|c| c.set(change));
        }
        SEEN.with(|s| s.set(Some(target)));
    }
    let Some(change) = change else {
        bar(shell, ui, scene, text_system, main, m, target);
        return;
    };
    ui.keep_moving();
    let passed = change.start.elapsed().as_secs_f32();
    let effect = DUST.with(|dust| dust.borrow().as_ref().map(|d| d.effect()));
    let Some(effect) = effect.filter(|_| passed < OUT + IN) else {
        CHANGE.with(|c| c.set(None));
        SEEN.with(|s| s.set(Some(change.to)));
        bar(shell, ui, scene, text_system, main, m, change.to);
        return;
    };
    let (hidden, t) = if passed < OUT { (change.from, passed / OUT) } else { (change.to, 1.0 - (passed - OUT) / IN) };
    // la capa es mas alta que la barra para que el polvo tenga sitio
    let area = Rect::new(main.x, 0.0, main.w, 220.0);
    let unit = scene.scale();
    let effect = effect
        .float2("size", area.w * unit, area.h * unit)
        .float2("center", area.w * 0.5 * unit, 54.0 * unit)
        .float("t", t.clamp(0.0, 1.0))
        .float("unit", unit);
    scene.push_layer(Layer::new(area).shader(effect));
    bar(shell, ui, scene, text_system, main, m, hidden);
    scene.pop_layer();
}

const DUST_SRC: &str = r#"
uniform shader content;
uniform float2 size;
uniform float2 center;
uniform float t;
uniform float unit;

float noise(float2 id, float salt) {
    return fract(sin(dot(id, float2(12.9898, 78.233)) + salt * 4.1) * 43758.5453);
}

half4 main(float2 p) {
    if (t <= 0.0) {
        return content.eval(p);
    }
    if (t < 0.4) {
        float grow = t / 0.4;
        float shake = sin(grow * 43.9823) * (6.0 + 30.0 * grow) * sqrt(grow) * unit;
        return content.eval(float2(p.x, p.y - shake));
    }
    float time = (t - 0.4) / 0.6;
    float rest = 1.0 - time;
    float burst = 1.0 - rest * rest * rest * rest;
    float cell = 3.0 * unit;
    float2 grain = floor(p / (cell * 3.0));
    float2 jitter = float2(noise(grain, 1.0) - 0.5, noise(grain, 2.0) - 0.5) * 60.0 * unit * burst;
    float2 q = center + (p - center) / (1.0 + 0.25 * burst) - float2(70.0, -45.0) * unit * time * time + jitter;
    float2 id = floor(q / cell);
    float life = min(time / (0.55 + 0.45 * noise(id, 5.0)), 1.0);
    float2 d = abs(fract(q / cell) - 0.5) * 2.0;
    if (life >= 1.0 || max(d.x, d.y) > 1.0 - 0.7 * life) {
        return half4(0.0);
    }
    float spark = max(1.0 - life * 5.0, 0.0) * 0.7;
    float ash = smoothstep(0.2, 0.8, life) * 0.8;
    float fade = 1.0 - life * life;
    half4 seen = content.eval(q);
    float3 color = mix(float3(seen.r, seen.g, seen.b), float3(0.59, 0.46, 0.36) * seen.a, ash);
    color = mix(color, float3(seen.a), spark);
    return half4(color * fade, seen.a * fade);
}
"#;

fn bar(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, m: &Metrics, hidden: bool) {
    // con un panel o los ajustes encima, deslizar ahí debe seguir desplazando la lista
    let free = !shell.settings_ui.open && !shell.sheet.is_open();
    if hidden {
        folded(shell, ui, scene, text_system, main, m, free);
        return;
    }
    if free {
        ui.swipeable(id("pill-body"));
    }
    // con el polvo encendido, el paso lo hace esa animacion
    let shown = if cfg!(any(windows, target_os = "android")) && super::settings_prefs::bar_dust_enabled(&shell.settings) { 1.0 } else { 1.0 - ui.flag(id("pill-folding"), false, 0.22) };
    let (height, button, play) = if m.compact { (54.0, 26.0, 28.0) } else { (60.0, 30.0, 32.0) };
    let song = shell.current.clone();
    let cover = song.as_ref().and_then(|s| shell.covers(scene.scale()).get(&s.thumbnail, 30.0, 30.0));
    // what an empty pill says
    let (title, artist, title_color) = match &song {
        Some(s) => (s.title.clone(), s.artist_names(), TEXT),
        None => ("No suena nada".to_string(), "Elige una canción".to_string(), TEXT_SECONDARY),
    };
    let art = match cover {
        Some(c) => image(c).size(30.0, 30.0).radius(9.0),
        None => row().size(30.0, 30.0).radius(9.0).center().no_shrink().bg(SURFACE).child(icon("music", 15.0, TEXT_SECONDARY)),
    };
    // while the song is still arriving the cover dims and breathes instead of showing a spinner
    let buffering = shell.buffering();
    let breath = ui.flag(id("pill-buffering"), buffering, 0.3);
    let pulse = 0.5 + 0.5 * (ui.time() * 4.0).sin();
    let art = div()
        .size(30.0, 30.0)
        .no_shrink()
        .radius(9.0)
        .clip()
        .child(art)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(breath * (0.3 + 0.25 * pulse))));
    let duration = shell.duration();
    let progress = if duration > 0.0 { (shell.position() / duration) as f32 } else { 0.0 };

    let chip_id = id("pill-chip");
    let chip_glow = hover(ui, chip_id);
    let chip_press = bounce(ui, chip_id, 1.0, 0.97);
    let chip = row()
        .id(chip_id)
        .gap(9.0)
        .pad(3.0, 8.0, 3.0, 3.0)
        .radius(999.0)
        .min_w(0.0)
        .bg(Color::WHITE.with_alpha(0.08 * chip_glow))
        .scale(chip_press)
        .child(art)
        .child(
            col()
                .gap(1.0)
                .min_w(0.0)
                .max_w(m.np_text)
                .child(text(title, font(12.0, title_color).lines(1)))
                .child(text(artist, font(10.5, TEXT_SECONDARY).lines(1))),
        );

    let play_id = id("pill-play");
    let play_glow = hover(ui, play_id);
    let play_scale = bounce(ui, play_id, 1.08, 0.88);
    // SwiftTube: el botón de play con el disco del color del tema
    let look = super::seekbar::buttons();
    let play_button = row()
        .id(play_id)
        .size(play, play)
        .radius(play * 0.5)
        .center()
        .no_shrink()
        .margin(0.0, 1.0, 0.0, 1.0)
        .bg(match look.play_disc {
            Some(disc) => disc.lerp(Color::WHITE, 0.12 * play_glow),
            None => Color::WHITE.with_alpha(0.11 * play_glow),
        })
        .scale(play_scale)
        .child(play_glyph(ui, play_id, shell.playing(), (14.0, 16.0), if look.play_disc.is_some() { look.play_glyph } else { Color::WHITE.with_alpha(0.94 + 0.06 * play_glow) }));

    let transport = row()
        .gap(3.0)
        .no_shrink()
        .child(skip_button(ui, id("pill-prev"), true, button))
        .child(play_button)
        .child(skip_button(ui, id("pill-next"), false, button));

    let pane_on = |tab: PaneTab| shell.pane == Some(tab);
    let modes = row()
        .gap(3.0)
        .no_shrink()
        .child(mode_button(ui, id("pill-shuffle"), "shuffle", button, shell.shuffle, false))
        .child(mode_button(ui, id("pill-repeat"), "repeat", button, shell.repeat, false))
        .child(mode_button(ui, id("pill-queue"), "queue", button, false, pane_on(PaneTab::Queue)))
        .child(mode_button(ui, id("pill-lyrics"), "lyrics", button, false, pane_on(PaneTab::Lyrics)));

    // SwiftTube: el volumen; el ajuste de Reproducción solo cambia si va de pie o acostado
    let vertical = super::settings_prefs::volume_vertical(&shell.settings);
    let volume = super::volume::mini(shell, ui, vertical, m.compact);

    // the line is two pixels, the box around it is taller so it's easy to hit, and it thickens under the pointer
    let seek = id("pill-seek");
    let thick = 2.0 + 1.5 * hover(ui, seek);
    let rail = div().absolute(None, Some(0.0), Some(0.0), Some(0.0)).h(thick).radius(thick * 0.5).bg(Color::WHITE.with_alpha(0.12)).clip().child(
        div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(progress.clamp(0.0, 1.0)).bg(Color::WHITE.with_alpha(0.92)),
    );
    // SwiftTube: la ola sobre la línea; sube al sonar y se aplana al pausar
    let part = progress;
    let wave_on = super::settings_prefs::wave_bar_enabled(&shell.settings);
    let amp = ui.flag(id("pill-wave"), wave_on && shell.playing(), 0.5);
    let wave_time = if super::settings_prefs::animations_enabled(&shell.settings) { ui.time() } else { 0.0 };
    let (wave_side, wave_bottom) = if super::seekbar::themed() { (18.0, 14.0) } else { (22.0, 7.0 + thick * 0.5) };
    let wave = div()
        .absolute(None, Some(wave_side), Some(wave_bottom), Some(wave_side))
        .h(thick * 0.5 + 10.0)
        .child(super::seekbar::wave(part, thick, amp, wave_time).w_full().h_full());
    // SwiftTube: en los temas con barrita propia va una línea con la perilla del tema (la caja sube un poco para que quepa)
    let progress = if super::seekbar::themed() {
        let fill = super::seekbar::bar(progress, shell.loaded_fraction(), thick, 18.0).w_full().h_full();
        div().id(seek).absolute(None, Some(18.0), Some(2.0), Some(18.0)).h(24.0).child(fill)
    } else {
        div().id(seek).absolute(None, Some(22.0), Some(7.0), Some(22.0)).h(8.0).child(rail)
    };

    let (gap, pad) = if m.compact { (4.0, (4.0, 7.0, 18.0, 5.0)) } else { (8.0, (5.0, 10.0, 20.0, 7.0)) };
    let pill = row()
        .id(id("pill-body"))
        .h(height)
        .min_w(0.0)
        .gap(gap)
        .pad(pad.0, pad.1, pad.2, pad.3)
        .radius(height * 0.5)
        .glass(GLASS_BLUR, GLASS_SATURATION)
        .bg(GLASS_TINT)
        .stroke(0.75, Color::WHITE.with_alpha(0.055))
        .shadow(12.0, 32.0, Color::BLACK.with_alpha(0.48))
        .clip()
        .child(chip)
        .child(transport)
        .child(div().size(1.0, 18.0).no_shrink().margin(0.0, 3.0, 0.0, 3.0).bg(Color::WHITE.with_alpha(0.16)))
        .child(modes)
        .child(volume)
        .child(fold_button(ui))
        .child(wave)
        .child(progress);

    let pill = pill.opacity(shown).offset(0.0, -14.0 * (1.0 - shown));
    // narrow windows keep the pill clear of the traffic lights, corner nav and custom window buttons
    let (left, right) = sides(shell, m);
    let bar = row().w_full().justify_center().pad(0.0, right, 0.0, left).child(pill);
    ui.render(scene, text_system, bar, Rect::new(main.x, 24.0, main.w, height));
}

fn sides(shell: &Shell, m: &Metrics) -> (f32, f32) {
    match (m.compact, shell.mac || crate::system::MOBILE) {
        (true, true) => (96.0, 16.0),
        (true, false) => (58.0, 124.0),
        _ => (24.0, 24.0),
    }
}

// el botón para guardar el panel: una cápsula delgada de pie junto al volumen, con una zona de toque algo más ancha
fn fold_button<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("pill-fold");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let arrow = paint(move |p: &mut Painter<'_>, r: Rect| {
        let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
        // una punta hacia arriba dibujada con puntitos
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let x = cx - 3.5 + 7.0 * t;
            let y = cy + 2.0 - 4.0 * (1.0 - (2.0 * t - 1.0).abs());
            p.scene.fill(Rect::new(x - 0.9, y - 0.9, 1.8, 1.8), 0.9, Color::WHITE.with_alpha(0.9));
        }
    });
    let capsule = div().absolute(Some(2.0), None, None, Some(4.0)).size(14.0, 30.0).radius(7.0).bg(Color::WHITE.with_alpha(0.12 + 0.1 * lit)).child(arrow.w_full().h_full());
    div().id(me).size(22.0, 34.0).no_shrink().scale(press).child(capsule)
}

// el panel guardado: solo la barra de avance, con la ola por debajo
fn folded(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, m: &Metrics, free: bool) {
    let duration = shell.duration();
    let progress = if duration > 0.0 { (shell.position() / duration) as f32 } else { 0.0 };
    let area = id("pill-folded");
    if free {
        ui.swipeable(area);
    }
    let shown = if cfg!(any(windows, target_os = "android")) && super::settings_prefs::bar_dust_enabled(&shell.settings) { 1.0 } else { ui.flag(id("pill-folding"), true, 0.22) };
    let thick = 3.5;
    let wave_on = super::settings_prefs::wave_bar_enabled(&shell.settings);
    let amp = ui.flag(id("pill-wave"), wave_on && shell.playing(), 0.5);
    let wave_time = if super::settings_prefs::animations_enabled(&shell.settings) { ui.time() } else { 0.0 };
    // la línea queda a 14 del borde de arriba y la ola empieza ahí mismo
    let wave = div()
        .absolute(Some(14.0), Some(18.0), None, Some(18.0))
        .h(thick * 0.5 + 16.0)
        .child(super::seekbar::wave_below(progress, thick, amp, wave_time).w_full().h_full());
    let line = if super::seekbar::themed() {
        super::seekbar::bar(progress, shell.loaded_fraction(), thick, 18.0).w_full().h_full()
    } else {
        div().w_full().h_full().child(
            div().absolute(Some(12.0 - thick * 0.5), Some(0.0), None, Some(0.0)).h(thick).radius(thick * 0.5).bg(Color::WHITE.with_alpha(0.2)).clip().child(
                div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(progress.clamp(0.0, 1.0)).bg(Color::WHITE),
            ),
        )
    };
    let seek = div().id(id("pill-seek")).absolute(Some(2.0), Some(18.0), None, Some(18.0)).h(24.0).child(line);
    // el mismo ancho que tenía el panel; con el interruptor (Windows) el triple, sin tapar los botones de las esquinas
    let base = shell.pill_rect.map_or(460.0, |r| r.w);
    let wide = cfg!(any(windows, target_os = "android")) && super::settings_prefs::wide_bar_enabled(&shell.settings);
    let width = if wide { (base * 3.0).min(main.w - 16.0) } else { base };
    let holder = div().id(area).w(width).h(44.0).child(wave).child(seek).opacity(shown);
    let (left, right) = if wide { (8.0, 8.0) } else { sides(shell, m) };
    let bar = row().w_full().justify_center().pad(0.0, right, 0.0, left).child(holder);
    ui.render(scene, text_system, bar, Rect::new(main.x, if wide { 54.0 } else { 24.0 }, main.w, 44.0));
}

// shuffle, repeat and the pane buttons, a dot under the ones that are on and a filled disc for the open pane
fn mode_button<'a>(ui: &mut Ui, me: Id, name: &'static str, size: f32, on: bool, pane: bool) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let lit = if on || pane { 1.0 } else { h };
    let bg = if pane { SWITCH_ON } else { Color::WHITE.with_alpha(0.11 * h) };
    row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(icon(name, 14.0, Color::WHITE.with_alpha(0.72 + 0.28 * lit)))
        .child_if(on, || div().absolute(None, None, Some(2.0), Some((size - 3.5) * 0.5)).size(3.5, 3.5).radius(1.75).bg(Color::WHITE))
}

// the phone's skip, its triangles run one step per press on a disc that lights under the pointer
fn skip_button<'a>(ui: &mut Ui, me: Id, backwards: bool, size: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let pressed = ui.clicked(me);
    let glyph = skip_glyph(ui, me, backwards, pressed, (17.0, 12.0), Color::WHITE.with_alpha(0.72 + 0.28 * lit));
    row().id(me).size(size, size).radius(size * 0.5).center().no_shrink().bg(Color::WHITE.with_alpha(0.11 * lit)).scale(press).child(glyph)
}

// SwiftTube: la forma de la ola de la barra de tiempo, igual en el mini reproductor y en la ventanita.
// `u` va de 0 a 1 a lo largo de lo ya reproducido y devuelve la altura, también de 0 a 1; `phase` separa la ola de atrás
pub(crate) fn height(u: f32, time: f32, phase: f32) -> f32 {
    let bump = |center: f32, width: f32| (-((u - center) / width).powi(2)).exp();
    let big = bump(0.62 + 0.2 * (time * 1.3 + phase).sin(), 0.17) * (0.8 + 0.2 * (time * 3.1 + phase).sin());
    let small = 0.65 * bump(0.3 + 0.18 * (time * 1.9 + phase * 2.0).sin(), 0.13) * (0.75 + 0.25 * (time * 4.2 + phase).cos());
    // pegada a la línea en las dos puntas
    let edge = (u.min(1.0 - u) / 0.1).clamp(0.0, 1.0);
    big.max(small) * edge
}

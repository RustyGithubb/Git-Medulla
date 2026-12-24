//! essai-hayro <pdf> <préfixe de sortie> <échelle> [pages à garder…]
mod mesure;
use std::time::Instant;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let scale: f32 = a[3].parse().unwrap();
    let start = Instant::now();
    let pdf = match Pdf::new(std::fs::read(&a[1]).unwrap()) {
        Ok(p) => p,
        Err(e) => return println!("hayro : refusé proprement : {e:?}"),
    };
    let (settings, cache) = (InterpreterSettings::default(), RenderCache::new());
    let size = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE, ..Default::default() };
    let pages = pdf.pages();
    let page = |i: usize| {
        let p = render(&pages[i], &cache, &settings, &RenderSettings::default(), &size);
        let (w, h) = (p.width().into(), p.height().into());
        // Fond blanc opaque : rien à dé-multiplier.
        mesure::Page { w, h, rgba: p.data_as_u8_slice().to_vec() }
    };
    mesure::run("hayro", start, pages.len(), page, &a[2], &a[4..].iter().map(|n| n.parse().unwrap()).collect::<Vec<_>>());
}

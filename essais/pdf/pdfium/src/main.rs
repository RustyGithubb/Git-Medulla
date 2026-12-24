//! essai-pdfium <pdf> <préfixe de sortie> <échelle> [pages à garder…]
//! `PDFIUM` : dossier de la bibliothèque native.
mod mesure;
use std::time::Instant;

use pdfium_render::prelude::*;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let scale: f32 = a[3].parse().unwrap();
    let start = Instant::now();
    let dir = std::env::var("PDFIUM").unwrap();
    let pdfium = Pdfium::new(Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&dir)).unwrap());
    let doc = match pdfium.load_pdf_from_file(&a[1], None) {
        Ok(d) => d,
        Err(e) => return println!("pdfium : refusé proprement : {e:?}"),
    };
    let config = PdfRenderConfig::new().scale_page_by_factor(scale);
    let page = |i: usize| {
        let page = doc.pages().get(i as _).unwrap();
        let b = page.render_with_config(&config).unwrap();
        mesure::Page { w: b.width() as u32, h: b.height() as u32, rgba: b.as_rgba_bytes() }
    };
    mesure::run("pdfium", start, doc.pages().len() as usize, page, &a[2], &a[4..].iter().map(|n| n.parse().unwrap()).collect::<Vec<_>>());
}

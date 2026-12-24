//! Partie commune aux deux essais : temps, mémoire, images non vides.
use std::time::Instant;

pub struct Page {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// Rend toutes les pages ; garde en PNG celles demandées.
pub fn run(name: &str, start: Instant, count: usize, mut page: impl FnMut(usize) -> Page, out: &str, keep: &[usize]) {
    let (mut first, mut worst, mut total) = (0.0, 0.0f64, 0.0);
    for i in 0..count {
        let t = Instant::now();
        let p = page(i);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        total += ms;
        worst = worst.max(ms);
        if i == 0 {
            first = start.elapsed().as_secs_f64() * 1000.0;
        }
        assert!(p.rgba.chunks(4).any(|c| c[0] < 250), "page {} vide", i + 1);
        if keep.contains(&(i + 1)) {
            image::RgbaImage::from_raw(p.w, p.h, p.rgba).unwrap().save(format!("{out}-{name}-p{}.png", i + 1)).unwrap();
        }
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mem = status.lines().find(|l| l.starts_with("VmHWM")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024;
    println!("{name:7} {count:3} pages | première {first:6.1} ms | pire {worst:6.1} ms | total {total:7.0} ms | mémoire max {mem} Mo");
}

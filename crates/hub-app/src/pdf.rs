//! Un PDF ouvert : ses pages sont dessinées à la demande, dans un fil à part.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use eframe::egui::{self, ColorImage};

use crate::render;

/// Numéro de page à partir de 0, et taille en pixels.
pub type Wanted = (usize, (u32, u32));

pub enum Event {
    /// Taille de chaque page, en points.
    Opened(Result<Vec<egui::Vec2>, String>),
    Page(Wanted, Result<ColorImage, String>),
}

#[derive(Default)]
struct Todo {
    pages: Vec<Wanted>,
    current: Option<Wanted>,
    closed: bool,
}

type Shared = Arc<(Mutex<Todo>, Condvar)>;

fn lock(shared: &Shared) -> MutexGuard<'_, Todo> {
    shared.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// L'abandonner arrête le dessin des pages en attente.
pub struct Book {
    shared: Shared,
    rx: Receiver<Event>,
}

impl Book {
    pub fn open(ctx: &egui::Context, file: &Path) -> Book {
        let (tx, rx) = mpsc::channel();
        let shared = Shared::default();
        let (ctx, todo, file) = (ctx.clone(), shared.clone(), file.to_path_buf());
        let work = move || {
            let send = |e| {
                let sent = tx.send(e).is_ok();
                ctx.request_repaint();
                sent
            };
            let pdf = match render::guarded(&file, || render::open_pdf(&file)) {
                Ok(pdf) => pdf,
                Err(e) => {
                    send(Event::Opened(Err(e)));
                    return;
                }
            };
            let sizes = catch_unwind(AssertUnwindSafe(|| pdf.pages().iter().map(|p| page_size(p.render_dimensions())).collect()));
            if !send(Event::Opened(sizes.map_err(|_| render::damaged()))) {
                return;
            }
            loop {
                let next = {
                    let mut t = lock(&todo);
                    t.current = None;
                    while t.pages.is_empty() && !t.closed {
                        t = todo.1.wait(t).unwrap_or_else(PoisonError::into_inner);
                    }
                    if t.closed {
                        return;
                    }
                    let next = t.pages.remove(0);
                    t.current = Some(next);
                    next
                };
                let image = catch_unwind(AssertUnwindSafe(|| match pdf.pages().get(next.0) {
                    Some(page) => render::pdf_image(page, next.1),
                    None => Err(render::damaged()),
                }));
                if !send(Event::Page(next, image.unwrap_or_else(|_| Err(render::damaged())))) {
                    return;
                }
            }
        };
        // Sans ce fil, le canal est fermé : `event` donne une erreur. Pile large, comme les aperçus.
        let _ = std::thread::Builder::new().stack_size(16 << 20).spawn(work);
        Book { shared, rx }
    }

    /// Remplace les pages en attente, la plus urgente en premier.
    pub fn want(&self, pages: Vec<Wanted>) {
        let mut t = lock(&self.shared);
        let current = t.current;
        t.pages = pages.into_iter().filter(|p| Some(*p) != current).collect();
        self.shared.1.notify_one();
    }

    /// `Err` : le fil s'est arrêté.
    pub fn event(&self) -> Result<Option<Event>, ()> {
        match self.rx.try_recv() {
            Ok(e) => Ok(Some(e)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(()),
        }
    }
}

impl Drop for Book {
    fn drop(&mut self) {
        lock(&self.shared).closed = true;
        self.shared.1.notify_one();
    }
}

/// A4 si la page annonce une taille absurde : son dessin échouera, pas la mise en page.
fn page_size((w, h): (f32, f32)) -> egui::Vec2 {
    let sane = w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && (0.01..100.0).contains(&(w / h));
    if sane { egui::vec2(w, h) } else { egui::vec2(595.0, 842.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn docs(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/docs").join(name)
    }

    fn next(book: &Book) -> Event {
        book.rx.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    #[test]
    fn cinquante_pages_et_la_premiere_dessinee_hors_du_fil() {
        let book = Book::open(&egui::Context::default(), &docs("50-pages.pdf"));
        let Event::Opened(Ok(sizes)) = next(&book) else { panic!() };
        assert_eq!(sizes.len(), 50);
        book.want(vec![(0, (300, 424))]);
        let Event::Page(wanted, Ok(image)) = next(&book) else { panic!() };
        assert_eq!(wanted, (0, (300, 424)));
        assert!(image.pixels.iter().any(|p| p.r() < 128), "page vide");
        // Page absente : une erreur, et le livre continue.
        book.want(vec![(99, (10, 10)), (49, (30, 42))]);
        assert!(matches!(next(&book), Event::Page((99, _), Err(_))));
        assert!(matches!(next(&book), Event::Page((49, _), Ok(_))));
    }

    #[test]
    fn fermer_arrete_le_dessin() {
        let book = Book::open(&egui::Context::default(), &docs("50-pages.pdf"));
        next(&book);
        book.want((0..50).cycle().take(5000).map(|p| (p, (1500, 2100))).collect());
        let shared = Arc::downgrade(&book.shared);
        drop(book);
        let start = Instant::now();
        while shared.strong_count() > 0 {
            assert!(start.elapsed() < Duration::from_secs(5), "le fil tourne encore");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn protege_ou_abime_explique() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("a.pdf");
        std::fs::write(&bad, "%PDF-1.4 rien").unwrap();
        for (file, message) in [(docs("protege.pdf"), "Protégé par un mot de passe"), (bad, "Fichier abîmé"), (dir.path().join("absent.pdf"), "Fichier inaccessible")] {
            let Event::Opened(Err(e)) = next(&Book::open(&egui::Context::default(), &file)) else { panic!("{message}") };
            assert_eq!(e, message);
        }
    }
}

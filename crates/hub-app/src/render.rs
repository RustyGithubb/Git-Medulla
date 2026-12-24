//! Aperçus et images des documents, calculés hors du fil de l'interface.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::markdown;
use eframe::egui::{self, ColorImage};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use hub_core::documents::{self, Document, Kind};
use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType};

/// Un document à une date donnée et une taille d'aperçu : si l'un change, l'aperçu est refait.
pub type Key = (std::path::PathBuf, Option<SystemTime>, u64, (u32, u32));

pub fn key(d: &Document, size: (u32, u32)) -> Key {
    (d.path.clone(), d.modified, d.size, size)
}

pub enum Preview {
    Page(ColorImage),
    /// Début d'un document Markdown.
    Text(String),
}

/// Aperçus demandés page par page ; l'abandonner arrête les calculs en attente.
pub struct Previews {
    tx: Sender<(Document, (u32, u32))>,
    rx: Receiver<(Key, Result<Preview, String>)>,
}

impl Previews {
    pub fn start(ctx: &egui::Context) -> Previews {
        let (tx, todo) = mpsc::channel::<(Document, (u32, u32))>();
        let (done, rx) = mpsc::channel();
        let todo = Arc::new(Mutex::new(todo));
        // Deux fils : un fichier très lent ne bloque pas les autres aperçus.
        for _ in 0..2 {
            let (todo, done, ctx) = (todo.clone(), done.clone(), ctx.clone());
            // Pile large : un PDF peut imbriquer beaucoup d'éléments.
            let _ = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
                loop {
                    let next = todo.lock().map(|t| t.recv());
                    let Ok(Ok((document, size))) = next else { return };
                    if done.send((key(&document, size), preview(&document, size))).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Previews { tx, rx }
    }

    /// `size` : place disponible, en pixels.
    pub fn ask(&self, document: &Document, size: (u32, u32)) {
        let _ = self.tx.send((document.clone(), size));
    }

    pub fn received(&self) -> impl Iterator<Item = (Key, Result<Preview, String>)> + '_ {
        self.rx.try_iter()
    }
}

fn preview(document: &Document, size: (u32, u32)) -> Result<Preview, String> {
    guarded(&document.path, || match document.kind {
        Kind::Pdf => first_page(&document.path, size).map(Preview::Page),
        Kind::Image => decode(&document.path).map(|i| Preview::Page(to_egui(&reduced(&i, size)))),
        Kind::Markdown | Kind::Other => beginning(&document.path).map(Preview::Text),
    })
}

/// Un fichier piégé ou abîmé donne une erreur, jamais un arrêt de l'app.
pub fn guarded<T>(file: &Path, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if documents::is_missing_lfs(file) {
        return Err(t!("Pas encore récupéré", "Not downloaded yet").to_owned());
    }
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(damaged()))
}

pub fn damaged() -> String {
    t!("Fichier abîmé", "Damaged file").to_owned()
}

fn unreadable(_: std::io::Error) -> String {
    t!("Fichier inaccessible", "File not accessible").to_owned()
}

/// Au-delà, le PDF n'est pas chargé en mémoire.
const PDF_MAX: u64 = 512 << 20;

/// Un PDF sans page est une erreur : un fichier coupé en route s'ouvre ainsi.
pub fn open_pdf(file: &Path) -> Result<Pdf, String> {
    if file.metadata().map_err(unreadable)?.len() > PDF_MAX {
        return Err(t!("PDF trop gros pour le Hub", "PDF too large for the Hub").to_owned());
    }
    let pdf = Pdf::new(std::fs::read(file).map_err(unreadable)?).map_err(|e| match e {
        LoadPdfError::Decryption(_) => t!("Protégé par un mot de passe", "Password protected").to_owned(),
        LoadPdfError::Invalid => damaged(),
    })?;
    if pdf.pages().is_empty() { Err(t!("Aucune page", "No page").to_owned()) } else { Ok(pdf) }
}

/// Page à la plus grande taille qui tient dans `size`.
pub fn pdf_image(page: &Page, size: (u32, u32)) -> Result<ColorImage, String> {
    let (w, h) = page.render_dimensions();
    let scale = (size.0 as f32 / w).min(size.1 as f32 / h);
    if !(scale.is_finite() && scale > 0.0 && w * scale >= 1.0 && h * scale >= 1.0) {
        return Err(damaged());
    }
    let settings = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    let image = hayro::render(page, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &settings);
    Ok(ColorImage::from_rgba_premultiplied([image.width().into(), image.height().into()], image.data_as_u8_slice()))
}

fn first_page(file: &Path, size: (u32, u32)) -> Result<ColorImage, String> {
    pdf_image(&open_pdf(file)?.pages()[0], size)
}

/// Au-delà, l'image décodée prendrait trop de mémoire.
const IMAGE_MAX: u64 = 512 << 20;

/// Image droite, même si l'appareil photo l'a enregistrée tournée.
fn decode(file: &Path) -> Result<DynamicImage, String> {
    let explain = |e: image::ImageError| match e {
        image::ImageError::Limits(_) => t!("Image trop grande", "Image too large").to_owned(),
        _ => damaged(),
    };
    // Le contenu fait foi, pas l'extension.
    let reader = ImageReader::open(file).and_then(ImageReader::with_guessed_format).map_err(unreadable)?;
    let mut decoder = reader.into_decoder().map_err(explain)?;
    let orientation = decoder.orientation().map_err(explain)?;
    // `from_decoder` réserve la taille annoncée sans la contrôler : un en-tête abîmé arrêterait l'app.
    if decoder.total_bytes() > IMAGE_MAX {
        return Err(t!("Image trop grande", "Image too large").to_owned());
    }
    let mut image = DynamicImage::from_decoder(decoder).map_err(explain)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Réduite pour tenir dans `size`, jamais agrandie.
fn reduced(image: &DynamicImage, size: (u32, u32)) -> DynamicImage {
    if image.width() <= size.0 && image.height() <= size.1 { image.clone() } else { image.resize(size.0.max(1), size.1.max(1), FilterType::Triangle) }
}

fn to_egui(image: &DynamicImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], &image.to_rgba8())
}

/// Image du lecteur.
pub struct Picture {
    /// Taille d'origine, en pixels.
    pub size: (u32, u32),
    /// De la plus grande à la plus petite, chacune deux fois moins large : une image très réduite
    /// à l'écran resterait sinon crénelée.
    pub levels: Vec<ColorImage>,
}

/// `max` : plus grand côté accepté par la carte graphique.
pub fn picture(file: &Path, max: u32) -> Result<Picture, String> {
    guarded(file, || {
        let image = decode(file)?;
        let size = (image.width(), image.height());
        let mut level = if size.0.max(size.1) > max { reduced(&image, (max, max)) } else { image };
        let mut levels = vec![to_egui(&level)];
        while level.width().max(level.height()) > 1024 && levels.len() < 5 {
            level = level.thumbnail_exact((level.width() / 2).max(1), (level.height() / 2).max(1));
            levels.push(to_egui(&level));
        }
        Ok(Picture { size, levels })
    })
}

/// Image d'un document, lue sans clic : un lien du disque pourrait mener hors du projet.
pub fn picture_inside(file: &Path, root: &Path, max: u32) -> Result<Picture, String> {
    let is_link = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
    if file.ancestors().take_while(|p| *p != root).any(is_link) {
        return Err(t!("Hors du projet", "Outside the project").to_owned());
    }
    picture(file, max)
}

fn too_long() -> String {
    t!("Texte trop long pour le Hub", "Text too long for the Hub").to_owned()
}

/// Au-delà, la mise en page figerait la fenêtre.
const TEXT_MAX: u64 = 1 << 20;

/// `root` : dossier du projet.
pub fn markdown(file: &Path, root: &Path) -> Result<Vec<markdown::Block>, String> {
    guarded(file, || {
        if file.metadata().map_err(unreadable)?.len() > TEXT_MAX {
            return Err(too_long());
        }
        let bytes = std::fs::read(file).map_err(unreadable)?;
        let text = String::from_utf8_lossy(&bytes);
        markdown::parse(text.trim_start_matches('\u{feff}'), file.parent().unwrap_or(root), root).ok_or_else(too_long)
    })
}

/// Début d'un fichier texte, au plus 3 000 octets.
fn beginning(file: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(file).and_then(|f| f.take(3000).read_to_end(&mut bytes)).map_err(unreadable)?;
    Ok(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').trim_end_matches('\u{fffd}').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(path: &Path) -> Document {
        Document { path: path.into(), name: String::new(), place: String::new(), kind: documents::kind(path).unwrap(), size: 0, modified: None }
    }

    #[test]
    fn premiere_page_du_pdf_hors_du_fil() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/docs/50-pages.pdf");
        let previews = Previews::start(&egui::Context::default());
        previews.ask(&document(&file), (288, 408));
        let (k, result) = previews.rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        assert_eq!(k.0, file);
        let Ok(Preview::Page(image)) = result else { panic!("pas d'image") };
        assert!(image.size[0] <= 288 && image.size[1] <= 408 && image.size[1] > 400);
        assert!(image.pixels.iter().any(|p| p.r() < 128), "page vide");
    }

    #[test]
    fn fichiers_illisibles_expliques() {
        let dir = tempfile::tempdir().unwrap();
        for (name, content, message) in [
            ("a.pdf", "pas un pdf", "Fichier abîmé"),
            ("b.png", "pas une image", "Fichier abîmé"),
            ("c.png", "version https://git-lfs.github.com/spec/v1\n", "Pas encore récupéré"),
        ] {
            let file = dir.path().join(name);
            std::fs::write(&file, content).unwrap();
            assert_eq!(preview(&document(&file), (100, 100)).err().unwrap(), message, "{name}");
        }
        // En-tête BMP de 30000 × 30000 points, sans contenu.
        let huge = dir.path().join("géante.bmp");
        let side = 30_000_i32.to_le_bytes();
        let header = [&b"BM"[..], &[0; 8], &[54, 0, 0, 0], &[40, 0, 0, 0], &side, &side, &[1, 0, 24, 0], &[0; 24]].concat();
        std::fs::write(&huge, header).unwrap();
        assert_eq!(preview(&document(&huge), (100, 100)).err().unwrap(), "Image trop grande");
        assert!(preview(&document(&dir.path().join("absent.pdf")), (100, 100)).is_err());
        assert!(guarded(dir.path(), || -> Result<(), String> { panic!("essai") }).is_err());
        // PDF coupé en route : le moteur l'accepte, avec 0 page.
        let whole = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/docs/50-pages.pdf")).unwrap();
        let cut = dir.path().join("coupé.pdf");
        std::fs::write(&cut, &whole[..30_000]).unwrap();
        assert_eq!(preview(&document(&cut), (100, 100)).err().unwrap(), "Aucune page");
    }

    #[test]
    fn image_4k_en_plusieurs_tailles() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Été 4K.png");
        image::RgbImage::from_pixel(3840, 2160, image::Rgb([10, 20, 30])).save(&file).unwrap();
        let p = picture(&file, 8192).unwrap();
        assert_eq!(p.size, (3840, 2160));
        assert_eq!(p.levels.iter().map(|l| l.size[0]).collect::<Vec<_>>(), [3840, 1920, 960]);
        assert_eq!(p.levels[2].pixels[0], egui::Color32::from_rgb(10, 20, 30));
        let p = picture(&file, 2048).unwrap();
        assert_eq!((p.size, p.levels[0].size[0]), ((3840, 2160), 2048), "réduite pour la carte graphique");
        let Preview::Page(small) = preview(&document(&file), (288, 408)).unwrap() else { panic!() };
        assert_eq!(small.size, [288, 162]);
    }
}

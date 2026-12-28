//! Travaux hors du fil de l'interface : recherche de projets, choix d'un dossier, ouverture.

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui;
use hub_core::config::Config;
use hub_core::projects::Kind;
use hub_core::projects::engines::{self, Detected, Engine};
use hub_core::projects::metadata::{self, Metadata};
use hub_core::projects::{self, Project, Scan};
use hub_core::{Result, vcs};

/// Résultat d'un travail, relevé à chaque image.
pub struct Job<T>(Receiver<T>);

pub enum Poll<T> {
    Waiting,
    Done(T),
    /// Le fil s'est arrêté sans réponse.
    Lost,
}

impl<T: Send + 'static> Job<T> {
    pub fn start(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        Job(rx)
    }

    pub fn poll(&self) -> Poll<T> {
        match self.0.try_recv() {
            Ok(v) => Poll::Done(v),
            Err(TryRecvError::Empty) => Poll::Waiting,
            Err(TryRecvError::Disconnected) => Poll::Lost,
        }
    }
}

/// Projets trouvés et leur moteur, dans le même ordre.
pub struct Found {
    pub scan: Scan,
    pub detected: Detected,
    pub engines: Vec<Result<Engine>>,
}

/// Moteur de chaque projet. Lit le disque.
pub fn resolve(projects: &[Project], config: &Config, detected: &Detected) -> Vec<Result<Engine>> {
    projects.iter().map(|p| engines::resolve_project(p, config, detected)).collect()
}

/// Recherche en cours ; l'abandonner l'arrête.
pub struct Scanning {
    pub job: Job<Found>,
    found: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    cancelled_at: Option<Instant>,
}

impl Scanning {
    pub fn start(ctx: &egui::Context, config: Config) -> Self {
        let (found, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (f, s) = (found.clone(), stop.clone());
        let job = Job::start(ctx, move || {
            let scan = projects::scan(&config.scan_dirs, |n| {
                f.store(n, Ordering::Relaxed);
                s.load(Ordering::Relaxed)
            });
            let detected = engines::detect();
            let engines = resolve(&scan.projects, &config, &detected);
            Found { scan, detected, engines }
        });
        Scanning { job, found, stop, cancelled_at: None }
    }

    pub fn found(&self) -> usize {
        self.found.load(Ordering::Relaxed)
    }

    pub fn cancel(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.cancelled_at.get_or_insert_with(Instant::now);
    }

    /// Annulée, mais bloquée par un disque qui ne répond pas.
    pub fn stuck(&self) -> bool {
        self.cancelled_at.is_some_and(|t| t.elapsed() >= Duration::from_secs(1))
    }
}

impl Drop for Scanning {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Taille des images gardées en mémoire : celle du grand format de l'accueil, sur un écran dense.
const THUMB: (u32, u32) = (640, 360);
/// Image de la page d'un projet, lue à son ouverture.
const COVER: (u32, u32) = (960, 540);

/// Fond de l'accueil : assez fin pour un grand écran, le grain du verre cache le reste.
const BACKDROP: (u32, u32) = (1600, 900);

/// Versions de chaque projet lues pour l'accueil.
const VERSIONS: usize = 4;

/// Projet, et dossier de son moteur pour y prendre l'écran de lancement.
#[derive(Clone)]
pub struct Pictured {
    pub project: Project,
    pub engine: Option<PathBuf>,
}

impl Pictured {
    fn image(&self, size: (u32, u32)) -> Option<egui::ColorImage> {
        metadata::thumbnails(&self.project, self.engine.as_deref()).iter().find_map(|f| picture(f, size, self.project.kind()))
    }
}

/// Informations lues projet par projet, au fil de l'eau.
pub enum Detail {
    /// L'image, et la même sous un verre dépoli. `None` : aucune image lisible.
    Thumbnail(PathBuf, Option<[egui::ColorImage; 2]>),
    /// `Ok(None)` : pas de dépôt Git.
    Git(PathBuf, Result<Option<vcs::Status>>),
    /// Dépôt GitHub, « propriétaire/nom ».
    Github(PathBuf, Option<String>),
    Metadata(PathBuf, Metadata),
    Versions(PathBuf, Vec<vcs::Version>),
}

/// Lecture des images, tailles et dates ; l'abandonner l'arrête.
pub struct Details {
    rx: Receiver<Detail>,
    stop: Arc<AtomicBool>,
}

impl Details {
    pub fn start(ctx: &egui::Context, projects: Vec<Pictured>) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (ctx, s) = (ctx.clone(), stop.clone());
        std::thread::spawn(move || {
            let stopped = || s.load(Ordering::Relaxed);
            let send = |d| {
                let _ = tx.send(d);
                ctx.request_repaint();
            };
            // Les images d'abord : mesurer un gros projet prend du temps.
            for p in &projects {
                if stopped() {
                    return;
                }
                let images = p.image(THUMB).map(|i| {
                    let frosted = crate::verre::card(&i);
                    [i, frosted]
                });
                send(Detail::Thumbnail(p.project.file.clone(), images));
            }
            for Pictured { project: p, .. } in &projects {
                if stopped() {
                    return;
                }
                if let Some(dir) = p.file.parent() {
                    let status = vcs::status(dir);
                    let versions = matches!(status, Ok(Some(_))).then(|| vcs::history(dir, VERSIONS));
                    let known = matches!(status, Ok(Some(_)));
                    send(Detail::Git(p.file.clone(), status));
                    send(Detail::Github(p.file.clone(), if known { vcs::github_repository(dir).ok().flatten() } else { None }));
                    // Une lecture ratée se voit sur la page du projet.
                    if let Some(Ok(h)) = versions {
                        send(Detail::Versions(p.file.clone(), h.entries.into_iter().map(|e| e.version).collect()));
                    }
                }
            }
            for Pictured { project: p, .. } in &projects {
                let Some(m) = metadata::measure(p, stopped) else { return };
                send(Detail::Metadata(p.file.clone(), m));
            }
        });
        Details { rx, stop }
    }

    pub fn received(&self) -> impl Iterator<Item = Detail> + '_ {
        self.rx.try_iter()
    }
}

impl Drop for Details {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Image du projet en grand. `None` : aucune image lisible.
pub fn cover(ctx: &egui::Context, project: Pictured) -> Job<Option<egui::ColorImage>> {
    Job::start(ctx, move || project.image(COVER))
}

/// Image du projet sous un verre dépoli, pour le fond de l'accueil.
pub fn backdrop(ctx: &egui::Context, project: Pictured) -> Job<Option<egui::ColorImage>> {
    Job::start(ctx, move || project.image(BACKDROP).map(|i| crate::verre::glass(&i)))
}

/// L'image d'une carte, et la même sous un verre dépoli. Hors du fil de l'interface.
pub fn still(file: &Path, kind: Kind) -> Option<[egui::ColorImage; 2]> {
    let image = picture(file, THUMB, kind)?;
    let frosted = crate::verre::card(&image);
    Some([image, frosted])
}

/// Comme `cover`, d'une image déjà connue.
pub fn cover_of(ctx: &egui::Context, image: PathBuf, kind: Kind) -> Job<Option<egui::ColorImage>> {
    Job::start(ctx, move || picture(&image, COVER, kind))
}

/// Comme `backdrop`, d'une image déjà connue.
pub fn scene_of(ctx: &egui::Context, image: PathBuf, kind: Kind) -> Job<Option<egui::ColorImage>> {
    Job::start(ctx, move || picture(&image, BACKDROP, kind).map(|i| crate::verre::glass(&i)))
}

/// Image d'un projet : la sienne, ou le logo de l'app sur un fond de sa couleur.
fn picture(file: &Path, size: (u32, u32), kind: Kind) -> Option<egui::ColorImage> {
    if kind == Kind::Plain { plate(&decode(file)?.to_rgba8(), size) } else { thumbnail(file, size) }
}

/// Le contenu fait foi, pas l'extension.
fn decode(file: &Path) -> Option<image::DynamicImage> {
    image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.decode().ok()
}

/// Logo posé sur une teinte proche de sa couleur majoritaire. `None` : logo vide.
fn plate(logo: &image::RgbaImage, (w, h): (u32, u32)) -> Option<egui::ColorImage> {
    // Démesurée, elle remplirait la mémoire en étant redimensionnée.
    if logo.width().max(logo.height()) > 8192 {
        return None;
    }
    let side = (h as f32 * (1.0 - crate::theme::GOLDEN)).round();
    let scale = side / logo.width().max(logo.height()) as f32;
    let fit = |n: u32| ((n as f32 * scale).round() as u32).max(1);
    let logo = image::imageops::resize(logo, fit(logo.width()), fit(logo.height()), image::imageops::FilterType::CatmullRom);

    // Couleur la plus présente, à 32 près, puis sa moyenne.
    let mut bins = std::collections::HashMap::<[u8; 3], (u32, [u32; 3])>::new();
    let solid = logo.pixels().filter(|p| p[3] > 200);
    for p in solid {
        let bin = bins.entry([p[0] / 32, p[1] / 32, p[2] / 32]).or_default();
        bin.0 += 1;
        (0..3).for_each(|i| bin.1[i] += u32::from(p[i]));
    }
    let full: u32 = bins.values().map(|b| b.0).sum();
    let (count, sum) = bins.into_values().max()?;
    let main = sum.map(|s| s as f32 / count as f32);
    let light = 0.299 * main[0] + 0.587 * main[1] + 0.114 * main[2] > 128.0;
    // Un simple tracé se perdrait dans une teinte trop proche.
    let drawn = f64::from(full) < 0.5 * f64::from(logo.width() * logo.height());
    let tint = main.map(|c| match (light, drawn) {
        (true, false) => c * 0.8,
        (true, true) => c * 0.25,
        (false, false) => c + (255.0 - c) * 0.12,
        (false, true) => c + (255.0 - c) * 0.7,
    });

    let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba([tint[0] as u8, tint[1] as u8, tint[2] as u8, 255]));
    // Dans la bande d'une page, le logo passerait sous les boutons : la teinte seule.
    if (w, h) != COVER {
        // Au milieu de ce que le nom laisse libre, en bas.
        let (x, y) = ((w - logo.width()) / 2, (h as f32 * 0.4) as i64 - i64::from(logo.height() / 2));
        image::imageops::overlay(&mut out, &logo, i64::from(x), y);
    }
    Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &out))
}

/// Image recadrée et redimensionnée. `None` : absente ou illisible.
pub fn thumbnail(file: &Path, size: (u32, u32)) -> Option<egui::ColorImage> {
    let image = decode(file)?;
    // Recadrée avant d'être redimensionnée : une image très allongée remplirait la mémoire.
    let (w, h) = (image.width(), image.height());
    let cw = w.min((u64::from(h) * u64::from(size.0) / u64::from(size.1)).max(1) as u32);
    let ch = h.min((u64::from(w) * u64::from(size.1) / u64::from(size.0)).max(1) as u32);
    let small = image.crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch).resize_exact(size.0, size.1, image::imageops::FilterType::Triangle).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([size.0 as usize, size.1 as usize], &small))
}

/// Fenêtre du système pour choisir un dossier, devant celle du Hub. `None` : annulé.
pub fn pick_folder(ctx: &egui::Context, frame: &eframe::Frame, title: &str) -> Job<Option<PathBuf>> {
    let dialog = rfd::FileDialog::new().set_title(title).set_parent(frame);
    Job::start(ctx, move || dialog.pick_folder())
}

/// La même pour un fichier, ouverte dans `dir`.
pub fn pick_file(ctx: &egui::Context, frame: &eframe::Frame, title: &str, dir: &Path) -> Job<Option<PathBuf>> {
    let dialog = rfd::FileDialog::new().set_title(title).set_directory(dir).set_parent(frame);
    Job::start(ctx, move || dialog.pick_file())
}

/// Durée pendant laquelle un arrêt en erreur de l'éditeur est vu comme un échec du démarrage.
const STARTUP: Duration = Duration::from_secs(10);

/// Attend la fermeture de l'éditeur. Réponse : la cause si le démarrage a échoué.
pub fn watch(ctx: &egui::Context, mut child: Child) -> Job<Option<String>> {
    let start = Instant::now();
    Job::start(ctx, move || {
        let failure = match child.wait() {
            Ok(status) if status.success() => None,
            Ok(status) => Some(status.to_string()),
            Err(e) => Some(e.to_string()),
        };
        failure.filter(|_| start.elapsed() < STARTUP)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vignette_recadree_ou_absente() {
        let dir = tempfile::tempdir().unwrap();
        let (good, bad) = (dir.path().join("Été.png"), dir.path().join("abîmée.png"));
        image::RgbImage::from_pixel(50, 200, image::Rgb([10, 20, 30])).save(&good).unwrap();
        std::fs::write(&bad, b"\x89PNG\r\n\x1a\nabime").unwrap();
        let t = thumbnail(&good, THUMB).unwrap();
        assert_eq!(t.size, [640, 360]);
        assert_eq!(t.pixels[0], egui::Color32::from_rgb(10, 20, 30));
        image::RgbImage::new(1, 20_000).save(&good).unwrap();
        assert_eq!(thumbnail(&good, THUMB).unwrap().size, [640, 360], "image très allongée");
        assert!(thumbnail(&bad, THUMB).is_none());
        assert!(thumbnail(&dir.path().join("absente.png"), THUMB).is_none());
    }

    #[test]
    fn logo_sur_une_teinte_de_sa_couleur() {
        let square =
            |inner: [u8; 4], outer: [u8; 4]| image::RgbaImage::from_fn(100, 100, |x, y| image::Rgba(if (30..70).contains(&x) && (30..70).contains(&y) { inner } else { outer }));
        let at = |i: &egui::ColorImage, x: usize, y: usize| i.pixels[y * i.size[0] + x];
        // Fond bleu, dessin blanc : une teinte bleue, un peu différente.
        let full = plate(&square([255; 4], [20, 60, 200, 255]), THUMB).unwrap();
        assert_eq!((full.size, at(&full, 320, 144)), ([640, 360], egui::Color32::WHITE));
        let tint = at(&full, 0, 0);
        assert!(tint.b() > tint.r() + 100 && tint != egui::Color32::from_rgb(20, 60, 200), "{tint:?}");
        // Un tracé blanc sur du vide reste lisible.
        let drawn = plate(&square([255; 4], [0; 4]), THUMB).unwrap();
        assert!(at(&drawn, 0, 0).r() < 80 && at(&drawn, 320, 144).r() > 250);
        assert!(plate(&image::RgbaImage::new(10, 10), THUMB).is_none(), "vide");
    }

    #[test]
    fn ecran_de_lancement_du_moteur_sans_image() {
        let dir = tempfile::tempdir().unwrap();
        let splash = dir.path().join("moteur/Engine/Content/Splash");
        std::fs::create_dir_all(&splash).unwrap();
        image::RgbImage::from_pixel(72, 37, image::Rgb([10, 20, 30])).save(splash.join("EdSplash.bmp")).unwrap();
        let project = Project { name: "Jeu".into(), file: dir.path().join("Jeu/Jeu.uproject"), engine_association: None, problem: None };
        let mut p = Pictured { project, engine: None };
        assert!(p.image(THUMB).is_none());
        p.engine = Some(dir.path().join("moteur"));
        assert_eq!(p.image(THUMB).unwrap().pixels[0], egui::Color32::from_rgb(10, 20, 30));
    }
}

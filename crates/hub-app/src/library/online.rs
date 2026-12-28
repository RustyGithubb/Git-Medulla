//! Projets du compte GitHub absents de cette machine : leur rangée sur l'accueil, et la page qui propose de les
//! télécharger. Un projet est désigné par l'adresse de son dépôt, partout où un projet d'ici l'est par son fichier.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, CornerRadius, Rect, RichText, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::github;

use super::cloning::Do;
use super::project::{self, since};
use super::{Cover, Library, Pick, Row, ago, size};
use crate::app::Page;
use crate::icons::{self, Icon};
use crate::jobs::{self, Job, Poll};
use crate::{theme, widgets};

/// Avant de redemander, sans connexion ou quand GitHub limite les demandes.
const RETRY: Duration = Duration::from_secs(300);
/// Images demandées en même temps.
const PICTURES: usize = 3;

type Listed = Result<Vec<github::Online>, github::Failure>;
type Picture = Option<(PathBuf, [egui::ColorImage; 2])>;

#[derive(Clone)]
pub(super) struct Entry {
    pub project: github::Online,
    /// Son image, sur le disque.
    file: Option<PathBuf>,
    /// La même, nette puis sous un verre dépoli.
    pub images: Option<[egui::TextureHandle; 2]>,
}

impl Entry {
    /// Page du dépôt sur GitHub.
    pub fn page(&self) -> &str {
        self.address().trim_end_matches(".git")
    }

    pub fn address(&self) -> &str {
        &self.project.repository.address
    }

    /// Taille et date.
    pub fn facts(&self) -> Vec<(&'static Icon, String)> {
        let weight = self.project.size.map_or_else(|| t!("Taille inconnue", "Unknown size").to_owned(), size);
        let date = self.project.repository.updated.map(|d| (&icons::CLOCK, ago(since(d))));
        [(&icons::DISK, weight)].into_iter().chain(date).collect()
    }
}

#[derive(Default)]
pub(super) struct Online {
    pub list: Vec<Entry>,
    /// Les projets d'ici ou le compte ont changé : à relire.
    pub due: bool,
    job: Option<(Job<Listed>, Arc<AtomicBool>)>,
    wait: Option<Instant>,
    /// Images déjà demandées, par adresse.
    asked: HashSet<String>,
    pictures: Vec<(String, Job<Picture>)>,
    /// Téléchargés depuis la dernière liste.
    pub arrived: HashSet<String>,
    /// Ceux d'entre eux que la recherche en cours connaît.
    covered: HashSet<String>,
    /// Celui dont la page est ouverte : il reste affiché même s'il quitte la liste.
    open: Option<Entry>,
}

impl Online {
    fn stop(&mut self) {
        if let Some((_, cancel)) = self.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Oublie tout : autre compte, ou option coupée.
    pub fn clear(&mut self) {
        self.stop();
        // Sa page peut être ouverte : se reconnecter ne la vide pas.
        *self = Online { due: true, open: self.open.take(), ..Default::default() };
    }

    /// Nom proposé une fois `arrived` téléchargé : celui de la page restée ouverte sur un autre projet.
    pub fn name_to_offer(&self, arrived: &str) -> String {
        self.open.as_ref().filter(|e| e.address() != arrived).map(|e| e.project.repository.name.clone()).unwrap_or_default()
    }

    fn receive(&mut self, found: Vec<github::Online>) {
        let mut old = std::mem::take(&mut self.list);
        self.list = found
            .into_iter()
            .map(|project| match old.iter().position(|e| e.project == project) {
                Some(i) => old.swap_remove(i),
                None => Entry { project, file: None, images: None },
            })
            .collect();
        // Celles en route ne sont pas redemandées.
        self.asked.retain(|a| self.pictures.iter().any(|(b, _)| a == b));
        let covered = std::mem::take(&mut self.covered);
        self.arrived.retain(|a| !covered.contains(a));
    }
}

impl Library {
    pub(super) fn update_online(&mut self, ctx: &egui::Context) {
        if !self.config.online {
            if self.online.job.is_some() || !self.online.due {
                self.online.clear();
            }
            return;
        }
        if let Some((job, _)) = &self.online.job {
            match job.poll() {
                Poll::Waiting => {}
                Poll::Done(Ok(found)) => {
                    self.online.job = None;
                    self.online.receive(found);
                }
                // La liste déjà lue reste ; la suivante attendra.
                Poll::Done(Err(_)) | Poll::Lost => {
                    (self.online.job, self.online.due) = (None, true);
                    self.online.wait = Some(Instant::now() + RETRY);
                    ctx.request_repaint_after(RETRY);
                }
            }
        }
        let Some(github) = self.accounts.github.clone() else { return };
        // Sans la liste des projets d'ici, tous sembleraient absents.
        let ready = self.online.due && self.online.job.is_none() && self.scanning.is_none() && self.scanned && !self.partial;
        if ready && self.online.wait.is_none_or(|t| Instant::now() >= t) {
            (self.online.due, self.online.wait) = (false, None);
            if github.account().is_some() {
                let here: Vec<PathBuf> = self.rows.iter().filter_map(|r| Some(r.project.file.parent()?.to_path_buf())).collect();
                self.online.covered = self.online.arrived.clone();
                let cancel = Arc::new(AtomicBool::new(false));
                let (stop, github) = (cancel.clone(), github.clone());
                self.online.job = Some((Job::start(ctx, move || github.online(&here, &stop)), cancel));
            }
        }
        self.update_pictures(ctx, github);
    }

    fn update_pictures(&mut self, ctx: &egui::Context, github: Arc<github::Github>) {
        let o = &mut self.online;
        for (address, job) in std::mem::take(&mut o.pictures) {
            match job.poll() {
                Poll::Waiting => o.pictures.push((address, job)),
                Poll::Done(Some((file, images))) => {
                    if let Some(e) = o.list.iter_mut().find(|e| e.address() == address) {
                        let load = |i| ctx.load_texture(&address, i, egui::TextureOptions::LINEAR);
                        (e.file, e.images) = (Some(file), Some(images.map(load)));
                        if let Some(open) = o.open.as_mut().filter(|open| open.address() == address) {
                            *open = e.clone();
                        }
                    }
                }
                Poll::Done(None) | Poll::Lost => {}
            }
        }
        while o.pictures.len() < PICTURES
            && let Some(e) = o.list.iter().find(|e| e.images.is_none() && !o.asked.contains(e.address()))
        {
            let (address, project) = (e.address().to_owned(), e.project.clone());
            o.asked.insert(address.clone());
            let github = github.clone();
            let job = Job::start(ctx, move || {
                let file = github.picture(&project).ok()??;
                let images = jobs::still(&file, project.kind)?;
                Some((file, images))
            });
            o.pictures.push((address, job));
        }
    }

    /// Projets en ligne à montrer sur l'accueil.
    pub(super) fn online_shown(&self) -> Vec<&Entry> {
        // Le même projet peut être ici sans venir de ce dépôt : une copie, une sauvegarde.
        let here: HashSet<String> = self.rows.iter().filter(|r| r.project.kind() == self.tab).map(|r| r.project.name.to_lowercase()).collect();
        let shown = |e: &&Entry| {
            e.project.kind == self.tab
                && !here.contains(&e.project.name.to_lowercase())
                && !self.online.arrived.contains(e.address())
                && hub_core::documents::matches(&e.project.name, &self.home.query)
        };
        self.online.list.iter().filter(shown).collect()
    }

    /// Image d'un projet en ligne, sur le disque.
    pub(super) fn online_image(&self, address: &Path) -> Option<PathBuf> {
        self.online.list.iter().chain(&self.online.open).find(|e| Path::new(e.address()) == address)?.file.clone()
    }

    /// Prépare la page d'un projet en ligne.
    pub fn enter_online(&mut self, address: &str) {
        self.online.open = self.online.list.iter().find(|e| e.address() == address).cloned();
        // Téléchargé puis supprimé : il peut l'être à nouveau.
        let gone = |dir: &Path| self.scanning.is_none() && !self.rows.iter().any(|r| r.project.file.starts_with(dir));
        if self.cloning.done(address).is_some_and(gone) {
            self.cloning.reset();
        }
        if let Some(e) = &self.online.open {
            self.tab = e.project.kind;
            let parent = self.config.scan_dirs.first().map(|d| d.display().to_string()).unwrap_or_default();
            self.cloning.prepare(&e.project.repository.name, parent);
        }
    }

    /// Image en grand et fond de la page, dès que l'image est là.
    fn online_images(&mut self, ctx: &egui::Context, address: &Path) {
        let Some(image) = self.online_image(address) else { return };
        let kind = self.tab;
        if self.scene.as_ref().is_none_or(|s| s.file != address) {
            let texture = self.hovered_scene(address);
            let job = texture.is_none().then(|| jobs::scene_of(ctx, image.clone(), kind));
            self.scene = Some(Cover { file: address.to_path_buf(), job, texture });
        }
        if self.cover.as_ref().is_none_or(|c| c.file != address) {
            self.cover = Some(Cover { file: address.to_path_buf(), job: Some(jobs::cover_of(ctx, image, kind)), texture: None });
        }
    }

    /// Renvoie la page suivante : le projet une fois arrivé, ou l'accueil.
    pub fn online_page(&mut self, ui: &mut egui::Ui, address: &str) -> Option<Page> {
        let ctx = ui.ctx().clone();
        let key = Path::new(address);
        self.reader = None;
        self.leave_hover(&ctx);
        self.online_images(&ctx, key);
        if self.scene.as_ref().is_some_and(|s| s.file == key && s.texture.is_some()) {
            // Ce fondu peindrait la couleur unie du fond par-dessus l'image.
            ui.spacing_mut().scroll.fade.strength = 0.0;
        }
        // Arrivé : sa vraie page prend la place.
        let done = self.cloning.done(address).map(Path::to_path_buf);
        let row = |dir: &PathBuf| self.rows.iter().find(|r: &&Row| r.project.file.starts_with(dir));
        if let Some(row) = done.as_ref().and_then(row) {
            return Some(Page::Project(row.project.file.clone()));
        }
        let entry = self.online.open.clone().filter(|e| e.address() == address);
        let texture = self.cover.as_ref().filter(|c| c.file == key).and_then(|c| c.texture.clone());
        let scanning = self.scanning.is_some();
        let (mut back, mut asked) = (None, None);
        super::scrolled(ui, "en-ligne", |ui| {
            ui.spacing_mut().item_spacing.y = theme::GAP_BLOCK;
            let Some(e) = &entry else {
                back = project::missing_page(ui);
                return;
            };
            let why = self.cloning.not_ready(address);
            let image = texture.as_ref().or(e.images.as_ref().map(|i| &i[0]));
            let (left, start) = band(ui, &e.project.name, image, why.as_deref());
            back = left;
            asked = start.then_some(Do::Start);
            widgets::card(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::GAP_ICON;
                    let r = &e.project.repository;
                    let open = if r.private { t!("privé", "private") } else { t!("public", "public") };
                    for (icon, text) in [(&icons::CLOUD, format!("GitHub · {} · {open}", r.owner))].into_iter().chain(e.facts()) {
                        icons::show(ui, icon, theme::ICON, theme::TEXT_MUTED());
                        ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
                        ui.add_space(theme::GAP);
                    }
                });
                asked = self.cloning.show_online(ui, address, &e.project.repository.name, scanning).or(asked.take());
            });
        });
        match asked {
            Some(Do::Start) => self.start_online(&ctx, address),
            Some(Do::Cancel) => self.cancel_cloning(),
            Some(Do::Connect) => self.wants_account = true,
            Some(Do::Choose) => {
                self.want = Some((Pick::CloneDir, t!("Dossier où télécharger le projet", "Folder to download the project into").to_owned()));
                ctx.request_repaint();
            }
            _ => {}
        }
        back.map(|keyboard| self.leave(key, keyboard))
    }

    /// Interrupteur des réglages.
    pub fn online_settings(&mut self, ui: &mut egui::Ui) {
        let mut on = self.config.online;
        let help = t!("Montre sur l'accueil tes projets en ligne qui ne sont pas sur cette machine", "Shows on the home page your online projects that are not on this computer");
        if crate::matiere::interrupteur(ui, &mut on, t!("Projets sur GitHub", "Projects on GitHub"), help, theme::ACCENT(), true).changed() || on != self.config.online {
            self.change(|c| c.online = on);
            self.online.clear();
        }
    }
}

/// Image et nom, comme sur la page d'un projet, avec « Télécharger » à la place de ses boutons.
/// Renvoie le retour demandé, au clavier ou non, et vrai s'il faut télécharger.
fn band(ui: &mut egui::Ui, name: &str, image: Option<&egui::TextureHandle>, why: Option<&str>) -> (Option<bool>, bool) {
    const GAP: f32 = theme::EDGE;
    let width = ui.available_width();
    let m = project::Band::new(width);
    let button = if m.below { vec2(width - 2.0 - 2.0 * GAP, 2.0 * theme::ROW_TALL) } else { Vec2::splat(m.open) };
    let height = m.image + 2.0 + if m.below { button.y + 2.0 * GAP } else { 0.0 };
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, height));
    let picture = Rect::from_min_size(rect.min + Vec2::splat(1.0), vec2(width - 2.0 - if m.below { 0.0 } else { button.x + 2.0 * GAP }, m.image));
    ui.painter().rect(rect, CornerRadius::same(theme::RADIUS_BLOCK), theme::SURFACE(), Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    project::cover(ui, picture, image, name, &m);
    let place = Rect::from_min_size(picture.min + Vec2::splat(theme::GAP_INSET), Vec2::splat(theme::ROW));
    let resp = icons::button(ui, place, &icons::BACK, t!("Retour à la bibliothèque (Échap)", "Back to the library (Esc)"), project::veil_color());
    let back = resp.clicked().then(|| resp.has_focus());
    let corner = rect.max - Vec2::splat(1.0 + GAP);
    let start = download(ui, Rect::from_min_max(corner - button, corner), why);
    // Le contenu a été placé à la main : la place est prise ici.
    ui.advance_cursor_after_rect(rect);
    (back, start)
}

/// Le gros bouton. `why` : la raison s'il est désactivé.
fn download(ui: &mut egui::Ui, rect: Rect, why: Option<&str>) -> bool {
    let label = t!("Télécharger", "Download");
    let on = why.is_none();
    let resp = ui.interact(rect, ui.scope_id().with("telecharger"), if on { egui::Sense::click() } else { egui::Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, label));
    let mix = if resp.is_pointer_button_down_on() {
        0.10
    } else if resp.hovered() {
        0.06
    } else {
        0.0
    };
    let p = ui.painter();
    let ink = if on { theme::BG() } else { theme::TEXT_DISABLED() };
    if on {
        p.rect_filled(rect, theme::RADIUS, theme::blend(theme::ACCENT(), theme::BG(), mix));
    } else {
        widgets::disabled_border(p, rect);
    }
    let (side, gap) = (theme::ICON_HUGE, theme::GAP);
    let text = p.layout_no_wrap(label.to_owned(), theme::title_font(theme::SECTION), ink);
    let top = rect.center().y - (side + gap + text.size().y) / 2.0;
    icons::paint(p, Rect::from_center_size(pos2(rect.center().x, top + side / 2.0), Vec2::splat(side)), &icons::GET, ink);
    p.galley(pos2(rect.center().x - text.size().x / 2.0, top + side + gap), text, ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    match why {
        Some(why) => {
            resp.on_hover_text(why);
            false
        }
        None => resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::projects::{Kind, Project};

    pub fn online(name: &str, size: Option<u64>) -> github::Online {
        let repository = github::Repository {
            name: name.into(),
            owner: "sacha-exemple".into(),
            private: true,
            updated: Some(std::time::SystemTime::now() - Duration::from_secs(90_000)),
            address: format!("https://github.com/sacha-exemple/{name}.git"),
        };
        github::Online::new(Kind::Unreal, name.into(), repository, size)
    }

    fn library(names: &[&str]) -> Library {
        let mut l = Library::with(Default::default(), None, None);
        (l.first_run, l.scanned) = (false, true);
        l.online.receive(names.iter().map(|n| online(n, None)).collect());
        l
    }

    /// Deux images de la page : textes montrés, et page demandée.
    fn show(l: &mut Library, mut page: impl FnMut(&mut Library, &mut egui::Ui) -> Option<Page>) -> (String, Option<Page>) {
        fn read(shape: &egui::Shape, all: &mut String) {
            match shape {
                egui::Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let (mut all, mut next) = (String::new(), None);
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200.0, 900.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| next = page(l, ui).or(next.take()));
            out.textures_delta.clear();
            all.clear();
            out.shapes.iter().for_each(|s| read(&s.shape, &mut all));
        }
        (all, next)
    }

    #[test]
    fn rangee_montree_selon_la_recherche_et_l_option() {
        let mut l = library(&["signal", "verger"]);
        let row = |l: &mut Library| show(l, |l, ui| l.page(ui, Kind::Unreal)).0;
        let text = row(&mut l);
        assert!(text.contains("Sur GitHub") && text.contains("signal") && text.contains("verger"), "{text}");
        l.home.query = "verg".into();
        let text = row(&mut l);
        assert!(!text.contains("signal") && text.contains("verger"), "{text}");
        l.home.query = "absent".into();
        let text = row(&mut l);
        assert!(!text.contains("Sur GitHub") && text.contains("Aucun projet ne porte ce nom"), "{text}");
        l.home.query.clear();
        l.online.arrived.insert(online("signal", None).repository.address);
        assert!(!row(&mut l).contains("signal"), "téléchargé, il quitte la rangée");
        let engine = Err(hub_core::Error::new("", ""));
        l.rows.push(Row { project: Project { name: "Verger".into(), file: "/p/Verger.uproject".into(), engine_association: None, problem: None }, engine });
        assert!(l.online_shown().is_empty(), "un projet d'ici du même nom : pas de doublon");
        l.rows.clear();
        l.config.online = false;
        l.update_online(&egui::Context::default());
        assert!(!row(&mut l).contains("Sur GitHub"));
        assert!(l.online.due, "rallumée, l'option relit la liste");
    }

    #[test]
    fn chaque_projet_dans_son_onglet() {
        let mut l = library(&["signal"]);
        for (kind, name) in [(Kind::Unity, "balise"), (Kind::Plain, "outil")] {
            let repository = online(name, None).repository;
            l.online.list.push(Entry { project: github::Online::new(kind, name.into(), repository, None), file: None, images: None });
        }
        for (name, file) in [("Verger", "/p/Verger.uproject"), ("Phare", "/p/Phare/ProjectSettings"), ("mon.app", "/p/mon.app/.git")] {
            let project = Project { name: name.into(), file: file.into(), engine_association: None, problem: None };
            l.rows.push(Row { project, engine: Err(hub_core::Error::new("moteur introuvable", "")) });
        }
        let all = ["Verger", "signal", "Phare", "balise", "mon.app", "outil"];
        for (kind, title, mine) in [(Kind::Unreal, "PROJETS UNREAL ENGINE", 0), (Kind::Unity, "PROJETS UNITY", 2), (Kind::Plain, "PROJETS", 4)] {
            l.home.query = "reste d'un autre onglet".into();
            l.home.tab = if kind == Kind::Unity { Kind::Plain } else { Kind::Unity };
            let (text, _) = show(&mut l, |l, ui| l.page(ui, kind));
            assert!(text.lines().any(|t| t == title), "{text}");
            for (n, name) in all.iter().enumerate() {
                assert_eq!(text.contains(name), (mine..mine + 2).contains(&n), "« {name} » dans {title} :\n{text}");
            }
        }
        // Sans moteur, rien ne manque pour ouvrir, et le retour mène au bon onglet.
        assert!(l.unopenable(1).is_some() && l.unopenable(2).is_none());
        let (text, _) = show(&mut l, |l, ui| l.project_page(ui, Path::new("/p/mon.app/.git")));
        assert!(text.contains("Ouvrir") && !text.contains("moteur introuvable") && !text.contains("Unreal"), "{text}");
        assert_eq!(l.leave(Path::new("/p/mon.app/.git"), false), Page::Library(Kind::Plain));
        show(&mut l, |l, ui| l.project_page(ui, Path::new("/p/Phare/ProjectSettings")));
        assert_eq!(l.leave(Path::new("/p/Phare/ProjectSettings"), false), Page::Library(Kind::Unity));
        l.config.unity = false;
        assert_eq!(l.leave(Path::new("/p/Phare/ProjectSettings"), false), Page::Library(Kind::Unreal), "onglet retiré");
        assert_eq!((Page::tabs(true).count(), Page::tabs(false).count()), (3, 2));
    }

    #[test]
    fn relire_la_liste_garde_les_images() {
        let ctx = egui::Context::default();
        let mut l = library(&["signal", "verger"]);
        let image = ctx.load_texture("t", egui::ColorImage::filled([1, 1], egui::Color32::WHITE), Default::default());
        l.online.list[0].images = Some([image.clone(), image]);
        let again: Vec<_> = l.online.list.iter().rev().map(|e| e.project.clone()).collect();
        l.online.receive(again);
        let kept: Vec<_> = l.online.list.iter().map(|e| (e.project.name.as_str(), e.images.is_some())).collect();
        assert_eq!(kept, [("verger", false), ("signal", true)]);
        // Téléchargé pendant une recherche qui ne le savait pas encore : il ne revient pas.
        let address = l.online.list[1].address().to_owned();
        l.online.arrived.insert(address.clone());
        l.online.receive(vec![online("signal", None)]);
        assert!(l.online_shown().is_empty());
        l.online.covered.insert(address);
        l.online.receive(vec![online("signal", None)]);
        assert_eq!(l.online_shown().len(), 1, "supprimé depuis, il revient");
    }

    #[test]
    fn la_page_propose_de_telecharger_puis_laisse_la_place_au_projet() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = library(&["signal"]);
        l.config.scan_dirs = vec![dir.path().into()];
        let address = l.online.list[0].address().to_owned();
        l.enter_online(&address);
        let page = |l: &mut Library| show(l, |l, ui| l.online_page(ui, &address));
        let (text, next) = page(&mut l);
        for word in ["Télécharger", "signal", "Taille inconnue", "Dans le dossier"] {
            assert!(text.contains(word), "« {word} » absent de :\n{text}");
        }
        assert!(next.is_none() && l.cloning.not_ready(&address).is_none());
        // Le compte change pendant que la page est ouverte.
        l.account_changed();
        assert!(page(&mut l).0.contains("signal"));
        std::fs::create_dir(dir.path().join("signal")).unwrap();
        l.enter_online(&address);
        l.cloning.arrive(dir.path().join("signal"), &address);
        assert!(l.cloning.not_ready(&address).is_some());
        assert!(page(&mut l).1.is_none(), "pas encore trouvé par la recherche");
        let file = dir.path().join("signal/Signal.uproject");
        l.rows.push(Row { project: Project { name: "Signal".into(), file: file.clone(), engine_association: None, problem: None }, engine: Err(hub_core::Error::new("", "")) });
        assert_eq!(page(&mut l).1, Some(Page::Project(file.clone())));
        l.cloning.seen(&file);
        assert!(l.cloning.at_rest());
    }
}

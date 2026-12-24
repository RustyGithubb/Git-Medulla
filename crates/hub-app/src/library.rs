//! Bibliothèque : dossiers à scanner, projets trouvés et leur moteur, ouverture.
//! La liste est volontairement simple : les étagères de la maquette viendront ensuite.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use eframe::egui::{self, RichText};
use hub_core::config::Config;
use hub_core::projects::engines::{self, Detected, Engine};
use hub_core::projects::metadata::Metadata;
use hub_core::projects::{Project, launch};
use hub_core::{Error, Result, vcs};

mod documents;
mod project;
mod reader;

use crate::app::Page;
use crate::jobs::{self, Detail, Details, Found, Job, Poll, Scanning};
use crate::{theme, widgets};

struct Row {
    project: Project,
    engine: Result<Engine>,
}

/// Image, état Git, taille et date, remplis au fil de la lecture.
#[derive(Default)]
struct Info {
    thumbnail: Option<egui::TextureHandle>,
    metadata: Option<Metadata>,
    git: Option<Result<Option<vcs::Status>>>,
}

enum Pick {
    ScanDir,
    /// Projet dont le moteur est cherché.
    Engine(Project),
}

pub struct Library {
    config: Config,
    /// `None` : réglages illisibles ou trop récents, rien ne doit être enregistré par-dessus.
    file: Option<PathBuf>,
    /// Problème de lecture ou d'écriture des réglages.
    config_error: Option<Error>,
    /// Problème du dernier dossier de moteur choisi, et projet concerné.
    engine_error: Option<(PathBuf, Error)>,
    /// Dernière ouverture ratée, et projet concerné.
    open_error: Option<(PathBuf, Error)>,
    /// Dossiers et listes de moteurs illisibles à la dernière recherche.
    warnings: Vec<Error>,
    detected: Detected,
    rows: Vec<Row>,
    scanning: Option<Scanning>,
    /// Une recherche est allée au bout, ou a été arrêtée.
    scanned: bool,
    /// Dernière recherche arrêtée avant la fin.
    partial: bool,
    pick: Option<(Pick, Job<Option<PathBuf>>)>,
    /// Choix demandé et titre de la fenêtre, ouverte à l'image suivante.
    want: Option<(Pick, String)>,
    /// Projets ouverts depuis le Hub, jusqu'à la fermeture de l'éditeur : évite un double lancement.
    opening: Vec<(PathBuf, Job<Option<String>>)>,
    first_run: bool,
    /// Par chemin du `.uproject`.
    infos: HashMap<PathBuf, Info>,
    details: Option<Details>,
    /// Seuls les projets masqués sont montrés.
    show_hidden: bool,
    /// Image du projet ouvert.
    cover: Option<Cover>,
    /// Projet quitté au clavier, qui reprend le focus dans la liste.
    returning: Option<PathBuf>,
    /// Documents du dernier projet ouvert.
    docs: Option<documents::Docs>,
    reader: Option<reader::Reader>,
}

struct Cover {
    file: PathBuf,
    job: Option<Job<Option<egui::ColorImage>>>,
    texture: Option<egui::TextureHandle>,
}

impl Library {
    pub fn new(ctx: &egui::Context) -> Library {
        let path = hub_core::paths::config_file();
        let (config, file, config_error) = match path.and_then(|p| Ok((Config::load(&p)?, p))) {
            Ok((loaded, path)) => (loaded.config, Some(path), loaded.warning),
            Err(e) => (Config::default(), None, Some(e)),
        };
        let mut library = Library::with(config, file, config_error);
        if !library.first_run {
            library.scan(ctx);
        }
        library
    }

    fn with(config: Config, file: Option<PathBuf>, config_error: Option<Error>) -> Library {
        Library {
            first_run: config.scan_dirs.is_empty(),
            config,
            file,
            config_error,
            engine_error: None,
            open_error: None,
            warnings: Vec::new(),
            detected: Detected::default(),
            rows: Vec::new(),
            scanning: None,
            scanned: false,
            partial: false,
            pick: None,
            want: None,
            opening: Vec::new(),
            infos: HashMap::new(),
            details: None,
            show_hidden: false,
            cover: None,
            returning: None,
            docs: None,
            reader: None,
        }
    }

    /// Prépare la page du projet qui s'ouvre : image en grand et documents.
    pub fn enter(&mut self, ctx: &egui::Context, file: &Path) {
        match &mut self.docs {
            Some(docs) if docs.project == file => docs.refresh(ctx),
            docs => *docs = Some(documents::Docs::new(ctx, file)),
        }
        if self.cover.as_ref().is_some_and(|c| c.file == file) {
            return;
        }
        if let Some(row) = self.rows.iter().find(|r| r.project.file == file) {
            self.cover = Some(Cover { file: file.to_path_buf(), job: Some(jobs::cover(ctx, row.project.clone())), texture: None });
        }
    }

    /// Enregistre. En cas d'échec, revient à `before` : un chemin impossible à écrire bloquerait
    /// sinon tous les enregistrements suivants.
    fn save(&mut self, before: Config) {
        if let Some(file) = &self.file {
            self.config_error = self.config.save(file).err();
            if self.config_error.is_some() {
                self.config = before;
            }
        }
    }

    /// Relève les travaux terminés, à chaque image.
    pub fn update(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some((kind, title)) = self.want.take() {
            self.pick = Some((kind, jobs::pick_folder(ctx, frame, &title)));
        }
        if let Some(s) = &self.scanning {
            match s.job.poll() {
                Poll::Waiting if s.stuck() => {
                    self.scanning = None;
                    self.partial = true;
                }
                Poll::Waiting => ctx.request_repaint_after(Duration::from_millis(100)),
                Poll::Done(found) => {
                    self.scanning = None;
                    self.finish(found);
                    self.details = Some(Details::start(ctx, self.rows.iter().map(|r| r.project.clone()).collect()));
                }
                Poll::Lost => {
                    self.scanning = None;
                    self.warnings = vec![Error::new(t!("La recherche s'est arrêtée. Relance-la.", "The search stopped. Run it again."), "fil de recherche interrompu")];
                }
            }
        }
        for detail in self.details.iter().flat_map(Details::received) {
            match detail {
                Detail::Thumbnail(file, image) => {
                    let texture = image.map(|i| ctx.load_texture(file.display().to_string(), i, egui::TextureOptions::LINEAR));
                    self.infos.entry(file).or_default().thumbnail = texture;
                }
                Detail::Git(file, status) => self.infos.entry(file).or_default().git = Some(status),
                Detail::Metadata(file, m) => self.infos.entry(file).or_default().metadata = Some(m),
            }
        }
        if let Some(docs) = &mut self.docs {
            docs.update(ctx);
        }
        if let Some(cover) = &mut self.cover
            && let Some(job) = &cover.job
        {
            match job.poll() {
                Poll::Waiting => {}
                Poll::Done(image) => {
                    cover.texture = image.map(|i| ctx.load_texture("image_du_projet", i, egui::TextureOptions::LINEAR));
                    cover.job = None;
                }
                Poll::Lost => cover.job = None,
            }
        }
        if let Some((kind, job)) = self.pick.take() {
            match job.poll() {
                Poll::Waiting => self.pick = Some((kind, job)),
                Poll::Done(Some(dir)) => self.picked(ctx, &kind, dir),
                Poll::Done(None) | Poll::Lost => {}
            }
        }
        let error = &mut self.open_error;
        self.opening.retain(|(file, job)| match job.poll() {
            Poll::Waiting => true,
            Poll::Done(Some(detail)) => {
                let e = Error::new(
                    t!("Unreal s'est arrêté au démarrage. Essaie d'ouvrir le projet depuis Unreal.", "Unreal stopped while starting. Try opening the project from Unreal."),
                    detail,
                );
                *error = Some((file.clone(), e));
                false
            }
            Poll::Done(None) | Poll::Lost => false,
        });
    }

    fn scan(&mut self, ctx: &egui::Context) {
        self.open_error = None;
        self.scanning = Some(Scanning::start(ctx, self.config.clone()));
    }

    fn finish(&mut self, Found { scan, detected, engines }: Found) {
        self.scanned = true;
        self.partial = scan.cancelled;
        // Arrêtée en route : la liste précédente est gardée si elle est plus complète.
        if scan.cancelled && scan.projects.len() < self.rows.len() {
            return;
        }
        self.warnings = scan.warnings;
        self.warnings.extend(detected.warnings.iter().cloned());
        self.detected = detected;
        // Relus juste après : une erreur passée ne doit pas rester affichée.
        self.infos.values_mut().filter(|i| matches!(i.git, Some(Err(_)))).for_each(|i| i.git = None);
        self.rows = scan.projects.into_iter().zip(engines).map(|(project, engine)| Row { project, engine }).collect();
    }

    /// Retrouve le moteur de chaque projet (lit le disque : pas à chaque image).
    fn resolve(&mut self) {
        for row in &mut self.rows {
            row.engine = engines::resolve_project(&row.project, &self.config, &self.detected);
        }
    }

    fn picked(&mut self, ctx: &egui::Context, kind: &Pick, dir: PathBuf) {
        match kind {
            Pick::ScanDir => {
                if self.config.scan_dirs.contains(&dir) {
                    return;
                }
                let before = self.config.clone();
                self.config.scan_dirs.push(dir);
                self.save(before);
                if self.first_run {
                    // Le bouton « Scanner » relance avec le nouveau dossier.
                    self.scanned = false;
                    self.partial = false;
                    self.scanning = None;
                } else {
                    self.scan(ctx);
                }
            }
            Pick::Engine(project) => {
                let before = self.config.clone();
                match engines::choose_for(&mut self.config, project, &dir) {
                    Ok(_) => {
                        self.engine_error = None;
                        self.save(before);
                        self.resolve();
                        // La recherche en cours utilise encore les anciens choix.
                        if self.scanning.is_some() {
                            self.scan(ctx);
                        }
                    }
                    Err(e) => self.engine_error = Some((project.file.clone(), e)),
                }
            }
        }
    }

    /// Retire un dossier de la liste du Hub ; le disque n'est pas touché.
    fn remove_dir(&mut self, ctx: &egui::Context, dir: &Path) {
        let before = self.config.clone();
        self.config.scan_dirs.retain(|d| d != dir);
        self.save(before);
        if self.config.scan_dirs.is_empty() {
            self.first_run = true;
        }
        if self.first_run {
            self.scanning = None;
            self.scanned = false;
            self.partial = false;
            self.rows.clear();
            self.warnings.clear();
        } else {
            // L'ancienne liste contient encore ses projets.
            self.rows.retain(|r| self.config.scan_dirs.iter().any(|d| r.project.file.starts_with(d)));
            self.scan(ctx);
        }
    }

    /// Projets affichés : les masqués à part, les épinglés en tête.
    fn visible(&self) -> Vec<usize> {
        let of = |set: &BTreeSet<PathBuf>, i: usize| set.contains(&self.rows[i].project.file);
        let mut list: Vec<usize> = (0..self.rows.len()).filter(|&i| of(&self.config.hidden, i) == self.show_hidden).collect();
        list.sort_by_key(|&i| !of(&self.config.pinned, i));
        list
    }

    fn open(&mut self, ctx: &egui::Context, i: usize) {
        let row = &mut self.rows[i];
        // Le moteur a pu être déplacé depuis la recherche.
        row.engine = engines::resolve_project(&row.project, &self.config, &self.detected);
        let Ok(engine) = &row.engine else { return };
        match launch::open_project(engine, &row.project) {
            Ok(child) => {
                self.open_error = None;
                self.opening.push((row.project.file.clone(), jobs::watch(ctx, child)));
            }
            Err(e) => self.open_error = Some((row.project.file.clone(), e)),
        }
    }

    /// Renvoie la page du projet choisi.
    pub fn page(&mut self, ui: &mut egui::Ui) -> Option<Page> {
        scrolled(ui, "bibliotheque", |ui| {
            if self.first_run {
                self.first_run_page(ui);
                None
            } else {
                self.list_page(ui)
            }
        })
    }

    fn first_run_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let width = ui.available_width().min(640.0);
        let mut column = ui.available_rect_before_wrap();
        column.min.x += (column.width() - width) / 2.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
            ui.set_width(width);
            widgets::page_header(ui, t!("Premier lancement", "First launch"), t!("Quels dossiers scanner ?", "Which folders to scan?"));
            ui.label(
                RichText::new(t!(
                    "Le Hub y cherche les fichiers .uproject. Il les lit seulement : rien n'est écrit dans tes projets.",
                    "The Hub looks for .uproject files there. It only reads them: nothing is written to your projects."
                ))
                .color(theme::TEXT_MUTED()),
            );
            ui.add_space(4.0);
            self.notices(ui, None);
            widgets::card(ui, |ui| self.dirs(ui));
            let n = self.config.scan_dirs.len();
            let scanning = self.scanning.is_some();
            let found = !self.rows.is_empty();
            if self.scanned && !scanning && (found || !self.partial) {
                widgets::card(ui, |ui| {
                    if found {
                        ui.label(count(self.rows.len()));
                    } else {
                        ui.label(t!(
                            "Aucun projet Unreal ici. Choisis un dossier qui contient des fichiers .uproject.",
                            "No Unreal project here. Choose a folder that contains .uproject files."
                        ));
                    }
                });
            }
            ui.horizontal(|ui| {
                if n == 0 {
                    if self.add_button(ui, true) {
                        self.pick_dir(&ctx);
                    }
                    return;
                }
                if self.add_button(ui, false) {
                    self.pick_dir(&ctx);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.scanned && found && !scanning {
                        if widgets::primary(ui, t!("Voir la bibliothèque", "See the library"), true).clicked() {
                            self.first_run = false;
                        }
                    } else {
                        let label = match (self.scanned, n) {
                            (true, _) => t!("Scanner à nouveau", "Scan again").to_owned(),
                            (false, 1) => t!("Scanner 1 dossier", "Scan 1 folder").to_owned(),
                            (false, n) => t!(format!("Scanner {n} dossiers"), format!("Scan {n} folders")),
                        };
                        if widgets::primary(ui, &label, !scanning).clicked() {
                            self.scan(&ctx);
                        }
                    }
                });
            });
        });
    }

    fn list_page(&mut self, ui: &mut egui::Ui) -> Option<Page> {
        let ctx = ui.ctx().clone();
        widgets::page_header(ui, crate::NAME, t!("Bibliothèque", "Library"));
        self.notices(ui, None);
        let hidden = self.rows.iter().filter(|r| self.config.hidden.contains(&r.project.file)).count();
        self.show_hidden &= hidden > 0;
        let shown = self.visible();
        ui.horizontal(|ui| {
            if self.scanned {
                let text =
                    if self.show_hidden { t!(format!("{} parmi les masqués", count(shown.len())), format!("{} among hidden", count(shown.len()))) } else { count(shown.len()) };
                ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(self.scanning.is_none(), egui::Button::new(t!("Scanner à nouveau", "Scan again"))).clicked() {
                    self.scan(&ctx);
                }
                if hidden > 0 {
                    let label =
                        if self.show_hidden { t!("Retour à la liste", "Back to the list").to_owned() } else { t!(format!("Masqués ({hidden})"), format!("Hidden ({hidden})")) };
                    if ui.button(label).clicked() {
                        self.show_hidden = !self.show_hidden;
                    }
                }
            });
        });
        ui.add_space(4.0);
        if self.rows.is_empty() && self.scanned && !self.partial && self.scanning.is_none() {
            widgets::empty_state(
                ui,
                t!("Aucun projet Unreal dans tes dossiers", "No Unreal project in your folders"),
                t!("Ajoute un dossier dans les réglages (⚙ en bas à gauche).", "Add a folder in the settings (⚙ at the bottom left)."),
            );
        }
        if shown.is_empty() && !self.rows.is_empty() {
            widgets::empty_state(
                ui,
                t!("Tous tes projets sont masqués", "All your projects are hidden"),
                t!("« Masqués » permet de les réafficher.", "Use “Hidden” to show them again."),
            );
        }
        let mut action = None;
        for i in shown {
            let row = &self.rows[i];
            let file = &row.project.file;
            let state = RowState {
                opening: self.opening.iter().any(|(f, _)| f == file),
                pinned: self.config.pinned.contains(file),
                hidden: self.config.hidden.contains(file),
                returning: self.returning.as_ref() == Some(file),
                info: self.infos.get(file),
            };
            ui.push_id(file, |ui| {
                if let Some(a) = widgets::card(ui, |ui| project_row(ui, row, &state)) {
                    action = Some((i, a));
                }
            });
        }
        self.returning = None;
        let (i, action) = action?;
        match action {
            Action::Show => return Some(Page::Project(self.rows[i].project.file.clone())),
            Action::Open => self.open(&ctx, i),
            Action::Folder => self.open_folder(i),
            Action::Pin => self.toggle(i, |c| &mut c.pinned),
            Action::Hide => self.toggle(i, |c| &mut c.hidden),
        }
        None
    }

    /// Ajoute ou retire un projet des épinglés ou des masqués.
    fn toggle(&mut self, i: usize, set: fn(&mut Config) -> &mut BTreeSet<PathBuf>) {
        let before = self.config.clone();
        let file = &self.rows[i].project.file;
        let set = set(&mut self.config);
        if !set.remove(file) {
            set.insert(file.clone());
        }
        self.save(before);
    }

    fn open_folder(&mut self, i: usize) {
        let file = self.rows[i].project.file.clone();
        if let Some(dir) = file.parent() {
            self.launched(&file, launch::open_folder(dir));
        }
    }

    /// Ouverture d'un dossier ou d'un document du projet par le système.
    fn launched(&mut self, project: &Path, child: Result<std::process::Child>) {
        match child {
            // Attendu dans un fil à part ; l'explorateur de Windows répond toujours par une erreur.
            Ok(mut child) => {
                self.open_error = None;
                std::thread::spawn(move || child.wait());
            }
            Err(e) => self.open_error = Some((project.to_path_buf(), e)),
        }
    }

    /// Recherche en cours et problèmes, en haut de la page.
    /// `file` : projet affiché ; les ouvertures ratées des autres n'y ont pas leur place.
    fn notices(&mut self, ui: &mut egui::Ui, file: Option<&Path>) {
        let open_error = self.open_error.as_ref().filter(|(f, _)| file.is_none_or(|file| file == f)).map(|(f, e)| {
            let name = f.file_stem().unwrap_or_default().to_string_lossy();
            if file.is_some() { e.clone() } else { Error::new(format!("{name} : {}", e.message), &e.detail) }
        });
        for (i, error) in [&self.config_error, &open_error].into_iter().flatten().chain(&self.warnings).enumerate() {
            ui.push_id(("probleme", i), |ui| widgets::error(ui, error));
        }
        if let Some(s) = &mut self.scanning {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t!(format!("Recherche en cours : {}", count(s.found())), format!("Searching: {}", count(s.found()))));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(t!("Annuler", "Cancel")).clicked() {
                            s.cancel();
                        }
                    });
                });
            });
        } else if self.partial {
            ui.label(RichText::new(t!("Recherche arrêtée : la liste peut être incomplète.", "Search stopped: the list may be incomplete.")).color(theme::TEXT_MUTED()));
        }
    }

    fn add_button(&self, ui: &mut egui::Ui, primary: bool) -> bool {
        let label = t!("Ajouter un dossier", "Add a folder");
        if primary { widgets::primary(ui, label, self.pick.is_none()).clicked() } else { ui.add_enabled(self.pick.is_none(), egui::Button::new(label)).clicked() }
    }

    fn pick_dir(&mut self, ctx: &egui::Context) {
        self.want = Some((Pick::ScanDir, t!("Dossier où chercher des projets", "Folder to search for projects").to_owned()));
        ctx.request_repaint();
    }

    /// Dossiers choisis, avec leur nombre de projets.
    fn dirs(&mut self, ui: &mut egui::Ui) {
        if self.config.scan_dirs.is_empty() {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(t!("Aucun dossier choisi", "No folder chosen")).color(theme::TEXT_MUTED()));
            ui.label(
                RichText::new(t!("Choisis le dossier où tu ranges tes projets Unreal.", "Choose the folder where you keep your Unreal projects."))
                    .small()
                    .color(theme::TEXT_FAINT()),
            );
            return;
        }
        let mut remove = None;
        for dir in &self.config.scan_dirs {
            let hint = if self.scanned { count(self.rows.iter().filter(|r| r.project.file.starts_with(dir)).count()) } else { t!("ajouté", "added").to_owned() };
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let tip = t!(
                        format!("Retirer {} de la liste (rien n'est supprimé du disque)", dir.display()),
                        format!("Remove {} from the list (nothing is deleted from the disk)", dir.display())
                    );
                    if ui.button(t!("Retirer", "Remove")).on_hover_text(tip).clicked() {
                        remove = Some(dir.clone());
                    }
                    ui.label(RichText::new(hint).small().color(theme::TEXT_FAINT()));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(dir.display().to_string()).truncate()));
                });
            });
        }
        if let Some(dir) = remove {
            self.remove_dir(ui.ctx(), &dir);
        }
    }

    /// Section « Dossiers scannés » des réglages.
    pub fn dirs_settings(&mut self, ui: &mut egui::Ui) {
        self.dirs(ui);
        if let Some(e) = &self.config_error {
            widgets::error(ui, e);
        }
        if self.add_button(ui, false) {
            self.pick_dir(ui.ctx());
        }
    }

    /// Section « Moteurs Unreal » des réglages : une ligne par moteur demandé par les projets.
    pub fn engines_settings(&mut self, ui: &mut egui::Ui) {
        // Une ligne par moteur, et une par projet qui n'indique pas le sien.
        let mut wanted: BTreeMap<String, usize> = BTreeMap::new();
        for (i, row) in self.rows.iter().enumerate().filter(|(_, r)| r.project.problem.is_none()) {
            let id = if engines::unspecified(&row.project) { row.project.file.display().to_string() } else { project::engine_label(&row.project) };
            wanted.entry(id).or_insert(i);
        }
        if wanted.is_empty() {
            ui.label(
                RichText::new(t!("Les moteurs demandés par tes projets apparaîtront ici.", "The engines your projects need will appear here.")).small().color(theme::TEXT_FAINT()),
            );
        }
        let mut choose = None;
        for (id, i) in wanted {
            let row = &self.rows[i];
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.push_id(id, |ui| {
                        if ui.add_enabled(self.pick.is_none(), egui::Button::new(t!("Choisir le dossier", "Choose the folder"))).clicked() {
                            choose = Some(i);
                        }
                    });
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.add(egui::Label::new(project::engine_label(&row.project)).truncate());
                        let (text, color) = match &row.engine {
                            Ok(e) => (e.dir.display().to_string(), theme::TEXT_FAINT()),
                            Err(_) => (t!("Introuvable", "Not found").to_owned(), theme::DANGER()),
                        };
                        ui.add(egui::Label::new(RichText::new(text).small().color(color)).truncate());
                    });
                });
            });
        }
        if let Some((_, e)) = &self.engine_error {
            widgets::error(ui, e);
        }
        if let Some(i) = choose {
            self.pick_engine(ui.ctx(), i);
        }
    }
}

/// Contenu défilant d'une page. `id` : chaque page garde sa position.
fn scrolled<R>(ui: &mut egui::Ui, id: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
        // Place de l'anneau de focus et de la barre de défilement.
        egui::Frame::new().inner_margin(egui::Margin { left: 4, right: 14, top: 4, bottom: 4 }).show(ui, |ui| {
            let result = body(ui);
            widgets::scroll_to_focus(ui);
            result
        })
    });
    area.inner.inner
}

enum Action {
    /// Aller à la page du projet.
    Show,
    Open,
    Folder,
    Pin,
    Hide,
}

struct RowState<'a> {
    opening: bool,
    pinned: bool,
    hidden: bool,
    /// Reprend le focus.
    returning: bool,
    info: Option<&'a Info>,
}

fn project_row(ui: &mut egui::Ui, row: &Row, state: &RowState) -> Option<Action> {
    let mut action = None;
    // Fichier illisible : la version affichée ne veut rien dire, sa raison passe devant.
    let problem = row.project.problem.as_ref().or(row.engine.as_ref().err());
    let narrow = ui.ctx().content_rect().width() < theme::NARROW_W;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        // Pas d'arrêt de Tab sur l'image : le nom, à côté, fait la même chose.
        if thumbnail(ui, state.info.and_then(|i| i.thumbnail.as_ref()), if narrow { egui::vec2(112.0, 63.0) } else { egui::vec2(160.0, 90.0) }) {
            action = Some(Action::Show);
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            ui.menu_button(t!("Autres", "More"), |ui| {
                let pin = if state.pinned { t!("Ne plus épingler", "Unpin") } else { t!("Épingler", "Pin") };
                let hide = if state.hidden { t!("Réafficher", "Show again") } else { t!("Masquer", "Hide") };
                for (label, a) in [(t!("Ouvrir le dossier", "Open the folder"), Action::Folder), (pin, Action::Pin), (hide, Action::Hide)] {
                    if ui.button(label).clicked() {
                        action = Some(a);
                    }
                }
            });
            let label = if state.opening { t!("Ouvert", "Opened") } else { t!("Ouvrir", "Open") };
            let open = ui.add_enabled(problem.is_none() && !state.opening, egui::Button::new(label)).on_hover_text(t!("Ouvrir dans Unreal", "Open in Unreal"));
            let open = match problem {
                Some(e) => open.on_disabled_hover_text(&e.message),
                None if state.opening => open.on_disabled_hover_text(t!("Déjà ouvert dans Unreal", "Already open in Unreal")),
                None => open,
            };
            if open.clicked() {
                action = Some(Action::Open);
            }
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                let name = ui.add(egui::Label::new(RichText::new(&row.project.name).font(theme::title_font(15.0))).truncate().selectable(false).sense(egui::Sense::click()));
                name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, t!(format!("Voir {}", row.project.name), format!("See {}", row.project.name))));
                theme::focus_ring(ui.painter(), &name, name.rect, 4);
                if state.returning {
                    name.request_focus();
                }
                if name.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(row.project.file.display().to_string()).clicked() {
                    action = Some(Action::Show);
                }
                let mut facts = Vec::new();
                if state.pinned {
                    facts.push(t!("Épinglé", "Pinned").to_owned());
                }
                if let (None, Ok(engine)) = (problem, &row.engine) {
                    facts.push(format!("Unreal {}", engine.version));
                }
                match state.info.and_then(|i| i.metadata) {
                    Some(m) => {
                        facts.push(if m.partial { t!(format!("au moins {}", size(m.size)), format!("at least {}", size(m.size))) } else { size(m.size) });
                        facts.extend(m.modified.map(|t| {
                            t!(
                                format!("modifié {}", ago(SystemTime::now().duration_since(t).unwrap_or_default())),
                                format!("modified {}", ago(SystemTime::now().duration_since(t).unwrap_or_default()))
                            )
                        }));
                    }
                    None => facts.push(t!("taille en cours de calcul", "measuring size").to_owned()),
                }
                ui.label(RichText::new(facts.join(" · ")).small().color(theme::TEXT_MUTED()));
                git_state(ui, state.info.and_then(|i| i.git.as_ref()));
                if let Some(e) = problem {
                    ui.label(RichText::new(&e.message).small().color(theme::DANGER()));
                    widgets::error_detail(ui, e);
                }
            });
        });
    });
    action
}

fn git_state(ui: &mut egui::Ui, state: Option<&Result<Option<vcs::Status>>>) {
    let line = |ui: &mut egui::Ui, text: &str, color| ui.label(RichText::new(text).small().color(color));
    match state {
        None => {
            line(ui, t!("lecture de l'état Git", "reading the Git state"), theme::TEXT_FAINT());
        }
        Some(Ok(status)) => {
            line(ui, &git_text(*status), theme::TEXT_MUTED());
        }
        Some(Err(e)) => {
            line(ui, &format!("{} : {}", t!("État Git indisponible", "Git state unavailable"), e.message), theme::DANGER());
            widgets::error_detail(ui, e);
        }
    }
}

/// Jamais « À jour » : le serveur n'est pas contacté.
fn git_text(status: Option<vcs::Status>) -> String {
    let Some(s) = status else { return t!("Sans Git", "No Git").to_owned() };
    let mut words = Vec::new();
    if s.changed {
        words.push(t!("Changements locaux", "Local changes"));
    }
    if s.unsent {
        words.push(t!("Versions non envoyées", "Versions not sent"));
    }
    if s.incoming {
        words.push(t!("Nouveautés déjà repérées", "News already spotted"));
    }
    if words.is_empty() {
        words.push(t!("Aucun changement local", "No local change"));
    }
    if s.remote {
        words.push(t!("Serveur non vérifié", "Server not checked"));
    }
    words.join(" · ")
}

/// Image du projet, ou visuel par défaut : un paysage dessiné. Vrai au clic.
fn thumbnail(ui: &mut egui::Ui, texture: Option<&egui::TextureHandle>, size: egui::Vec2) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::CLICK);
    let clicked = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if let Some(t) = texture {
        egui::Image::new(t).corner_radius(8).paint_at(ui, rect);
        return clicked;
    }
    p.rect_filled(rect, 8, theme::SURFACE_HI());
    let stroke = egui::Stroke::new(1.5, theme::TEXT_FAINT());
    let at = |x: f32, y: f32| rect.center() + egui::vec2(x, y);
    p.line(vec![at(-20.0, 12.0), at(-6.0, -6.0), at(3.0, 5.0), at(9.0, -1.0), at(20.0, 12.0), at(-20.0, 12.0)], stroke);
    p.circle_stroke(at(12.0, -11.0), 3.5, stroke);
    clicked
}

/// Taille lisible, avec une décimale sous 10.
fn size(bytes: u64) -> String {
    let units = t!(["octets", "ko", "Mo", "Go", "To"], ["bytes", "kB", "MB", "GB", "TB"]);
    let (mut v, mut unit) = (bytes as f64, 0);
    // 999,5 s'afficherait « 1000 ».
    while v >= 999.5 && unit < units.len() - 1 {
        v /= 1000.0;
        unit += 1;
    }
    let digits = usize::from(unit > 0 && v < 9.95);
    let number = format!("{v:.digits$}");
    format!("{} {}", t!(number.replace('.', ","), number), units[unit])
}

/// Temps écoulé, en gros.
fn ago(d: Duration) -> String {
    let minutes = d.as_secs() / 60;
    let (n, fr, en) = match minutes {
        0 => return t!("à l'instant", "just now").to_owned(),
        1..60 => (minutes, "min", "min"),
        60..1440 => (minutes / 60, "h", "h"),
        1440..43_200 => (minutes / 1440, "jour", "day"),
        43_200..525_600 => (minutes / 43_200, "mois", "month"),
        _ => (minutes / 525_600, "an", "year"),
    };
    let s = if n > 1 && ["jour", "an"].contains(&fr) { "s" } else { "" };
    let s_en = if n > 1 && !["min", "h"].contains(&en) { "s" } else { "" };
    t!(format!("il y a {n} {fr}{s}"), format!("{n} {en}{s_en} ago"))
}

/// « 5.7 » et « UE_5.7 » → « Unreal 5.7 » ; un identifiant désigne un moteur compilé.
fn engine_name(association: &str) -> String {
    let id = association.strip_prefix("UE_").unwrap_or(association);
    if id.starts_with(|c: char| c.is_ascii_digit()) && id.contains('.') { format!("Unreal {id}") } else { t!(format!("Moteur compilé {id}"), format!("Custom engine {id}")) }
}

fn count(n: usize) -> String {
    match n {
        0 => t!("aucun projet", "no project").to_owned(),
        1 => t!("1 projet", "1 project").to_owned(),
        n => t!(format!("{n} projets"), format!("{n} projects")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::projects::{Scan, scan};

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
    }

    fn found(scan: Scan) -> Found {
        let detected = Detected::default();
        let engines = jobs::resolve(&scan.projects, &Config::default(), &detected);
        Found { scan, detected, engines }
    }

    fn library(dirs: &[PathBuf], file: Option<PathBuf>) -> Library {
        let mut l = Library::with(Config { scan_dirs: dirs.to_vec(), ..Config::default() }, file, None);
        l.finish(found(scan(dirs, |_| false)));
        l
    }

    #[test]
    fn moteur_choisi_conserve_et_applique() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let mut l = library(&[fixtures().join("projets")], Some(file.clone()));
        let is_57 = |r: &&Row| r.project.engine_association.as_deref() == Some("5.7");
        assert!(l.rows.iter().filter(is_57).all(|r| r.engine.is_err()));
        let ctx = egui::Context::default();

        let project = l.rows.iter().find(is_57).unwrap().project.clone();
        l.picked(&ctx, &Pick::Engine(project.clone()), dir.path().into());
        assert!(l.engine_error.is_some(), "dossier sans moteur refusé");
        assert!(!file.exists());

        l.picked(&ctx, &Pick::Engine(project), fixtures().join("moteurs/Unreal Engine 5.7.4"));
        assert!(l.engine_error.is_none());
        assert!(l.rows.iter().filter(is_57).count() > 0);
        assert!(l.rows.iter().filter(is_57).all(|r| r.engine.is_ok()));
        assert_eq!(Config::load(&file).unwrap().config, l.config);
    }

    #[test]
    fn moteur_d_un_projet_sans_version_relu_apres_redemarrage() {
        let dir = tempfile::tempdir().unwrap();
        let (file, projects) = (dir.path().join("config.toml"), dir.path().join("projets"));
        std::fs::create_dir(&projects).unwrap();
        std::fs::write(projects.join("Été.uproject"), "{\"FileVersion\": 3}").unwrap();
        let mut l = library(&[projects], Some(file.clone()));
        assert!(l.rows[0].project.problem.is_none() && l.rows[0].engine.is_err());
        let engine = fixtures().join("moteurs/Unreal Engine 5.7.4");
        l.picked(&egui::Context::default(), &Pick::Engine(l.rows[0].project.clone()), engine.clone());

        let config = Config::load(&file).unwrap().config;
        let projects: Vec<Project> = l.rows.iter().map(|r| r.project.clone()).collect();
        assert_eq!(jobs::resolve(&projects, &config, &Detected::default())[0].as_ref().unwrap().dir, engine);
    }

    #[test]
    fn erreur_de_moteur_liee_a_son_projet_et_erreur_git_relue() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = library(&[fixtures().join("projets")], None);
        let project = l.rows[0].project.clone();
        l.picked(&egui::Context::default(), &Pick::Engine(project.clone()), dir.path().into());
        assert_eq!(l.engine_error.as_ref().unwrap().0, project.file);

        l.infos.entry(project.file.clone()).or_default().git = Some(Err(Error::new("panne", "détail")));
        l.finish(found(scan(&[fixtures().join("projets")], |_| false)));
        assert!(l.infos[&project.file].git.is_none());
    }

    #[test]
    fn dossiers_ajoutes_une_fois_puis_retires() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let mut l = Library::with(Config::default(), Some(file.clone()), None);
        let ctx = egui::Context::default();
        assert!(l.first_run);
        for _ in 0..2 {
            l.picked(&ctx, &Pick::ScanDir, fixtures());
        }
        assert_eq!(Config::load(&file).unwrap().config.scan_dirs, [fixtures()]);
        l.first_run = false;
        l.remove_dir(&ctx, &fixtures());
        assert!(l.first_run && l.rows.is_empty());
        assert!(Config::load(&file).unwrap().config.scan_dirs.is_empty());
        assert!(fixtures().is_dir());
    }

    #[test]
    fn recherche_arretee_garde_l_ancienne_liste() {
        let mut l = library(&[fixtures().join("projets")], None);
        let n = l.rows.len();
        assert!(n > 0);
        l.finish(found(Scan { cancelled: true, ..Scan::default() }));
        assert!(l.partial);
        assert_eq!(l.rows.len(), n);
    }

    #[test]
    fn epingles_en_tete_et_masques_a_part_apres_rechargement() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let mut l = library(&[fixtures().join("projets")], Some(file.clone()));
        let last = l.rows.len() - 1;
        l.toggle(last, |c| &mut c.pinned);
        l.toggle(0, |c| &mut c.hidden);

        l.config = Config::load(&file).unwrap().config;
        let shown = l.visible();
        assert_eq!(shown[0], last);
        assert_eq!(shown.len(), last);
        assert!(!shown.contains(&0));
        l.show_hidden = true;
        assert_eq!(l.visible(), [0]);
        l.toggle(0, |c| &mut c.hidden);
        l.toggle(last, |c| &mut c.pinned);
        l.show_hidden = false;
        assert_eq!(l.visible(), (0..=last).collect::<Vec<_>>());
    }

    #[test]
    fn mots_de_l_etat_git() {
        let s = vcs::Status::default();
        for (status, text) in [
            (None, "Sans Git"),
            (Some(s), "Aucun changement local"),
            (Some(vcs::Status { remote: true, ..s }), "Aucun changement local · Serveur non vérifié"),
            (
                Some(vcs::Status { changed: true, unsent: true, incoming: true, remote: true, fetched: None }),
                "Changements locaux · Versions non envoyées · Nouveautés déjà repérées · Serveur non vérifié",
            ),
        ] {
            assert_eq!(git_text(status), text);
        }
    }

    #[test]
    fn tailles_et_dates_lisibles() {
        for (n, text) in [(0, "0 octets"), (999, "999 octets"), (1_000, "1,0 ko"), (9_960_000, "10 Mo"), (125_300_000, "125 Mo"), (999_700_000, "1,0 Go")] {
            assert_eq!(size(n), text);
        }
        let day = 86_400;
        for (s, text) in [(30, "à l'instant"), (3_600, "il y a 1 h"), (day, "il y a 1 jour"), (3 * day, "il y a 3 jours"), (70 * day, "il y a 2 mois"), (800 * day, "il y a 2 ans")]
        {
            assert_eq!(ago(Duration::from_secs(s)), text);
        }
    }

    #[test]
    fn enregistrement_impossible_annule_le_changement() {
        let dir = tempfile::tempdir().unwrap();
        // Un fichier à la place du dossier des réglages.
        std::fs::write(dir.path().join("bloque"), "").unwrap();
        let mut l = library(&[fixtures().join("projets")], Some(dir.path().join("bloque/config.toml")));
        l.toggle(0, |c| &mut c.hidden);
        assert!(l.config_error.is_some());
        assert!(l.config.hidden.is_empty());
    }
}

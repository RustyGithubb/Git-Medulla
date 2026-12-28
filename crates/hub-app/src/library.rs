//! Bibliothèque : dossiers à scanner, projets trouvés et leur moteur, ouverture.
//! L'accueil est dans `home.rs`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use eframe::egui::{self, RichText};
use hub_core::accounts::Accounts;
use hub_core::config::Config;
use hub_core::handoff::{self, Request};
use hub_core::projects::engines::{self, Detected, Engine};
use hub_core::projects::metadata::Metadata;
use hub_core::projects::{self, Kind, Project, launch};
use hub_core::{Error, Result, vcs};

mod branching;
mod choosing;
mod cloning;
mod configuring;
mod documents;
mod faces;
mod filing;
mod history;
mod home;
mod hover;
mod more;
mod online;
mod plugging;
mod postits;
mod project;
mod reader;
mod receiving;
mod reserving;
mod sending;
mod server;
mod tasks;
mod versions;
mod writing;

pub use home::logo;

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
    /// La même sous un verre dépoli, pour le bas des cartes.
    frosted: Option<egui::TextureHandle>,
    metadata: Option<Metadata>,
    git: Option<Result<Option<vcs::Status>>>,
    /// Dépôt GitHub, « propriétaire/nom ».
    github: Option<String>,
    versions: Vec<vcs::Version>,
    /// Le serveur a répondu depuis le lancement du Hub.
    checked: bool,
}

enum Pick {
    ScanDir,
    /// Où cloner.
    CloneDir,
    /// Projet dont le moteur est cherché.
    Engine(Project),
    /// Projet à qui donner un autre moteur, de n'importe quelle version.
    OpenWith(PathBuf),
    /// Fichier à lier à la tâche ouverte ; dossier du projet.
    TaskLink(PathBuf),
}

pub struct Library {
    /// Onglet affiché, ou celui du projet ouvert.
    tab: Kind,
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
    /// Moteurs utilisables de la machine.
    installed: Vec<Engine>,
    /// Projet dont la version vient d'être choisie : l'avertissement de conversion est montré.
    engine_chosen: Option<PathBuf>,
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
    home: home::Home,
    /// Image du projet ouvert.
    cover: Option<Cover>,
    /// Image du dernier projet ouvert, sous un verre dépoli, derrière les projets récents.
    backdrop: Option<Cover>,
    /// Celle du projet affiché, derrière toute sa page.
    scene: Option<Cover>,
    /// Images des auteurs.
    faces: faces::Faces,
    /// Grain du verre, posé dessus.
    grain: Option<egui::TextureHandle>,
    /// Projet quitté au clavier, qui reprend le focus dans la liste.
    returning: Option<PathBuf>,
    /// Documents du dernier projet ouvert.
    docs: Option<documents::Docs>,
    reader: Option<reader::Reader>,
    /// Document en cours de modification.
    editing: Option<reader::Editing>,
    /// Page où ramener l'utilisateur, relevée par l'app.
    pub going: Option<Page>,
    /// Projets ouverts depuis le lancement, par chemin du `.uproject`.
    servers: HashMap<PathBuf, server::Server>,
    /// Compte partagé avec `account.rs`. `None` : dossier personnel introuvable.
    pub accounts: Accounts,
    cloning: cloning::Cloning,
    browser: history::Browser,
    receiving: receiving::Receiving,
    sending: sending::Sending,
    configuring: configuring::Configuring,
    reserving: reserving::Reserving,
    plugging: plugging::Plugging,
    choosing: choosing::Choosing,
    more: more::More,
    hover: hover::Hover,
    online: online::Online,
    writing: Option<writing::Writing>,
    /// Document à renommer, ranger ou supprimer.
    filing: Option<filing::Filing>,
    branching: branching::Branching,
    /// Post-its du dernier projet ouvert.
    notes: Option<postits::Notes>,
    /// Ses tâches.
    tasks: Option<tasks::Tasks>,
    /// « Ouvrir le Compte » demandé : relevé par l'app.
    pub wants_account: bool,
}

impl Row {
    /// Ce qui empêche de l'ouvrir : son fichier, ou son moteur s'il lui en faut un.
    fn problem(&self) -> Option<&Error> {
        self.project.problem.as_ref().or(self.engine.as_ref().err().filter(|_| self.project.kind() != Kind::Plain))
    }

    fn pictured(&self) -> jobs::Pictured {
        jobs::Pictured { project: self.project.clone(), engine: self.engine.as_ref().ok().map(|e| e.dir.clone()) }
    }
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

    pub fn with(config: Config, file: Option<PathBuf>, config_error: Option<Error>) -> Library {
        Library {
            tab: Kind::Unreal,
            first_run: config.scan_dirs.is_empty(),
            config,
            file,
            config_error,
            engine_error: None,
            open_error: None,
            warnings: Vec::new(),
            detected: Detected::default(),
            installed: Vec::new(),
            engine_chosen: None,
            rows: Vec::new(),
            scanning: None,
            scanned: false,
            partial: false,
            pick: None,
            want: None,
            opening: Vec::new(),
            infos: HashMap::new(),
            details: None,
            home: Default::default(),
            cover: None,
            backdrop: None,
            scene: None,
            faces: Default::default(),
            grain: None,
            returning: None,
            docs: None,
            reader: None,
            editing: None,
            going: None,
            servers: HashMap::new(),
            wants_account: false,
            accounts: Accounts::default(),
            cloning: Default::default(),
            browser: Default::default(),
            receiving: Default::default(),
            sending: Default::default(),
            configuring: Default::default(),
            reserving: Default::default(),
            plugging: Default::default(),
            choosing: Default::default(),
            more: Default::default(),
            hover: Default::default(),
            online: Default::default(),
            writing: None,
            filing: None,
            branching: Default::default(),
            notes: None,
            tasks: None,
        }
    }

    /// Prépare la page du projet qui s'ouvre : image en grand et documents.
    pub fn enter(&mut self, ctx: &egui::Context, file: &Path) {
        self.tab = Kind::of(file);
        self.enter_server(ctx, file);
        self.enter_notes(ctx, file);
        self.enter_tasks(ctx, file);
        self.look_plugin(file);
        match &mut self.docs {
            Some(docs) if docs.project == file => docs.refresh(ctx),
            docs => *docs = Some(documents::Docs::new(ctx, file)),
        }
        let row = self.rows.iter().find(|r| r.project.file == file);
        if let Some(row) = row
            && self.scene.as_ref().is_none_or(|s| s.file != file)
        {
            // Souvent la même que sur l'accueil : déjà prête.
            let texture = self.backdrop.as_ref().filter(|b| b.file == file && b.job.is_none()).and_then(|b| b.texture.clone()).or_else(|| self.hovered_scene(file));
            let job = texture.is_none().then(|| jobs::backdrop(ctx, row.pictured()));
            self.scene = Some(Cover { file: file.to_path_buf(), job, texture });
        }
        if self.cover.as_ref().is_some_and(|c| c.file == file) {
            return;
        }
        if let Some(row) = row {
            self.cover = Some(Cover { file: file.to_path_buf(), job: Some(jobs::cover(ctx, row.pictured())), texture: None });
        }
    }

    /// La liste des projets est lue : la page de `file` a de quoi s'afficher.
    pub fn can_show(&self, file: &Path) -> bool {
        self.rows.iter().any(|r| r.project.file == file) || (self.scanning.is_none() && (self.scanned || self.partial || self.first_run))
    }

    /// Panneau demandé par le plugin Unreal. Rien n'est lancé : c'est ici que l'utilisateur décide.
    pub fn show_request(&mut self, ctx: &egui::Context, request: &Request) {
        for panel in [
            &mut self.browser.panel,
            &mut self.receiving.panel,
            &mut self.sending.panel,
            &mut self.configuring.panel,
            &mut self.reserving.panel,
            &mut self.plugging.panel,
            &mut self.choosing.panel,
        ] {
            if panel.is_open() {
                panel.close(ctx);
            }
        }
        self.close_more(ctx);
        // Ce qui était montré est à relire : le projet a pu changer dans Unreal.
        self.sending.forget();
        self.receiving.forget();
        // Projet hors des dossiers suivis : la page le dit.
        if !self.rows.iter().any(|r| r.project.file == request.project) {
            return;
        }
        match request.panel {
            handoff::Panel::Project => {}
            handoff::Panel::Receive => self.open_receiving(ctx, &request.project),
            handoff::Panel::Send => self.open_sending(ctx, &request.project),
            handoff::Panel::Reservations => {
                self.open_reserving(ctx, &request.project);
                self.want_reservations(&request.project, true);
                self.reserving.check(&request.assets);
            }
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

    /// Jeton du compte qui convient au serveur du projet.
    /// `long` : il doit tenir le temps d'un gros téléchargement.
    fn token(&self, long: bool) -> vcs::Token {
        self.accounts.token(long)
    }

    pub fn cloning_open(&self) -> bool {
        self.cloning.is_open()
    }

    pub fn tab(&self) -> Kind {
        self.tab
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Change un réglage et l'enregistre.
    pub fn change(&mut self, change: impl FnOnce(&mut Config)) {
        let before = self.config.clone();
        change(&mut self.config);
        if self.config != before {
            self.save(before);
        }
    }

    /// Relève les travaux terminés, à chaque image.
    pub fn update(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some((kind, title)) = self.want.take() {
            let job = match &kind {
                Pick::TaskLink(dir) => jobs::pick_file(ctx, frame, &title, dir),
                _ => jobs::pick_folder(ctx, frame, &title),
            };
            self.pick = Some((kind, job));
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
                    self.details = Some(Details::start(ctx, self.rows.iter().map(Row::pictured).collect()));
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
                    let load = |i| ctx.load_texture(file.display().to_string(), i, egui::TextureOptions::LINEAR);
                    let (texture, frosted) = image.map(|i| i.map(load)).map_or((None, None), |[t, f]| (Some(t), Some(f)));
                    // Relue après une recherche : le fond suit l'image, qui a pu changer.
                    if let Some(row) = self.rows.iter().find(|r| r.project.file == file) {
                        for b in [&mut self.backdrop, &mut self.scene].into_iter().flatten().filter(|b| b.file == file) {
                            b.job = Some(jobs::backdrop(ctx, row.pictured()));
                        }
                    }
                    self.hover.scenes.retain(|s| s.file != file);
                    let info = self.infos.entry(file).or_default();
                    (info.thumbnail, info.frosted) = (texture, frosted);
                }
                Detail::Git(file, status) => self.infos.entry(file).or_default().git = Some(status),
                Detail::Github(file, name) => self.infos.entry(file).or_default().github = name,
                Detail::Versions(file, list) => self.infos.entry(file).or_default().versions = list,
                Detail::Metadata(file, m) => self.infos.entry(file).or_default().metadata = Some(m),
            }
        }
        self.update_branching(ctx);
        self.update_servers(ctx);
        self.update_cloning(ctx);
        self.update_online(ctx);
        self.update_history(ctx);
        self.update_writing(ctx);
        self.update_filing(ctx);
        self.update_receiving(ctx);
        self.update_plugging();
        self.update_reserving(ctx);
        self.update_sending(ctx);
        self.update_configuring(ctx);
        self.update_editing(ctx);
        self.update_notes(ctx);
        self.update_tasks(ctx);
        if let Some(docs) = &mut self.docs {
            docs.update(ctx);
        }
        self.update_backdrop(ctx);
        self.update_faces(ctx);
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
                    t!(
                        format!("{0} s'est arrêté au démarrage. Essaie d'ouvrir le projet depuis {0}.", Kind::of(file).editor()),
                        format!("{0} stopped while starting. Try opening the project from {0}.", Kind::of(file).editor())
                    ),
                    detail,
                );
                *error = Some((file.clone(), e));
                false
            }
            Poll::Done(None) | Poll::Lost => false,
        });
    }

    /// Projet dont l'image colore l'onglet : le dernier ouvert, sinon le dernier modifié.
    fn backdrop_project(&self) -> Option<&Row> {
        let shown = |r: &&Row| r.project.kind() == self.tab && !self.config.hidden.contains(&r.project.file);
        let pictured = |r: &Row| self.infos.get(&r.project.file).is_some_and(|i| i.thumbnail.is_some());
        let launched = |r: &&Row| self.config.launches.get(&r.project.file).copied();
        let last = self.rows.iter().filter(shown).find(|r| Some(&r.project.file) == self.config.last_opened.as_ref());
        // Le dernier ouvert est dans un autre onglet.
        let last = last.or_else(|| self.rows.iter().filter(shown).filter(|r| self.config.last_opened.is_some() && launched(r).is_some()).max_by_key(launched));
        if let Some(row) = last
            && (pictured(row) || self.infos.get(&row.project.file).is_none_or(|i| i.metadata.is_none()))
        {
            // Pas encore lue : attendre, plutôt que montrer un autre projet.
            return pictured(row).then_some(row);
        }
        // Les dates arrivent une à une : le fond ne doit pas changer à chacune.
        let date = |r: &Row| self.infos.get(&r.project.file).and_then(|i| i.metadata);
        if self.rows.iter().filter(shown).any(|r| date(r).is_none()) {
            return None;
        }
        self.rows.iter().filter(shown).filter(|r| pictured(r)).max_by_key(|r| date(r).and_then(|m| m.modified))
    }

    /// Le projet du fond a été masqué ou retiré, ou n'a plus d'image.
    fn backdrop_gone(&self) -> bool {
        self.backdrop.as_ref().is_some_and(|b| {
            let listed = Kind::of(&b.file) == self.tab && self.rows.iter().any(|r| r.project.file == b.file) && !self.config.hidden.contains(&b.file);
            !listed || self.infos.get(&b.file).is_none_or(|i| i.thumbnail.is_none())
        })
    }

    fn update_backdrop(&mut self, ctx: &egui::Context) {
        if self.backdrop_gone() {
            self.backdrop = None;
        }
        let wanted = self.backdrop_project().filter(|r| self.backdrop.as_ref().is_none_or(|b| b.file != r.project.file)).map(Row::pictured);
        if let Some(wanted) = wanted {
            // L'ancien fond reste jusqu'à l'arrivée du nouveau.
            let texture = self.backdrop.take().and_then(|b| b.texture);
            self.backdrop = Some(Cover { file: wanted.project.file.clone(), job: Some(jobs::backdrop(ctx, wanted)), texture });
        }
        for b in [&mut self.backdrop, &mut self.scene].into_iter().flatten().chain(&mut self.hover.scenes) {
            let Some(job) = &b.job else { continue };
            match job.poll() {
                Poll::Waiting => continue,
                Poll::Done(image) => b.texture = image.map(|i| ctx.load_texture("fond", i, egui::TextureOptions::LINEAR)),
                Poll::Lost => {}
            }
            b.job = None;
        }
        if self.grain.is_none() && [&self.backdrop, &self.scene].into_iter().flatten().chain(&self.hover.scenes).any(|b| b.texture.is_some()) {
            self.grain = Some(ctx.load_texture("grain", crate::verre::grain(), egui::TextureOptions::NEAREST_REPEAT));
        }
    }

    /// Image et grain du verre, avec leurs repères sur `area`, et leur opacité. `None` tant que l'image n'est pas prête.
    fn glass(&self, ctx: &egui::Context, cover: Option<&Cover>, area: egui::Rect) -> Option<([(egui::TextureId, egui::Rect); 2], f32)> {
        let cover = cover?;
        // Apparaît en douceur quand l'image est prête.
        let shown = ctx.animate_bool_with_time(egui::Id::unique(("fond", &cover.file)), cover.texture.is_some(), 0.45);
        let (t, grain) = (cover.texture.as_ref()?, self.grain.as_ref()?);
        // Un point du motif par pixel de l'écran, quelle que soit la taille de la fenêtre.
        let tiles = egui::Rect::from_min_size(egui::Pos2::ZERO, area.size() * ctx.pixels_per_point() / crate::verre::TILE as f32);
        Some(([(t.id(), project::cover_uv(t.size_vec2(), area.size())), (grain.id(), tiles)], shown))
    }

    /// Image du dernier projet ouvert sous une rangée : elle s'efface sur les côtés, et sans dépasser en haut ni en bas.
    fn glass_under(&self, ctx: &egui::Context, list: egui::Rect) -> egui::Shape {
        let area = list.expand2(egui::vec2(theme::GAP_BLOCK, 0.0));
        let Some((layers, shown)) = self.glass(ctx, self.backdrop.as_ref(), area) else { return egui::Shape::Noop };
        // Le projet survolé prend sa place, sur toute la page.
        let shown = shown * (1.0 - self.hover_presence(ctx));
        egui::Shape::Vec(layers.map(|(id, uv)| crate::verre::soft(id, area, uv, theme::GAP_BLOCK, shown).into()).to_vec())
    }

    /// Peint l'image du projet affiché sur le fond de la fenêtre, sous tout le reste.
    pub fn paint_scene(&self, painter: &egui::Painter, window: egui::Rect, corner: egui::CornerRadius, file: &Path, opacity: f32) {
        let Some((layers, shown)) = self.glass(painter.ctx(), self.scene.as_ref().filter(|s| s.file == file), window) else { return };
        for (id, uv) in layers {
            painter.add(crate::verre::mesh(id, window, uv, f32::from(corner.sw), opacity * shown));
        }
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
        self.installed = engines::installed(&self.config, &self.detected);
        // Relus juste après : une erreur passée ne doit pas rester affichée.
        self.infos.values_mut().filter(|i| matches!(i.git, Some(Err(_)))).for_each(|i| i.git = None);
        self.rows = scan.projects.into_iter().zip(engines).map(|(project, engine)| Row { project, engine }).collect();
        self.online.due = true;
    }

    /// Retrouve le moteur de chaque projet (lit le disque : pas à chaque image).
    fn resolve(&mut self) {
        self.installed = engines::installed(&self.config, &self.detected);
        for row in &mut self.rows {
            row.engine = engines::resolve_project(&row.project, &self.config, &self.detected);
        }
    }

    /// Garde un moteur pour ce projet, à chaque ouverture.
    fn always_with(&mut self, ctx: &egui::Context, file: &Path, engine: &Engine) {
        let Some(row) = self.rows.iter().find(|r| r.project.file == file) else { return };
        let before = self.config.clone();
        if let Err(e) = engines::always(&mut self.config, &row.project, &self.detected, &engine.dir) {
            self.engine_error = Some((file.to_path_buf(), e));
            return;
        }
        (self.engine_chosen, self.engine_error) = (Some(file.to_path_buf()), None);
        self.engines_changed(ctx, before);
    }

    /// Le projet reprend le moteur qu'il demande.
    fn own_engine(&mut self, ctx: &egui::Context, file: &Path) {
        let before = self.config.clone();
        self.config.other_engines.remove(file);
        self.engine_chosen = None;
        self.engines_changed(ctx, before);
    }

    fn engines_changed(&mut self, ctx: &egui::Context, before: Config) {
        self.save(before);
        self.resolve();
        // La recherche en cours utilise encore les anciens choix.
        if self.scanning.is_some() {
            self.scan(ctx);
        } else if self.rows.iter().any(|r| r.engine.is_ok() && self.infos.get(&r.project.file).is_some_and(|i| i.thumbnail.is_none())) {
            // Le moteur choisi apporte son écran de lancement.
            self.details = Some(Details::start(ctx, self.rows.iter().map(Row::pictured).collect()));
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
            Pick::OpenWith(file) => match engines::at(Kind::of(file), &dir) {
                Ok(engine) => self.always_with(ctx, file, &engine),
                Err(e) => self.engine_error = Some((file.clone(), e)),
            },
            Pick::TaskLink(project) => self.link_picked(project, &dir),
            Pick::CloneDir => self.cloning.parent = dir.display().to_string(),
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
                    // Un vrai moteur, mais d'une autre version : gardé pour ce projet seul.
                    Err(e) => match engines::at(project.kind(), &dir) {
                        Ok(engine) => self.always_with(ctx, &project.file, &engine),
                        Err(_) => self.engine_error = Some((project.file.clone(), e)),
                    },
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

    /// Dernière activité : lancé d'ici, ou fichiers modifiés. `None` tant que ses fichiers ne sont pas lus.
    fn used(&self, file: &Path) -> Option<SystemTime> {
        let files = self.infos.get(file)?.metadata?.modified;
        files.max(self.config.launches.get(file).and_then(|s| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(*s))))
    }

    /// Une opération change le projet.
    fn changing(&self, file: &Path) -> bool {
        self.receiving.running(file) || self.sending.running(file) || self.configuring.busy(file) || self.branching.busy(file) || self.plugging.busy(file)
    }

    /// Raison de ne pas pouvoir ouvrir le projet.
    fn unopenable(&self, i: usize) -> Option<String> {
        let row = &self.rows[i];
        let file = &row.project.file;
        match row.problem() {
            // Ouvrir le dossier ne dérange rien.
            _ if row.project.kind() == Kind::Plain => None,
            Some(e) => Some(e.message.clone()),
            None if self.changing(file) => Some(t!("Opération en cours : attends la fin", "Operation in progress: wait for the end").to_owned()),
            None => self.opening.iter().any(|(f, _)| f == file).then(|| already_open(row.project.kind())),
        }
    }

    fn open(&mut self, ctx: &egui::Context, i: usize) {
        let file = &self.rows[i].project.file;
        if self.rows[i].project.kind() == Kind::Plain {
            let file = file.clone();
            self.open_folder(i);
            if self.open_error.is_none() {
                self.opened(file);
            }
            return;
        }
        if self.opening.iter().any(|(f, _)| f == file) || self.changing(file) {
            return;
        }
        if file.parent().is_some_and(vcs::is_interrupted) {
            let e = Error::new(
                t!(
                    "Une récupération s'est arrêtée au milieu de ce projet. Va sur sa page et clique sur Récupérer avant de l'ouvrir.",
                    "An update stopped midway in this project. Go to its page and click Get before opening it."
                ),
                "repère de reprise présent",
            );
            self.open_error = Some((file.clone(), e));
            return;
        }
        let row = &mut self.rows[i];
        // Le moteur a pu être déplacé depuis la recherche.
        row.engine = engines::resolve_project(&row.project, &self.config, &self.detected);
        let Ok(engine) = &row.engine else { return };
        match launch::open_project(engine, &row.project) {
            Ok(child) => {
                self.open_error = None;
                self.opening.push((row.project.file.clone(), jobs::watch(ctx, child)));
                let file = row.project.file.clone();
                self.opened(file);
            }
            Err(e) => self.open_error = Some((row.project.file.clone(), e)),
        }
    }

    /// Retient que ce projet vient d'être ouvert.
    fn opened(&mut self, file: PathBuf) {
        self.change(|c| {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            c.launches.insert(file.clone(), now);
            c.last_opened = Some(file);
        });
    }

    /// Un onglet ; renvoie la page du projet choisi.
    pub fn page(&mut self, ui: &mut egui::Ui, tab: Kind) -> Option<Page> {
        self.tab = tab;
        if self.home.tab != tab {
            // Le filtre et la recherche d'un onglet ne suivent pas dans l'autre.
            self.home = home::Home::new(tab);
        }
        if self.backdrop.iter().chain(&self.hover.scenes).any(|b| b.texture.is_some()) {
            // Ce fondu peindrait la couleur unie du fond par-dessus l'image.
            ui.spacing_mut().scroll.fade.strength = 0.0;
        }
        scrolled(ui, &format!("bibliotheque {tab:?}"), |ui| {
            if self.first_run {
                self.first_run_page(ui);
                None
            } else {
                self.home_page(ui)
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
            widgets::page_header(ui, t!("Tes dossiers de projets", "Your project folders"));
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
                        ui.label(t!("Aucun projet ici.", "No project here."));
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
            let name = projects::name(f);
            if file.is_some() { e.clone() } else { Error::new(format!("{name} : {}", e.message), &e.detail) }
        });
        for (i, error) in [&self.config_error, &open_error].into_iter().flatten().chain(&self.warnings).enumerate() {
            ui.push_id(("probleme", i), |ui| widgets::error(ui, error));
        }
        // Ailleurs, l'accueil a son bouton d'arrêt.
        if let Some(s) = self.scanning.as_mut().filter(|_| self.first_run) {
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
        } else if self.partial && file.is_none() && self.scanning.is_none() {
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

    /// Section « Unity » des réglages : son onglet, et ses éditeurs.
    pub fn unity_settings(&mut self, ui: &mut egui::Ui) {
        let mut on = self.config.unity;
        let help = t!("Montre tes projets Unity dans leur propre onglet", "Shows your Unity projects in their own tab");
        if crate::matiere::interrupteur(ui, &mut on, t!("Onglet Unity", "Unity tab"), help, theme::ACCENT(), true).changed() || on != self.config.unity {
            self.change(|c| c.unity = on);
        }
        if self.config.unity {
            self.engines_settings(ui, Kind::Unity);
        }
    }

    /// Moteurs dans les réglages : une ligne par moteur demandé par les projets.
    pub fn engines_settings(&mut self, ui: &mut egui::Ui, kind: Kind) {
        // Une ligne par moteur, et une par projet qui n'indique pas le sien.
        let mut wanted: BTreeMap<String, usize> = BTreeMap::new();
        for (i, row) in self.rows.iter().enumerate().filter(|(_, r)| r.project.kind() == kind && r.project.problem.is_none()) {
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
        if let Some((_, e)) = self.engine_error.as_ref().filter(|(f, _)| Kind::of(f) == kind) {
            widgets::error(ui, e);
        }
        if let Some(i) = choose {
            self.pick_engine(ui.ctx(), i);
        }
    }
}

/// Contenu défilant d'une page. `id` : chaque page garde sa position.
fn scrolled<R>(ui: &mut egui::Ui, id: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    widgets::with_scroll_bar(ui, |ui| {
        let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
            // Place de l'anneau de focus et de la barre de défilement.
            egui::Frame::new().inner_margin(egui::Margin { left: 0, right: theme::SCROLL_BAR as i8, top: 4, bottom: 4 }).show(ui, |ui| {
                let result = body(ui);
                widgets::scroll_to_focus(ui);
                result
            })
        });
        area.inner.inner
    })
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
pub fn ago(d: Duration) -> String {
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

fn already_open(kind: Kind) -> String {
    t!(format!("Déjà ouvert dans {}", kind.editor()), format!("Already open in {}", kind.editor()))
}

/// « 5.7 » et « UE_5.7 » → « Unreal 5.7 » ; un identifiant désigne un moteur compilé.
fn engine_name(kind: Kind, association: &str) -> String {
    if kind == Kind::Unity {
        return format!("Unity {association}");
    }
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
    fn demande_du_plugin() {
        let ctx = egui::Context::default();
        let mut l = Library::with(Config::default(), None, None);
        let file = PathBuf::from("/jeux/Foret/Foret.uproject");
        let request = Request { project: file.clone(), panel: handoff::Panel::Reservations, assets: vec!["Content/A.uasset".into()], document: None };
        // Pas encore lue : la demande attend.
        l.first_run = false;
        assert!(!l.can_show(&file));
        // Lue, et le projet n'y est pas : aucun panneau.
        l.scanned = true;
        assert!(l.can_show(&file));
        l.show_request(&ctx, &request);
        assert!(!l.reserving_open());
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
        l.home.filter = home::Filter::Hidden;
        assert_eq!(l.visible(), [0]);
        l.toggle(0, |c| &mut c.hidden);
        l.toggle(last, |c| &mut c.pinned);
        l.home.filter = home::Filter::All;
        assert_eq!(l.visible(), (0..=last).collect::<Vec<_>>());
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

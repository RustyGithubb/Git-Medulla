//! Installer le plugin du Hub dans un projet Unreal. Un seul projet à la fois.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};
use hub_core::vcs::{self, Failure, Kind, Operation, Plugin};

use super::Library;
use super::cloning::hint;
use super::receiving::{FOOT, big, centre, foot_line, head};
use crate::overlay::{Panel, large_area};
use crate::{icons, theme, widgets};

pub(super) struct Plugging {
    pub panel: Panel,
    file: PathBuf,
    stage: Stage,
    /// État du plugin dans le projet ouvert, relu à chaque entrée.
    pub known: Option<(PathBuf, Plugin)>,
}

enum Stage {
    Ask(Plugin),
    Running(Operation<Option<PathBuf>>, bool),
    Failed(Failure),
    /// Installé, avec le dossier de la copie de l'ancien.
    Done(Option<PathBuf>),
}

enum Do {
    Install,
    Cancel,
    Close,
}

impl Default for Plugging {
    fn default() -> Self {
        Plugging { panel: Panel::new("plugin"), file: PathBuf::new(), stage: Stage::Ask(Plugin::Missing), known: None }
    }
}

impl Plugging {
    pub fn busy(&self, file: &Path) -> bool {
        self.working() && self.file == file
    }

    fn working(&self) -> bool {
        matches!(self.stage, Stage::Running(..))
    }

    pub fn cancel(&self) {
        if let Stage::Running(op, _) = &self.stage {
            op.cancel();
        }
    }
}

impl Library {
    pub fn plugging_open(&self) -> bool {
        self.plugging.panel.is_open()
    }

    pub(super) fn look_plugin(&mut self, file: &Path) {
        // Le plugin n'existe que pour Unreal.
        let row = self.rows.iter().find(|r| r.project.file == file && r.project.kind() == hub_core::projects::Kind::Unreal);
        self.plugging.known = row.and_then(|r| r.engine.as_ref().ok()).map(|e| (file.to_path_buf(), vcs::plugin(file, e)));
    }

    /// `None` : aucun moteur pour le compiler.
    pub(super) fn plugin_state(&self, file: &Path) -> Option<Plugin> {
        self.plugging.known.as_ref().filter(|(f, _)| f == file).map(|(_, p)| *p)
    }

    pub(super) fn open_plugging(&mut self, ctx: &egui::Context, file: &Path) {
        self.look_plugin(file);
        // Une installation en route se termine d'abord : le panneau la montre.
        if !self.plugging.working() {
            let state = self.plugin_state(file).unwrap_or(Plugin::Missing);
            (self.plugging.file, self.plugging.stage) = (file.to_path_buf(), Stage::Ask(state));
        }
        if !self.plugging.panel.is_open() {
            self.plugging.panel.toggle(ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn update_plugging(&mut self) {
        let Stage::Running(op, _) = &mut self.plugging.stage else { return };
        let Some(done) = op.poll() else { return };
        self.plugging.stage = match done {
            Ok(copies) => Stage::Done(copies),
            Err(f) if f.kind == Kind::Cancelled => Stage::Ask(Plugin::Missing),
            Err(f) => Stage::Failed(f),
        };
        let file = self.plugging.file.clone();
        self.look_plugin(&file);
        if let (Stage::Ask(state), Some(now)) = (&mut self.plugging.stage, self.plugging.known.as_ref().map(|(_, p)| *p)) {
            *state = now;
        }
    }

    fn install_plugin(&mut self, ctx: &egui::Context) {
        let file = self.plugging.file.clone();
        let Some(engine) = self.rows.iter().find(|r| r.project.file == file).and_then(|r| r.engine.as_ref().ok()).cloned() else { return };
        // Une lecture ou une vérification du serveur laisse la place.
        self.make_room(&file);
        let notify = ctx.clone();
        let started = self.receive_place(&file).map_err(Failure::from).and_then(|place| vcs::install_plugin(place, engine, move || notify.request_repaint()));
        self.plugging.stage = match started {
            Ok(op) => Stage::Running(op, false),
            Err(f) => Stage::Failed(f),
        };
    }

    pub fn show_plugging(&mut self, ctx: &egui::Context) {
        let file = self.plugging.file.clone();
        let name = hub_core::projects::name(&file);
        let engine = self.rows.iter().find(|r| r.project.file == file).and_then(|r| r.engine.as_ref().ok()).map(|e| e.version.to_string()).unwrap_or_default();
        let mut panel = std::mem::replace(&mut self.plugging.panel, Panel::new("plugin"));
        let mut action = None;
        let stage = &self.plugging.stage;
        panel.show(ctx, large_area, |ui, bottom, _| {
            if head(ui, &name, t!("Plugin Unreal", "Unreal plugin")) {
                action = Some(Do::Close);
            }
            centre(ui, bottom - FOOT, |ui| body(ui, stage, &engine));
            foot_line(ui);
            action = foot(ui, stage).or(action.take());
        });
        self.plugging.panel = panel;
        match action {
            Some(Do::Install) => self.install_plugin(ctx),
            Some(Do::Cancel) => {
                if let Stage::Running(op, cancelling) = &mut self.plugging.stage {
                    op.cancel();
                    *cancelling = true;
                }
            }
            Some(Do::Close) => self.plugging.panel.close(ctx),
            None => {}
        }
    }
}

fn body(ui: &mut egui::Ui, stage: &Stage, engine: &str) {
    match stage {
        Stage::Ask(Plugin::Current) => {
            big(ui, &icons::CHECK, t!("Plugin à jour", "Plugin up to date"));
            hint(ui, t!("Dans Unreal : menu Git Medulla, en haut de la fenêtre.", "In Unreal: Git Medulla menu, at the top of the window."));
        }
        Stage::Ask(state) => {
            let title = if *state == Plugin::Missing {
                t!("Réserver et envoyer sans quitter Unreal", "Reserve and send without leaving Unreal")
            } else {
                t!("Le plugin est à mettre à jour", "The plugin needs an update")
            };
            big(ui, &icons::CUBE, title);
            hint(
                ui,
                &t!(
                    format!("Compilé avec Unreal {engine}, environ une minute. Reste sur cette machine."),
                    format!("Built with Unreal {engine}, about a minute. Stays on this computer.")
                ),
            );
        }
        Stage::Running(_, cancelling) => {
            ui.add(egui::Spinner::new().size(theme::ICON_BIG));
            let text = if *cancelling { t!("Arrêt en cours…", "Stopping…") } else { t!("Compilation du plugin…", "Building the plugin…") };
            ui.label(RichText::new(text).font(theme::title_font(theme::SECTION)));
            hint(ui, t!("Tu peux fermer ce panneau : ça continue.", "You can close this panel: it keeps going."));
        }
        Stage::Failed(f) => {
            big(ui, &icons::WARNING, t!("Le plugin n'est pas installé", "The plugin is not installed"));
            hint(ui, &f.error.message);
            if f.kind != Kind::InUse {
                widgets::error_detail(ui, &f.error);
            }
        }
        Stage::Done(copies) => {
            big(ui, &icons::CHECK, t!("Plugin installé", "Plugin installed"));
            hint(ui, t!("Ouvre le projet : le menu Git Medulla est en haut de la fenêtre.", "Open the project: the Git Medulla menu is at the top of the window."));
            if let Some(dir) = copies {
                hint(ui, &t!(format!("Copie de l'ancien : {}", dir.display()), format!("Copy of the old one: {}", dir.display())));
            }
        }
    }
}

fn foot(ui: &mut egui::Ui, stage: &Stage) -> Option<Do> {
    let mut action = None;
    widgets::foot(ui, |ui| {
        let main = match stage {
            Stage::Ask(Plugin::Missing) => Some(t!("Installer", "Install")),
            Stage::Ask(Plugin::Outdated) => Some(t!("Mettre à jour", "Update")),
            Stage::Failed(_) => Some(t!("Réessayer", "Try again")),
            _ => None,
        };
        if let Some(label) = main
            && widgets::primary(ui, label, true).clicked()
        {
            action = Some(Do::Install);
        }
        if let Stage::Running(_, cancelling) = stage
            && ui.add_enabled(!cancelling, egui::Button::new(t!("Annuler", "Cancel"))).clicked()
        {
            action = Some(Do::Cancel);
        }
        if ui.button(t!("Fermer", "Close")).clicked() {
            action = Some(Do::Close);
        }
        ""
    });
    action
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Rect, vec2};

    use super::*;

    fn cases() -> Vec<(&'static str, Library, Vec<&'static str>)> {
        let failure = |kind, m: &str| Failure { kind, error: hub_core::Error::new(m, "détail") };
        vec![
            ("absent", Stage::Ask(Plugin::Missing), vec!["Réserver et envoyer sans quitter Unreal", "Installer"]),
            ("perime", Stage::Ask(Plugin::Outdated), vec!["à mettre à jour", "Reste sur cette machine", "Mettre à jour"]),
            ("ajour", Stage::Ask(Plugin::Current), vec!["Plugin à jour", "Fermer"]),
            ("ouvert", Stage::Failed(failure(Kind::InUse, "Unreal est ouvert sur ce projet.")), vec!["n'est pas installé", "Unreal est ouvert", "Réessayer"]),
            ("fini", Stage::Done(Some("/copies/Jeu/2026-12-25 copie 1".into())), vec!["Plugin installé", "Copie de l'ancien"]),
        ]
        .into_iter()
        .map(|(name, stage, words)| {
            let mut l = Library::with(Default::default(), None, None);
            (l.plugging.file, l.plugging.stage) = (PathBuf::from("/jeux/Lanterne Creuse.uproject"), stage);
            (name, l, words)
        })
        .collect()
    }

    fn read(shape: &egui::Shape, all: &mut String) {
        match shape {
            egui::Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
            _ => {}
        }
    }

    #[test]
    fn chaque_etat_s_affiche() {
        for size in [vec2(1280.0, 800.0), vec2(683.0, 1200.0)] {
            for (name, mut l, words) in cases() {
                let ctx = egui::Context::default();
                theme::apply(&ctx);
                l.plugging.panel.toggle(&ctx);
                let mut text = String::new();
                for _ in 0..4 {
                    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
                    let mut out = ctx.run_ui(input, |ui| l.show_plugging(ui.ctx()));
                    out.textures_delta.clear();
                    text.clear();
                    out.shapes.iter().for_each(|s| read(&s.shape, &mut text));
                }
                for w in words {
                    assert!(text.contains(w), "{name} {size:?} : « {w} » absent de :\n{text}");
                }
            }
        }
    }
}

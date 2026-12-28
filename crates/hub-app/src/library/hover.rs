//! Survol d'une carte de l'accueil : le fond prend l'image de ce projet, comme sur sa page.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;

use super::{Cover, Library};
use crate::{jobs, verre};

/// Une souris qui ne fait que passer ne charge rien.
const WAIT: Duration = Duration::from_millis(80);
/// Entre deux cartes voisines, le fond ne retombe pas.
const LINGER: Duration = Duration::from_millis(150);
/// Fondu d'un fond à l'autre, en secondes.
const FADE: f32 = 0.3;
/// Fonds gardés prêts, de 6 Mo chacun.
const KEPT: usize = 6;

#[derive(Default)]
pub(super) struct Hover {
    /// Projet survolé, et depuis quand.
    wanted: Option<(PathBuf, Instant)>,
    /// La souris a quitté sa carte.
    left: Option<Instant>,
    /// Fond montré : le dernier prêt, tant que celui du projet survolé se charge.
    shown: Option<PathBuf>,
    /// Du moins récemment survolé au plus récent.
    pub scenes: Vec<Cover>,
}

fn fade(file: &Path) -> egui::Id {
    egui::Id::unique(("survol", file))
}

impl Library {
    /// À chaque image de l'accueil : la carte survolée, s'il y en a une.
    pub(super) fn hover(&mut self, ctx: &egui::Context, card: Option<PathBuf>) {
        self.want(ctx, card);
        // Un projet en ligne sans image n'aura pas de fond : celui du précédent ne reste pas.
        let bare = |f: &PathBuf| !self.rows.iter().any(|r| r.project.file == *f) && self.online_image(f).is_none();
        let bare = self.hover.wanted.as_ref().is_some_and(|(f, _)| bare(f));
        let h = &mut self.hover;
        let scene = h.wanted.as_ref().map(|(file, _)| h.scenes.iter().find(|s| s.file == *file));
        match scene {
            Some(Some(s)) if s.texture.is_some() => h.shown = Some(s.file.clone()),
            Some(Some(s)) if s.job.is_none() => h.shown = None,
            Some(_) if !bare => {}
            _ => h.shown = None,
        }
    }

    /// L'accueil est quitté : au retour, rien n'est survolé.
    pub(super) fn leave_hover(&mut self, ctx: &egui::Context) {
        let h = &mut self.hover;
        (h.wanted, h.left, h.shown) = (None, None, None);
        for s in &h.scenes {
            ctx.animate_bool_with_time(fade(&s.file), false, 0.0);
        }
    }

    fn want(&mut self, ctx: &egui::Context, card: Option<PathBuf>) {
        let h = &mut self.hover;
        match card {
            Some(file) => {
                h.left = None;
                if h.wanted.as_ref().is_none_or(|(f, _)| *f != file) {
                    h.wanted = Some((file, Instant::now()));
                }
            }
            None if h.wanted.is_some() => {
                if h.left.get_or_insert_with(Instant::now).elapsed() >= LINGER {
                    (h.wanted, h.left) = (None, None);
                }
                ctx.request_repaint_after(LINGER);
            }
            None => {}
        }
        let Some((file, since)) = h.wanted.clone() else { return };
        if let Some(n) = h.scenes.iter().position(|s| s.file == file) {
            // Le dernier survolé part le dernier.
            h.scenes[n..].rotate_left(1);
            return;
        }
        // Une lecture à la fois ; la suivante part quand elle est finie.
        if since.elapsed() < WAIT || h.scenes.iter().any(|s| s.job.is_some()) {
            ctx.request_repaint_after(WAIT);
            return;
        }
        let ready = [&self.backdrop, &self.scene].into_iter().flatten().find(|s| s.file == file && s.job.is_none());
        let texture = ready.and_then(|s| s.texture.clone());
        let job = match (&texture, self.rows.iter().find(|r| r.project.file == file)) {
            (Some(_), _) => None,
            (None, Some(row)) => Some(jobs::backdrop(ctx, row.pictured())),
            // En ligne : rien tant que son image n'est pas arrivée.
            (None, None) => match self.online_image(&file) {
                Some(image) => Some(jobs::scene_of(ctx, image, self.tab)),
                None => return,
            },
        };
        let h = &mut self.hover;
        if h.scenes.len() >= KEPT {
            h.scenes.remove(0);
        }
        // Une première valeur nulle, pour qu'un fond déjà prêt arrive aussi en fondu.
        ctx.animate_bool_with_time(fade(&file), false, 0.0);
        h.scenes.push(Cover { file, job, texture });
    }

    /// Fond déjà prêt pour la page du projet qui s'ouvre.
    pub(super) fn hovered_scene(&self, file: &Path) -> Option<egui::TextureHandle> {
        self.hover.scenes.iter().find(|s| s.file == file).and_then(|s| s.texture.clone())
    }

    fn strength(&self, ctx: &egui::Context, scene: &Cover) -> f32 {
        let on = scene.texture.is_some() && self.hover.shown.as_ref() == Some(&scene.file);
        ctx.animate_bool_with_time_and_easing(fade(&scene.file), on, FADE, egui::emath::easing::cubic_in_out)
    }

    /// De 0 à 1 : ce que le fond du survol prend à celui de l'accueil.
    pub(super) fn hover_presence(&self, ctx: &egui::Context) -> f32 {
        self.hover.scenes.iter().map(|s| self.strength(ctx, s)).fold(0.0, f32::max)
    }

    /// Peint l'image du projet survolé sur le fond de la fenêtre, sous l'accueil.
    pub fn paint_hover(&self, painter: &egui::Painter, window: egui::Rect, corner: egui::CornerRadius, opacity: f32) {
        for scene in &self.hover.scenes {
            let strength = self.strength(painter.ctx(), scene) * opacity;
            if strength > 0.0
                && let Some((layers, shown)) = self.glass(painter.ctx(), Some(scene), window)
            {
                for (id, uv) in layers {
                    painter.add(verre::mesh(id, window, uv, f32::from(corner.sw), strength * shown));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Row;
    use super::*;
    use hub_core::projects::Project;

    #[test]
    fn fond_du_projet_survole_charge_puis_quitte() {
        let ctx = egui::Context::default();
        let file = |n: usize| PathBuf::from(format!("/p/{n}.uproject"));
        let mut l = Library::with(Default::default(), None, None);
        for n in 0..KEPT + 2 {
            let project = Project { name: n.to_string(), file: file(n), engine_association: None, problem: None };
            l.rows.push(Row { project, engine: Err(hub_core::Error::new("", "")) });
        }
        l.hover(&ctx, Some(file(0)));
        assert!(l.hover.scenes.is_empty(), "la souris ne fait que passer");
        for n in 0..KEPT + 2 {
            l.hover(&ctx, Some(file(n)));
            l.hover.wanted.as_mut().unwrap().1 -= WAIT;
            l.hover(&ctx, Some(file(n)));
            assert_eq!(l.hover.scenes.last().unwrap().file, l.rows[n].project.file);
            // Le suivant attend la fin de cette lecture.
            l.hover.scenes.last_mut().unwrap().job = None;
        }
        // Le fond montré reste pendant que le suivant se charge ; resurvolé, il n'est plus le premier à partir.
        let first = l.hover.scenes[0].file.clone();
        let image = egui::ColorImage::filled([1, 1], egui::Color32::WHITE);
        l.hover.scenes[0].texture = Some(ctx.load_texture("t", image, Default::default()));
        l.hover(&ctx, Some(file(2)));
        assert_eq!((l.hover.shown.as_ref(), &l.hover.scenes[KEPT - 1].file), (Some(&first), &first));
        l.hover(&ctx, Some(file(0)));
        assert_eq!(l.hover.shown.as_ref(), Some(&first));
        assert_eq!(l.hover.scenes.len(), KEPT);
        l.hover(&ctx, None);
        assert!(l.hover.wanted.is_some(), "entre deux cartes, le fond reste");
        *l.hover.left.as_mut().unwrap() -= LINGER;
        l.hover(&ctx, None);
        assert!(l.hover.wanted.is_none() && l.hover.shown.is_none());
        l.hover.shown = Some(first);
        l.hover(&ctx, Some("https://github.com/a/b.git".into()));
        assert!(l.hover.shown.is_none(), "en ligne et sans image");
    }
}

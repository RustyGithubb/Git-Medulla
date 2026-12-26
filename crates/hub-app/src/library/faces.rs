//! Images GitHub des auteurs, à la place de leur initiale.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use hub_core::github;
use hub_core::vcs::{Place, Version};

use super::Library;
use crate::jobs::{self, Job, Poll};

/// Assez pour la plus grande pastille sur un écran dense.
const SIZE: (u32, u32) = (96, 96);
/// Avant de redemander, sans connexion ou sans compte.
const RETRY: Duration = Duration::from_secs(60);

/// Projet, et adresse d'un de ses auteurs.
type Asked = (PathBuf, String);
type Found = Vec<(String, Option<egui::ColorImage>)>;

#[derive(Default)]
pub(super) struct Faces {
    /// Déjà demandés, avec ou sans image. Par projet : un autre, sur GitHub, peut en dire plus.
    asked: HashSet<Asked>,
    job: Option<(Vec<Asked>, Job<Option<Found>>)>,
    /// Pas de nouvelle demande avant.
    wait: Option<Instant>,
}

fn key(email: &str) -> String {
    email.trim().to_lowercase()
}

fn place(email: &str) -> egui::Id {
    egui::Id::unique(("auteur", key(email)))
}

/// Image de l'auteur, si elle est arrivée.
pub(super) fn face(ctx: &egui::Context, email: &str) -> Option<egui::TextureHandle> {
    if email.is_empty() { None } else { ctx.data(|d| d.get_temp(place(email))) }
}

/// Auteurs à demander, avec une version que GitHub peut connaître.
fn missing<'a>(versions: impl Iterator<Item = &'a Version>, done: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let mut list = BTreeMap::new();
    for v in versions {
        let email = key(&v.email);
        // Pas encore envoyée, GitHub ne la connaît pas : attendre plutôt que conclure trop tôt.
        let useful = v.place != Place::Local || github::is_private(&email);
        if useful && !email.is_empty() && !done(&email) {
            list.entry(email).or_insert_with(|| v.id.clone());
        }
    }
    list.into_iter().collect()
}

impl Library {
    pub(super) fn update_faces(&mut self, ctx: &egui::Context) {
        if let Some((asked, job)) = self.faces.job.take() {
            let found = match job.poll() {
                Poll::Waiting => {
                    self.faces.job = Some((asked, job));
                    return;
                }
                Poll::Done(found) => found,
                Poll::Lost => None,
            };
            match found {
                Some(found) => {
                    for (email, image) in found {
                        if let Some(image) = image {
                            let texture = ctx.load_texture(format!("auteur {email}"), image, egui::TextureOptions::LINEAR);
                            ctx.data_mut(|d| d.insert_temp(place(&email), texture));
                        }
                    }
                }
                None => {
                    asked.iter().for_each(|a| _ = self.faces.asked.remove(a));
                    self.faces.wait = Some(Instant::now() + RETRY);
                }
            }
        }
        if self.faces.wait.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let Some(github) = self.accounts.github.clone() else { return };
        let Some((file, wanted)) = self.next_faces(ctx) else { return };
        let asked: Vec<_> = wanted.iter().map(|w| (file.clone(), w.0.clone())).collect();
        self.faces.asked.extend(asked.iter().cloned());
        let job = Job::start(ctx, move || {
            let found = github.faces(file.parent().unwrap_or(Path::new("")), &wanted).ok()?;
            Some(found.into_iter().map(|(email, image)| (email, image.and_then(|f| jobs::thumbnail(&f, SIZE)))).collect())
        });
        self.faces.job = Some((asked, job));
    }

    /// Un projet dont des auteurs n'ont pas été demandés.
    fn next_faces(&self, ctx: &egui::Context) -> Option<(PathBuf, Vec<(String, String)>)> {
        let done = |file: &PathBuf, email: &str| self.faces.asked.contains(&(file.clone(), email.to_owned())) || face(ctx, email).is_some();
        let home = self.infos.iter().map(|(file, i)| (file, missing(i.versions.iter(), |e| done(file, e))));
        let pages = self.servers.iter().filter_map(|(file, s)| Some((file, missing(s.overview()?.versions.iter(), |e| done(file, e)))));
        let browser = self.browser.versions().map(|(file, h)| (file, missing(h.entries.iter().map(|e| &e.version), |e| done(file, e))));
        home.chain(pages).chain(browser).find(|(_, w)| !w.is_empty()).map(|(file, w)| (file.clone(), w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_seule_demande_par_auteur() {
        let v = |id: &str, email: &str, place| Version { id: id.into(), author: "A".into(), email: email.into(), message: "m".into(), date: std::time::SystemTime::now(), place };
        let list = [
            v("1", "Zoe@Example.invalid", Place::Local),
            v("2", "zoe@example.invalid ", Place::Both),
            v("3", "zoe@example.invalid", Place::Both),
            v("4", "max@example.invalid", Place::Local),
            v("5", "9+max@users.noreply.github.com", Place::Local),
            v("6", "", Place::Both),
        ];
        let wanted = missing(list.iter(), |_| false);
        assert_eq!(wanted, [("9+max@users.noreply.github.com".into(), "5".into()), ("zoe@example.invalid".into(), "2".into())]);
        assert!(missing(list.iter(), |e| wanted.iter().any(|w| w.0 == e)).is_empty());
    }
}

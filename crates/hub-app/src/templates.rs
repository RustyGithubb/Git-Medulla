//! Modèles de documents.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Template {
    #[default]
    Empty,
    Design,
    Report,
    Mechanic,
}

impl Template {
    pub const ALL: [Template; 4] = [Template::Empty, Template::Design, Template::Report, Template::Mechanic];

    pub fn name(self) -> &'static str {
        match self {
            Template::Empty => t!("Vide", "Empty"),
            Template::Design => t!("GDD", "GDD"),
            Template::Report => t!("Compte rendu", "Meeting notes"),
            Template::Mechanic => t!("Fiche mécanique", "Mechanic sheet"),
        }
    }

    /// Texte de départ, avec `title` pour titre. `today` : la date du jour.
    pub fn text(self, title: &str, today: &str) -> String {
        let body = match self {
            Template::Empty => return format!("# {title}\n\n"),
            Template::Design => t!(
                "## En une phrase\n\n\n## Expérience du joueur\n\n\n## Boucle de jeu\n\n1. \n2. \n3. \n\n## Mécaniques\n\n- \n\n## Univers et direction artistique\n\n\n## Références\n\n- \n\n## Périmètre\n\n- [ ] Indispensable : \n- [ ] Si on a le temps : \n",
                "## In one sentence\n\n\n## Player experience\n\n\n## Game loop\n\n1. \n2. \n3. \n\n## Mechanics\n\n- \n\n## World and art direction\n\n\n## References\n\n- \n\n## Scope\n\n- [ ] Must have: \n- [ ] Nice to have: \n"
            )
            .to_owned(),
            Template::Report => t!(
                format!("**Date :** {today}  \n**Présents :** \n\n## Sujets\n\n- \n\n## Décisions\n\n- \n\n## À faire\n\n- [ ] \n"),
                format!("**Date:** {today}  \n**Present:** \n\n## Topics\n\n- \n\n## Decisions\n\n- \n\n## To do\n\n- [ ] \n")
            ),
            Template::Mechanic => t!(
                "## But\n\n\n## Fonctionnement\n\n1. \n\n## Commandes\n\n| Action | Touche |\n| --- | --- |\n|  |  |\n\n## Réglages\n\n| Valeur | Départ | Effet |\n| --- | --- | --- |\n|  |  |  |\n\n## Cas particuliers\n\n- \n\n## Retours visuels et sonores\n\n- \n\n## Questions ouvertes\n\n- [ ] \n",
                "## Purpose\n\n\n## How it works\n\n1. \n\n## Controls\n\n| Action | Key |\n| --- | --- |\n|  |  |\n\n## Tuning\n\n| Value | Default | Effect |\n| --- | --- | --- |\n|  |  |  |\n\n## Edge cases\n\n- \n\n## Visual and audio feedback\n\n- \n\n## Open questions\n\n- [ ] \n"
            )
            .to_owned(),
        };
        format!("# {title}\n\n{body}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{Block, parse};
    use std::path::Path;

    #[test]
    fn modeles_lisibles() {
        for t in Template::ALL {
            let blocks = parse(&t.text("Port", "2026-12-25"), Path::new("/a"), Path::new("/a")).unwrap();
            assert!(matches!(blocks[0], Block::Heading(1, _)) && (t == Template::Empty || blocks.len() > 5), "{t:?}");
        }
    }
}

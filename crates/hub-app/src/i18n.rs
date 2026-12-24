//! Textes de l'interface, écrits dans les deux langues là où ils sont affichés :
//! `t!("Réglages", "Settings")`. Seul le français est actif pour l'instant.

pub const ENGLISH: bool = false;

macro_rules! t {
    ($fr:expr, $en:expr $(,)?) => {
        if $crate::i18n::ENGLISH { $en } else { $fr }
    };
}

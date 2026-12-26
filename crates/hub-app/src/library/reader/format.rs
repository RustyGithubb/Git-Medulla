//! Mise en forme du texte choisi. Les places sont en caractères, comme celles du champ de texte.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Grand titre, puis moyen, petit, et retour au texte.
    Heading,
    Bold,
    List,
    Check,
    Link,
}

fn byte(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map_or(text.len(), |(i, _)| i)
}

/// Texte changé, et ce qui y est choisi ensuite.
pub fn apply(text: &str, chosen: Range<usize>, style: Style) -> (String, Range<usize>) {
    match style {
        Style::Bold => bold(text, chosen),
        Style::Link => {
            let word = &text[byte(text, chosen.start)..byte(text, chosen.end)];
            let word = if word.trim().is_empty() || word.contains('\n') { t!("texte", "text") } else { word };
            let from = chosen.start + word.chars().count() + 3;
            let address = t!("adresse", "address");
            (insert(text, chosen, &format!("[{word}]({address})")).0, from..from + address.chars().count())
        }
        Style::Heading | Style::List | Style::Check => lines(text, chosen, style),
    }
}

/// Remplace ce qui est choisi. Le curseur vient après.
pub fn insert(text: &str, chosen: Range<usize>, new: &str) -> (String, Range<usize>) {
    let (a, b) = (byte(text, chosen.start), byte(text, chosen.end));
    let end = chosen.start + new.chars().count();
    (format!("{}{new}{}", &text[..a], &text[b..]), end..end)
}

fn bold(text: &str, chosen: Range<usize>) -> (String, Range<usize>) {
    // Les espaces restent dehors : `** mot **` ne serait pas du gras.
    let word = &text[byte(text, chosen.start)..byte(text, chosen.end)];
    let start = chosen.start + word.chars().take_while(|c| c.is_whitespace()).count();
    let word = word.trim();
    let r = start..start + word.chars().count();
    let (a, b) = (byte(text, r.start), byte(text, r.end));
    if word.len() >= 4 && word.starts_with("**") && word.ends_with("**") {
        return (insert(text, r.clone(), &word[2..word.len() - 2]).0, r.start..r.end - 4);
    }
    if text[..a].ends_with("**") && text[b..].starts_with("**") {
        return (insert(text, r.start - 2..r.end + 2, word).0, r.start - 2..r.end - 2);
    }
    (insert(text, r.clone(), &format!("**{word}**")).0, r.start + 2..r.end + 2)
}

/// Signe de début de ligne et le reste. L'indentation n'est pas comprise.
fn sign(line: &str) -> (&str, &str) {
    let signs = ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ ", "# ", "## ", "### ", "#### ", "##### ", "###### "];
    signs.into_iter().find_map(|s| line.strip_prefix(s).map(|rest| (&line[..s.len()], rest))).unwrap_or(("", line))
}

fn lines(text: &str, chosen: Range<usize>, style: Style) -> (String, Range<usize>) {
    let (a, b) = (byte(text, chosen.start), byte(text, chosen.end));
    let start = text[..a].rfind('\n').map_or(0, |i| i + 1);
    // Une sélection qui finit au début d'une ligne ne la compte pas.
    let last = if b > a && text[..b].ends_with('\n') { b - 1 } else { b };
    let end = text[last..].find('\n').map_or(text.len(), |i| last + i);
    let split = |line: &'_ str| line.len() - line.trim_start().len();
    let old: Vec<&str> = text[start..end].split('\n').collect();
    let alone = old.len() == 1;
    let filled = |l: &&&str| alone || !l.trim().is_empty();
    let first = old.iter().find(filled).map_or("", |l| sign(l.trim_start()).0);
    let new = match style {
        Style::Heading => ["", "# ", "## ", "### "].iter().position(|h| *h == first).map_or("# ", |i| ["# ", "## ", "### ", ""][i]),
        _ => {
            let new = if style == Style::List { "- " } else { "- [ ] " };
            let same = |l: &&str| if style == Style::List { matches!(sign(l.trim_start()).0, "- " | "* " | "+ ") } else { sign(l.trim_start()).0.starts_with("- [") };
            if old.iter().filter(filled).all(same) { "" } else { new }
        }
    };
    let changed: Vec<String> = old
        .iter()
        .map(|l| {
            if !filled(&l) {
                return (*l).to_owned();
            }
            let (indent, rest) = l.split_at(split(l));
            format!("{}{new}{}", if style == Style::Heading { "" } else { indent }, sign(rest).1)
        })
        .collect();
    let block = changed.join("\n");
    let before = text[..start].chars().count();
    let after = before + block.chars().count();
    let out = format!("{}{block}{}", &text[..start], &text[end..]);
    // Une seule ligne : le curseur garde sa place depuis la fin. Sinon toutes les lignes restent choisies.
    if alone && chosen.is_empty() {
        let at = after.saturating_sub(text[b..end].chars().count()).max(before);
        return (out, at..at);
    }
    (out, before..after)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ce qui est entre « » est choisi.
    fn check(before: &str, style: Style, after: &str) {
        let marks = |t: &str| {
            let at: Vec<usize> = t.chars().enumerate().filter(|c| "«»".contains(c.1)).map(|c| c.0).collect();
            (t.replace(['«', '»'], ""), at[0]..at[1] - 1)
        };
        let (text, chosen) = marks(before);
        assert_eq!(apply(&text, chosen, style), marks(after), "{before}");
    }

    #[test]
    fn mise_en_forme() {
        check("l'« été »ici", Style::Bold, "l' **«été»** ici");
        check("l'**«été»** ici", Style::Bold, "l'«été» ici");
        check("«**été**»", Style::Bold, "«été»");
        check("é«»", Style::Bold, "é**«»**");
        for (a, b) in [("Été«» !", "# Été«» !"), ("# Été«» !", "## Été«» !"), ("## Été«»", "### Été«»"), ("### Été«»", "Été«»"), ("- Été«»", "# Été«»")]
        {
            check(a, Style::Heading, b);
        }
        check("a\n«b\n\n  c\n»d", Style::List, "a\n«- b\n\n  - c»\nd");
        check("«- b\n  * c»", Style::List, "«b\n  c»");
        check("«- b\n- c»", Style::Check, "«- [ ] b\n- [ ] c»");
        check("«»", Style::Check, "- [ ] «»");
        check("- [x] fait«»", Style::Check, "fait«»");
        assert_eq!(apply("voir été ici", 5..8, Style::Link).0, format!("voir [été]({}) ici", t!("adresse", "address")));
        assert_eq!(insert("été", 1..2, "ÎLE"), ("éÎLEé".to_owned(), 4..4));
    }
}

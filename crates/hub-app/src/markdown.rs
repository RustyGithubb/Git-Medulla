//! Lecture d'un document Markdown en blocs prêts à afficher. Aucun accès au disque ni au réseau.

use std::path::{Component, Path, PathBuf};

pub use pulldown_cmark::Alignment;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Paragraph(Vec<Span>),
    Code(String),
    Quote(Vec<Block>),
    List { start: Option<u64>, items: Vec<Item> },
    Table { align: Vec<Alignment>, rows: Vec<Row> },
    Image { file: PathBuf, alt: String },
    Rule,
}

/// Cellules d'une ligne de tableau ; la première ligne est l'en-tête.
pub type Row = Vec<Vec<Span>>;

#[derive(Debug, PartialEq)]
pub struct Item {
    /// Case à cocher.
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<Link>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Web(String),
    /// Fichier du projet.
    File(PathBuf),
}

/// Au-delà, les citations et listes imbriquées sont mises à plat : l'affichage est récursif.
const MAX_DEPTH: usize = 16;

/// Blocs, éléments de liste et cellules : au-delà, chaque image de la fenêtre serait trop longue à
/// dessiner. Quelques octets suffisent à demander un tableau géant.
const MAX_PIECES: usize = 10_000;

/// `dir` : dossier du document ; `root` : celui du projet. `None` : trop long.
pub fn parse(text: &str, dir: &Path, root: &Path) -> Option<Vec<Block>> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut b =
        Builder { dir, root, open: vec![Open::default()], text: Vec::new(), style: Span::default(), bold: 0, italic: 0, strike: 0, image: None, raw: None, table: None, pieces: 0 };
    for event in Parser::new_ext(text, options) {
        b.event(event);
        if b.pieces > MAX_PIECES {
            return None;
        }
    }
    b.flush();
    Some(b.open.swap_remove(0).blocks)
}

/// Bloc en cours de lecture, qui en contient d'autres.
#[derive(Default)]
struct Open {
    blocks: Vec<Block>,
    items: Vec<Item>,
    start: Option<u64>,
    checked: Option<bool>,
}

struct Builder<'a> {
    dir: &'a Path,
    root: &'a Path,
    open: Vec<Open>,
    text: Vec<Span>,
    style: Span,
    bold: usize,
    italic: usize,
    strike: usize,
    /// Adresse et texte de remplacement de l'image en cours.
    image: Option<(String, String)>,
    /// Texte brut : code, HTML ou en-tête du fichier.
    raw: Option<String>,
    table: Option<(Vec<Alignment>, Vec<Row>)>,
    pieces: usize,
}

impl Builder<'_> {
    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) | Event::Html(t) => self.push(&t, false),
            Event::Code(t) => self.push(&t, true),
            Event::SoftBreak => self.push(" ", false),
            Event::HardBreak => self.push("\n", false),
            Event::InlineHtml(t) if t.to_ascii_lowercase().starts_with("<br") => self.push("\n", false),
            Event::Rule => {
                self.flush();
                self.block(Block::Rule);
            }
            Event::TaskListMarker(checked) => {
                if let Some(o) = self.open.last_mut() {
                    o.checked = Some(checked);
                }
            }
            // Autres balises HTML ; formules et notes, non activées.
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Link { dest_url, .. } => self.style.link = self.link(&dest_url),
            Tag::Image { dest_url, .. } => self.image = Some((dest_url.into_string(), String::new())),
            Tag::TableHead | Tag::TableRow => {
                if let Some((_, rows)) = &mut self.table {
                    rows.push(Vec::new());
                }
            }
            Tag::TableCell => {}
            block => {
                self.flush();
                match block {
                    Tag::BlockQuote(_) | Tag::Item => self.open.push(Open::default()),
                    Tag::List(start) => self.open.push(Open { start, ..Default::default() }),
                    Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_) => self.raw = Some(String::new()),
                    Tag::Table(align) => self.table = Some((align, Vec::new())),
                    _ => {}
                }
            }
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Emphasis => self.italic -= 1,
            TagEnd::Strong => self.bold -= 1,
            TagEnd::Strikethrough => self.strike -= 1,
            TagEnd::Link => self.style.link = None,
            TagEnd::Image => self.end_image(),
            TagEnd::TableCell => {
                self.pieces += 1;
                let cell = std::mem::take(&mut self.text);
                if let Some(row) = self.table.as_mut().and_then(|t| t.1.last_mut()) {
                    row.push(cell);
                }
            }
            TagEnd::Table => {
                if let Some((align, rows)) = self.table.take() {
                    self.block(Block::Table { align, rows });
                }
            }
            TagEnd::Heading(level) => {
                let text = std::mem::take(&mut self.text);
                self.block(Block::Heading(
                    match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        _ => 4,
                    },
                    text,
                ));
            }
            TagEnd::CodeBlock => {
                let code = self.raw.take().unwrap_or_default();
                self.block(Block::Code(code.trim_end().to_owned()));
            }
            TagEnd::HtmlBlock => {
                let text = without_tags(&self.raw.take().unwrap_or_default());
                self.push(text.trim(), false);
                self.flush();
            }
            TagEnd::MetadataBlock(_) => self.raw = None,
            TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item => {
                self.flush();
                self.close(tag);
            }
            _ => self.flush(),
        }
    }

    fn close(&mut self, tag: TagEnd) {
        self.pieces += 1;
        let too_deep = self.open.len() > MAX_DEPTH;
        let Some(done) = self.open.pop() else { return };
        let Some(parent) = self.open.last_mut() else { return };
        if too_deep || !done.blocks.is_empty() && matches!(tag, TagEnd::List(_)) {
            parent.blocks.extend(done.blocks);
            return;
        }
        match tag {
            TagEnd::Item => parent.items.push(Item { checked: done.checked, blocks: done.blocks }),
            TagEnd::List(_) => parent.blocks.push(Block::List { start: done.start, items: done.items }),
            _ => parent.blocks.push(Block::Quote(done.blocks)),
        }
    }

    fn end_image(&mut self) {
        let Some((url, alt)) = self.image.take() else { return };
        match self.link(&url) {
            Some(Link::File(file)) if self.table.is_none() && self.raw.is_none() => {
                self.flush();
                self.block(Block::Image { file, alt });
            }
            // Dans un tableau, ou en ligne : jamais téléchargée.
            Some(Link::File(_)) => self.push(&alt, false),
            _ => {
                let text = if alt.is_empty() { t!("[image non affichée]", "[image not shown]").to_owned() } else { format!("[image : {alt}]") };
                self.push(&text, false);
            }
        }
    }

    fn push(&mut self, text: &str, code: bool) {
        if let Some((_, alt)) = &mut self.image {
            alt.push_str(text);
        } else if let Some(raw) = &mut self.raw {
            raw.push_str(text);
        } else if !text.is_empty() {
            let span = Span { text: text.to_owned(), bold: self.bold > 0, italic: self.italic > 0, strike: self.strike > 0, code, link: self.style.link.clone() };
            match self.text.last_mut() {
                Some(last) if (Span { text: String::new(), ..last.clone() }) == (Span { text: String::new(), ..span.clone() }) => last.text.push_str(text),
                _ => self.text.push(span),
            }
        }
    }

    /// Range le texte en attente dans un paragraphe.
    fn flush(&mut self) {
        let mut text = std::mem::take(&mut self.text);
        // Blancs laissés autour d'une image.
        if let Some(first) = text.first_mut() {
            first.text = first.text.trim_start().to_owned();
        }
        if let Some(last) = text.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        text.retain(|s| !s.text.is_empty());
        if !text.is_empty() {
            self.block(Block::Paragraph(text));
        }
    }

    fn block(&mut self, block: Block) {
        self.pieces += 1;
        if let Some(o) = self.open.last_mut() {
            o.blocks.push(block);
        }
    }

    fn link(&self, url: &str) -> Option<Link> {
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("https://") || lower.starts_with("http://") {
            return Some(Link::Web(url.to_owned()));
        }
        local(url, self.dir, self.root).map(Link::File)
    }
}

/// Fichier du projet désigné par une adresse relative. Tout ce qui en sort est refusé, notamment
/// `\\serveur\partage`, que Windows irait chercher sur le réseau.
fn local(url: &str, dir: &Path, root: &Path) -> Option<PathBuf> {
    let path = url.split(['#', '?']).next().unwrap_or_default();
    let path = decoded(path)?.replace('\\', "/");
    if path.is_empty() || path.contains([':', '\0']) {
        return None;
    }
    // « / » en tête : depuis la racine du projet, comme sur GitHub.
    let (base, path) = match path.strip_prefix('/') {
        Some(p) => (root, p),
        None => (dir, path.as_str()),
    };
    let mut parts: Vec<_> = base.strip_prefix(root).ok()?.components().collect();
    for c in Path::new(path).components() {
        match c {
            Component::Normal(_) => parts.push(c),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(root.join(parts.iter().collect::<PathBuf>()))
}

/// Remplace les `%20` et semblables.
fn decoded(url: &str) -> Option<String> {
    let bytes = url.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| bytes.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Texte d'un passage en HTML, sans balises ni commentaires.
fn without_tags(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let end = if rest[start..].starts_with("<!--") { "-->" } else { ">" };
        let Some(stop) = rest[start..].find(end) else { return out };
        rest = &rest[start + stop + end.len()..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new(if cfg!(windows) { r"C:\Jeu" } else { "/Jeu" })
    }

    /// Forme courte d'une suite de blocs, pour comparer.
    fn outline(blocks: &[Block]) -> String {
        let text = |t: &[Span]| t.iter().map(|s| s.text.as_str()).collect::<String>();
        let one = |b: &Block| match b {
            Block::Heading(n, t) => format!("h{n}:{}", text(t)),
            Block::Paragraph(t) => format!("p:{}", text(t)),
            Block::Code(c) => format!("code:{c}"),
            Block::Quote(b) => format!("quote({})", outline(b)),
            Block::List { start, items } => {
                let items: Vec<String> = items.iter().map(|i| format!("{}{}", i.checked.map_or("", |c| if c { "[x]" } else { "[ ]" }), outline(&i.blocks))).collect();
                format!("{}({})", start.map_or("ul".to_owned(), |n| format!("ol{n}")), items.join(" | "))
            }
            Block::Table { align, rows } => {
                format!("table{align:?}({})", rows.iter().map(|r| r.iter().map(|c| text(c)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(" | "))
            }
            Block::Image { file, alt } => format!("img:{}:{alt}", file.strip_prefix(root()).unwrap().display().to_string().replace('\\', "/")),
            Block::Rule => "hr".to_owned(),
        };
        blocks.iter().map(one).collect::<Vec<_>>().join("; ")
    }

    fn read(text: &str) -> String {
        outline(&parse(text, &root().join("Docs"), root()).unwrap())
    }

    #[test]
    fn document_de_reference() {
        let text = include_str!("../../../tests/fixtures/docs/reference.md");
        let blocks: Vec<String> = parse(text, &root().join("Docs"), root()).unwrap().iter().map(|b| outline(std::slice::from_ref(b))).collect();
        assert_eq!(
            blocks,
            [
                "h1:Fiche mécanique : la lumière",
                "p:La lanterne éclaire un cône devant le personnage. Elle s'use quand on court.",
                "h2:Règles",
                "ul(p:Portée de 8 mètres.; ul(p:Réduite sous la pluie; ol1(p:de moitié | p:puis du quart) | p:Doublée la nuit) | p:Recharge aux braseros.)",
                "ul([x]p:Prototype | [ ]p:Sons)",
                "h3:Réglages",
                "table[None, Right, Center](Nom,Valeur,Note | portee,800,a|b | usure,0.05,rapide)",
                "code:portee = 800\n\n# pas un titre",
                "quote(p:Une citation; quote(p:dans une autre))",
                "img:Docs/Schémas/carte.png:La carte",
                "img:Docs/absente.png:Absente",
                "p:Avant [image : En ligne] après.",
                "hr",
                "p:Voir le GDD et le site.",
                "p:Texte en HTML",
            ]
        );
        let Block::Paragraph(end) = &parse(text, &root().join("Docs"), root()).unwrap()[13] else { panic!() };
        assert_eq!(end[1].link, Some(Link::File(root().join("Docs").join("GDD final.pdf"))));
        assert_eq!(end[3].link, Some(Link::Web("https://example.com/a".into())));
    }

    #[test]
    fn rien_hors_du_projet() {
        let ok = |url| local(url, &root().join("Docs"), root());
        assert_eq!(ok("../Art/a.png"), Some(root().join("Art").join("a.png")));
        assert_eq!(ok("/Art/a.png#x"), Some(root().join("Art").join("a.png")));
        assert_eq!(ok(r"Art\a%20b.png"), Some(root().join("Docs").join("Art").join("a b.png")));
        for url in ["../../a.png", "//serveur/a.png", r"\\serveur\a.png", "/%5C%5Cserveur/a.png", "C:/a.png", "file:///a.png", "mailto:a", "#titre", "", "%ff"] {
            assert_eq!(ok(url), None, "{url}");
        }
    }

    #[test]
    fn cas_limites() {
        assert_eq!(read(""), "");
        assert_eq!(read("---\ntitre: x\n---\n\nTexte"), "p:Texte");
        assert_eq!(read("<!-- caché -->"), "");
        assert_eq!(read("3. trois\n4. quatre"), "ol3(p:trois | p:quatre)");
        // Petit fichier, énorme tableau ; très longue liste.
        let table = format!("{0}\n{1}\n{2}", "|a".repeat(5000), "|-".repeat(5000), "|x|\n".repeat(50));
        assert_eq!(parse(&table, root(), root()), None);
        assert_eq!(parse(&"- a\n".repeat(100_000), root(), root()), None);
        // Très imbriqué : mis à plat, sans épuiser la pile.
        assert!(read(&(">".repeat(5_000) + " fond")).contains("p:fond"));
        assert!(read(&("- ".repeat(2_000) + "fond")).contains("p:fond"));
        let styled = parse("**gras *et* ~~barré~~** `x`", root(), root()).unwrap();
        let Block::Paragraph(s) = &styled[0] else { panic!() };
        assert_eq!(
            s.iter().map(|s| (s.bold, s.italic, s.strike, s.code)).collect::<Vec<_>>(),
            [
                (true, false, false, false),
                (true, true, false, false),
                (true, false, false, false),
                (true, false, true, false),
                (false, false, false, false),
                (false, false, false, true)
            ]
        );
    }
}

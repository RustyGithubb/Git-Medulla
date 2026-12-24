//! Retire les secrets d'un détail technique, que l'utilisateur peut copier et partager.

const HIDDEN: &str = "[masqué]";

/// Masque les secrets connus, les jetons GitHub, les identifiants et paramètres d'une adresse,
/// et les en-têtes d'autorisation.
pub(super) fn redact(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_owned();
    for secret in secrets.iter().filter(|s| !s.is_empty()) {
        text = text.replace(secret, HIDDEN);
    }
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

fn line(line: &str) -> String {
    // Tout le reste de la ligne : l'en-tête peut contenir des espaces.
    let lower = line.to_ascii_lowercase();
    if let Some(i) = ["authorization:", "authorization=", "extraheader", "password=", "password:"].iter().filter_map(|h| lower.find(h).map(|i| i + h.len())).min() {
        return format!("{} {HIDDEN}", address(&line[..i]));
    }
    tokens(&address(line))
}

/// `https://nom:jeton@hôte/chemin?signature` devient `https://[masqué]@hôte/chemin?[masqué]`.
fn address(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let (before, after) = rest.split_at(i + 3);
        out.push_str(before);
        let end = after.find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '<' | '>')).unwrap_or(after.len());
        let (url, next) = after.split_at(end);
        // Le dernier « @ » d'abord : un mot de passe peut en contenir, ainsi que des « / » et des « ? ».
        let url = url.rsplit_once('@').map_or(url, |(_, host)| {
            out.extend([HIDDEN, "@"]);
            host
        });
        let (url, query) = url.split_once('?').map_or((url, false), |(u, _)| (u, true));
        out.push_str(url);
        if query {
            out.extend(["?", HIDDEN]);
        }
        rest = next;
    }
    out + rest
}

fn tokens(text: &str) -> String {
    const PREFIXES: [&str; 6] = ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"];
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = PREFIXES.iter().filter_map(|p| rest.find(p)).min() {
        out.push_str(&rest[..i]);
        out.push_str(HIDDEN);
        let token = &rest[i..];
        rest = &token[token.find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-' | '.')).unwrap_or(token.len())..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aucun_secret_ne_ressort() {
        let secrets = ["S3cret!".to_owned(), String::new()];
        for text in [
            "fatal: unable to access 'https://moi:S3CR@T/x@github.com/a/b.git/': 403",
            "Authorization: Basic S3CR@T== suite",
            "http.https://github.com/.extraheader=AUTHORIZATION: basic S3CR@T",
            "remote: S3cret! refusé",
            "jeton ghp_S3CR0T, puis gho_S3CR0T et github_pat_11S3CR0T_abc",
            "GET https://stock.example/objet?X-Signature=S3CR0T&b=1 échoue",
            "password=S3CR0T",
            "https://u:S3CR0T?cd@h.fr/x",
            "réglage du dépôt : credential.https://u:S3CR0T@h.fr/.helper",
        ] {
            let out = redact(text, &secrets);
            assert!(!["S3CR@T", "S3CR0T", "S3cret"].iter().any(|s| out.contains(s)), "{out}");
            assert!(out.contains(HIDDEN), "{out}");
        }
    }

    #[test]
    fn le_reste_est_garde() {
        let text = "fatal: unable to access 'https://github.com/a/Forêt.git/': Could not resolve host\nligne 2";
        assert_eq!(redact(text, &[]), text);
        assert_eq!(redact("'https://a:b@h.fr/x.git' échoue", &[]), "'https://[masqué]@h.fr/x.git' échoue");
    }
}

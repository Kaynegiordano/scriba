//! Grandes listes de mots (un mot par ligne, triées par octets), cherchées par dichotomie directement
//! dans le texte embarqué : aucune mémoire de plus, aucun chargement au démarrage.
//!   data/francais-rare.txt  les mots français justes mais rares, absents du dictionnaire principal
//!                           (dictionnaire de Grammalecte : passés simples, subjonctifs, mots savants…)
//!   data/anglais.txt        les mots anglais (dictionnaire de Vim, voir tools/anglais-depuis-vim.py)

const FRENCH_RARE: &str = include_str!("../data/francais-rare.txt");
const ENGLISH: &str = include_str!("../data/anglais.txt");

fn contains(list: &str, word: &str) -> bool {
    let (bytes, w) = (list.as_bytes(), word.as_bytes());
    if w.is_empty() || w.contains(&b'\n') {
        return false;
    }
    let (mut lo, mut hi) = (0usize, bytes.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        // la ligne qui contient `mid`
        let start = bytes[..mid].iter().rposition(|b| *b == b'\n').map_or(0, |p| p + 1);
        let end = bytes[mid..].iter().position(|b| *b == b'\n').map_or(bytes.len(), |p| mid + p);
        let line = bytes[start..end].strip_suffix(b"\r").unwrap_or(&bytes[start..end]);
        match line.cmp(w) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => lo = end + 1,
            std::cmp::Ordering::Greater => hi = start,
        }
    }
    false
}

/// Un mot français juste mais rare (« relookâmes », « multipolaire ») : Scriba ne le connaît pas assez pour en
/// faire la grammaire, mais ce n'est pas une faute.
pub fn french_rare(word: &str) -> bool {
    contains(FRENCH_RARE, word)
}

/// Un mot anglais, courant ou non.
pub fn english(word: &str) -> bool {
    contains(ENGLISH, word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listes() {
        for w in ["trusquinâtes", "multipolaire", "chouchoutages", "cesserions"] {
            assert!(french_rare(w), "{w}");
        }
        for w in ["maison", "voitture", "", "zzzz"] {
            assert!(!french_rare(w), "{w}");
        }
        for w in ["gameplay", "streamer", "awesome", "keyboard", "very", "aardvark", "zucchini"] {
            assert!(english(w), "{w}");
        }
        assert!(!english("voitture") && !english("école"));
        // premier et dernier mot de chaque liste
        for list in [FRENCH_RARE, ENGLISH] {
            assert!(contains(list, list.lines().next().unwrap()));
            assert!(contains(list, list.lines().last().unwrap()));
        }
    }
}

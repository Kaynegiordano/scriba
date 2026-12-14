//! Vérification de la phrase en cours : orthographe, accords sujet-verbe,
//! -er / -é, homophones (a/à, et/est, son/sont…), accord après le déterminant.
//! Règles volontairement simples et expliquées comme en classe de 4e.

use crate::custom;
use crate::lexicon::{fold, pronoun, Cls, Entry, Form, Hint, Lexicon, CND, FP, FS, FUT, IND, IMPF, MP, MS, PAR, PAS, PLUR, PRE, SING};

#[derive(Debug, Clone)]
pub struct Token {
    pub text: String,
    pub lower: String,
    /// position (en caractères) dans la phrase
    pub start: usize,
    pub end: usize,
    /// numéro de phrase (coupée par . ! ?)
    pub sent: usize,
    /// numéro de proposition (coupée aussi par la virgule, les parenthèses, les guillemets)
    pub clause: usize,
    /// collé au mot d'avant par un trait d'union (« puis-je », « dis-moi », « a-t-il »)
    pub hyph: bool,
}

#[derive(Debug, Clone)]
pub struct Correction {
    pub start: usize,
    pub end: usize,
    pub original: String,
    pub replacement: String,
    pub reason: String,
    pub kind: &'static str,
    /// assez sûre pour être appliquée toute seule
    pub auto: bool,
}

const CLITICS: &[&str] =
    &["ne", "n'", "me", "m'", "te", "t'", "se", "s'", "le", "la", "l'", "les", "lui", "leur", "y", "en", "nous", "vous"];
const ADVERBS: &[&str] = &[
    "pas", "bien", "déjà", "jamais", "rien", "tout", "encore", "beaucoup", "trop", "plus", "toujours", "souvent",
    "vraiment", "aussi", "mal", "enfin", "presque", "peu", "très", "si", "tellement", "assez", "super",
];
const PREPS: &[&str] = &["à", "de", "d'", "pour", "sans", "par"];
const MODALS: &[&str] = &[
    "aller", "pouvoir", "vouloir", "devoir", "savoir", "falloir", "faire", "laisser", "aimer", "adorer", "préférer",
    "détester", "espérer", "oser", "sembler", "venir", "souhaiter", "désirer", "compter", "croire", "penser",
];
const DET_PLUR: &[&str] =
    &["les", "des", "ces", "mes", "tes", "ses", "nos", "vos", "leurs", "plusieurs", "quelques", "aux"];
const DET_SING: &[&str] =
    &["le", "la", "un", "une", "ce", "cet", "cette", "mon", "ma", "ton", "ta", "son", "sa", "du", "au", "chaque"];
/// Nombres qui demandent le pluriel (« deux chats ») ; pas « neuf » (adjectif), ni « cent » (sent).
const NUMBERS: &[&str] = &[
    "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "dix", "onze", "douze", "treize", "quatorze", "quinze",
    "seize", "vingt", "trente", "quarante", "cinquante", "soixante",
];
/// Mots qui ouvrent une nouvelle proposition : ce qui suit a son propre sujet.
const CLAUSE_WORDS: &[&str] = &[
    "et", "ou", "mais", "que", "qu'", "qui", "quand", "car", "donc", "si", "comme", "lorsque", "lorsqu'", "puisque",
    "puisqu'", "où", "dont", "parce", "alors", "puis", "ensuite", "enfin", "après", "avant",
];

fn det_plur(w: &str) -> bool {
    DET_PLUR.contains(&w) || NUMBERS.contains(&w)
}

/// Genre-nombre que demande un déterminant (masque MS/FS/MP/FP).
fn det_gn(w: &str) -> Option<u8> {
    Some(match w {
        "le" | "un" | "ce" | "cet" | "du" | "au" => MS,
        // « mon amie » : mon / ton / son vont aussi devant un nom féminin qui commence par une voyelle
        "mon" | "ton" | "son" => SING,
        "la" | "une" | "cette" | "ma" | "ta" | "sa" => FS,
        "l'" | "notre" | "votre" | "leur" | "chaque" => SING,
        w if det_plur(w) => PLUR,
        _ => return None,
    })
}

fn starts_with_vowel(w: &str) -> bool {
    w.starts_with(['a', 'e', 'é', 'è', 'ê', 'ë', 'i', 'î', 'ï', 'o', 'ô', 'ö', 'u', 'ù', 'û', 'ü', 'y', 'à', 'â', 'ä', 'œ', 'æ'])
}

/// Premier mot de la proposition qui contient `i` (après « et », « quand », « parce que »…).
const DETERMINERS: &[&str] = &["les", "des", "ces", "ses", "mes", "tes", "nos", "vos", "leurs", "cet", "cette"];

fn clause_start(toks: &[Token], i: usize) -> usize {
    let mut s = i;
    while s > 0 && toks[s - 1].clause == toks[i].clause && !CLAUSE_WORDS.contains(&toks[s - 1].lower.as_str()) {
        s -= 1;
    }
    s
}

fn same_sound(a: &str, b: &str) -> bool {
    use crate::phonetics::{key, phonemes};
    key(&phonemes(a, true)) == key(&phonemes(b, true))
}

fn is_apostrophe(c: char) -> bool {
    c == '\'' || c == '’'
}

fn subject_of(word: &str) -> Option<u8> {
    match word {
        "je" | "j'" => Some(1),
        "tu" => Some(2),
        "il" | "elle" | "on" | "ça" => Some(3),
        "nous" => Some(4),
        "vous" => Some(5),
        "ils" | "elles" => Some(6),
        _ => None,
    }
}

/// Découpe la phrase en mots. « j' », « l' » restent des mots ; « aujourd'hui »,
/// « peut-être » sont recollés s'ils existent dans le dictionnaire.
pub fn tokenize(lex: &Lexicon, chars: &[char]) -> Vec<Token> {
    let mut raw: Vec<Token> = Vec::new();
    let mut sent = 0;
    let mut clause = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_alphabetic() {
                i += 1;
            }
            if i < chars.len() && is_apostrophe(chars[i]) {
                i += 1;
            }
            let text: String = chars[start..i].iter().map(|c| if is_apostrophe(*c) { '\'' } else { *c }).collect();
            let hyph = start > 0 && chars[start - 1] == '-' && start > 1 && chars[start - 2].is_alphabetic();
            raw.push(Token { lower: text.to_lowercase(), text, start, end: i, sent, clause, hyph });
            continue;
        }
        if matches!(c, '.' | '!' | '?' | ';' | ':') {
            sent += 1;
        }
        if matches!(c, '.' | '!' | '?' | ';' | ':' | ',' | '(' | ')' | '"' | '«' | '»' | '\n') {
            clause += 1;
        }
        i += 1;
    }
    // recoller « aujourd'hui », « peut-être », « grand-mère »
    let mut out: Vec<Token> = Vec::with_capacity(raw.len());
    for t in raw {
        if let Some(prev) = out.last_mut() {
            let glued = prev.end == t.start && prev.text.ends_with('\'');
            let hyphen = prev.end + 1 == t.start && chars.get(prev.end) == Some(&'-');
            if glued || hyphen {
                let joined = if hyphen { format!("{}-{}", prev.text, t.text) } else { format!("{}{}", prev.text, t.text) };
                if lex.lookup(&joined).is_some() {
                    prev.lower = joined.to_lowercase();
                    prev.text = joined;
                    prev.end = t.end;
                    continue;
                }
            }
        }
        out.push(t);
    }
    out
}

/// Sujet « groupe du nom » en début de proposition : « Les chats | dorment », « Le petit chien | aboie ».
fn noun_subject(lex: &Lexicon, toks: &[Token], i: usize) -> Option<(u8, usize)> {
    if let Some((p, k, _)) = noun_group(lex, toks, i) {
        return Some((p, k));
    }
    // « les professeurs nous | ont » : on saute les petits pronoms entre le groupe et le verbe
    let mut j = i;
    while j > 0 && toks[j - 1].clause == toks[i].clause && CLITICS.contains(&toks[j - 1].lower.as_str()) {
        j -= 1;
    }
    if j == i {
        return None;
    }
    noun_group(lex, toks, j).map(|(p, k, _)| (p, k))
}

/// Les genres possibles d'un mot (MS|MP pour le masculin, FS|FP pour le féminin).
fn genders(gn: u8) -> u8 {
    (if gn & (MS | MP) != 0 { MS | MP } else { 0 }) | (if gn & (FS | FP) != 0 { FS | FP } else { 0 })
}

/// Le groupe du nom qui ouvre la proposition et finit juste avant `i` (« le petit chat », « la porte »,
/// « le chat noir ») : (personne, indice du nom, genre-nombre du groupe).
fn noun_group(lex: &Lexicon, toks: &[Token], i: usize) -> Option<(u8, usize, u8)> {
    let start = clause_start(toks, i);
    let span = i.checked_sub(start)?;
    if span < 2 {
        return None;
    }
    let det = toks[start].lower.as_str();
    if matches!(det, "du" | "au" | "aux") {
        return None;
    }
    let dmask = det_gn(det)?;
    let adj = |k: usize| lex.lookup(&toks[k].lower).is_some_and(|e| e.top_tag() == "ADJ");
    let k = match span {
        2 => start + 1,
        3 if adj(start + 1) => start + 2,
        3 if adj(start + 2) => start + 1,
        // « les filles de ma classe | sont » : le nom, puis son complément introduit par « de »
        _ => complement_head(lex, toks, start, i)?,
    };
    let noun = lex.lookup(&toks[k].lower)?;
    if noun.top_tag() != "NOM" {
        return None;
    }
    let gn = match dmask & genders(noun.gn) {
        0 => dmask,
        g => g,
    };
    // « le chat et le chien | jouent », « le ciel et la mer | sont bleus » : deux groupes reliés par « et »
    // forment un sujet pluriel (au féminin seulement si les deux sont féminins)
    if let Some((_, _, gn0)) = coordinated_with(lex, toks, start) {
        let fem = (gn | gn0) & (MS | MP) == 0;
        return Some((6, k, if fem { FP } else { MP }));
    }
    Some((if dmask & SING == 0 { 6 } else { 3 }, k, gn))
}

/// Noms collectifs : « la plupart des élèves sont », « un tas de choses restent » (les deux accords se disent).
const COLLECTIVE: &[&str] = &[
    "plupart", "majorité", "minorité", "moitié", "foule", "tas", "nombre", "groupe", "bande", "ensemble", "reste",
    "totalité", "partie", "série", "dizaine", "douzaine", "vingtaine", "centaine", "millier", "multitude", "quantité",
    "infinité", "masse", "troupe", "équipe", "famille",
];

/// « les filles de ma classe », « le chien du voisin » : le nom principal d'un groupe qui commence en `start`
/// et finit juste avant `i`, suivi d'un complément en « de » (au plus trois mots).
fn complement_head(lex: &Lexicon, toks: &[Token], start: usize, i: usize) -> Option<usize> {
    let is = |k: usize, tag: &str| lex.lookup(&toks[k].lower).is_some_and(|e| e.top_tag() == tag);
    let mut k = start + 1;
    if k < i && is(k, "ADJ") {
        k += 1;
    }
    if k >= i || !is(k, "NOM") || COLLECTIVE.contains(&toks[k].lower.as_str()) {
        return None;
    }
    let mut m = k + 1;
    if m < i && is(m, "ADJ") {
        m += 1;
    }
    if m >= i || !matches!(toks[m].lower.as_str(), "de" | "du" | "des" | "d'") {
        return None;
    }
    let rest = &toks[m + 1..i];
    if rest.is_empty() || rest.len() > 3 {
        return None;
    }
    let ok = rest
        .iter()
        .all(|t| det_gn(&t.lower).is_some() || lex.lookup(&t.lower).is_some_and(|e| matches!(e.top_tag(), "NOM" | "ADJ")));
    let last = lex.lookup(&rest[rest.len() - 1].lower).is_some_and(|e| e.top_tag() == "NOM");
    (ok && last).then_some(k)
}

/// Le groupe du nom qui précède « et » juste avant `start` (« le chat » dans « le chat et le chien »).
fn coordinated_with(lex: &Lexicon, toks: &[Token], start: usize) -> Option<(u8, usize, u8)> {
    let et = start.checked_sub(1)?;
    if toks[et].lower != "et" || toks[et].sent != toks[start].sent {
        return None;
    }
    noun_group(lex, toks, et)
}

/// Début du sujet qui commence en `start`, en remontant les groupes coordonnés (« le chat et le chien »).
fn subject_start(lex: &Lexicon, toks: &[Token], start: usize) -> usize {
    match coordinated_with(lex, toks, start) {
        Some(_) => subject_start(lex, toks, clause_start(toks, start - 1)),
        None => start,
    }
}

/// Formes de « être » au pluriel (« êtes » mis à part : « vous êtes gentil » peut s'adresser à une seule personne).
const PLURAL_ETRE: &[&str] =
    &["sommes", "sont", "étions", "étaient", "serons", "seront", "serions", "seraient", "soyons", "soient", "fûmes", "furent"];

/// Genre-nombre attendu après « être » placé en `j` : celui du sujet, mis au pluriel quand le verbe l'est
/// (« les filles de ma classe sont », « mon frère et moi sommes »).
fn etre_subject(lex: &Lexicon, toks: &[Token], j: usize) -> Option<(u8, String)> {
    let w = toks[j].lower.as_str();
    let plural = PLURAL_ETRE.contains(&w);
    match subject_gn(lex, toks, j) {
        Some((gn, who)) if plural && gn & PLUR == 0 => Some((if gn & (MS | MP) == 0 { FP } else { MP }, who)),
        Some(x) => Some(x),
        None if plural => {
            // (le genre reste ouvert : « toutes les filles sont parties », « les oranges dans ce sac sont pourries »)
            let who = if matches!(w, "sommes" | "étions" | "serons" | "serions" | "soyons" | "fûmes") { "nous" } else { "ils" };
            Some((PLUR, who.to_string()))
        }
        None => None,
    }
}

/// « mon frère et moi sommes | allés » : une forme plurielle de « être » juste avant (adverbes sautés), même
/// quand le sujet n'est pas reconnu.
fn plural_etre_before(toks: &[Token], i: usize) -> Option<usize> {
    let j = prev_index(toks, i, ADVERBS)?;
    PLURAL_ETRE.contains(&toks[j].lower.as_str()).then_some(j)
}

/// Genre-nombre du sujet du verbe être / avoir placé en `j` (« elle », « les filles », « nous »).
fn subject_gn(lex: &Lexicon, toks: &[Token], j: usize) -> Option<(u8, String)> {
    if let Some((_, k)) = subject_before(toks, j) {
        let w = toks[k].lower.as_str();
        let gn = match w {
            "elle" => FS,
            "elles" => FP,
            "ils" => MP,
            "il" => MS,
            "nous" => PLUR,
            _ => return None,
        };
        return Some((gn, w.to_string()));
    }
    let (_, k, gn) = noun_group(lex, toks, j)?;
    let start = subject_start(lex, toks, clause_start(toks, j));
    let words: Vec<&str> = toks[start..=k].iter().map(|t| t.lower.as_str()).collect();
    Some((gn, words.join(" ")))
}

/// Personne du sujet pronom juste avant le mot `i` (en sautant ne, le, lui…).
/// « il nous parle » -> il ; « les enfants nous parlent » -> inconnu.
fn subject_before(toks: &[Token], i: usize) -> Option<(u8, usize)> {
    let mut found: Option<(u8, usize)> = None;
    let mut j = i;
    while j > 0 {
        j -= 1;
        let t = &toks[j];
        if t.sent != toks[i].sent {
            break;
        }
        // « puis-je poser », « dis-moi » : le pronom après le trait d'union est le sujet du verbe d'avant
        if t.hyph {
            return None;
        }
        if let Some(p) = subject_of(&t.lower) {
            // « ça » au milieu de la proposition (« ils ont fait ça ces mecs ») est un complément, pas un sujet
            if t.lower == "ça" && clause_start(toks, j) != j {
                return found;
            }
            found = Some((p, j));
            if t.lower != "nous" && t.lower != "vous" {
                return found;
            }
            continue;
        }
        if CLITICS.contains(&t.lower.as_str()) {
            continue;
        }
        // « nous / vous » précédé d'un autre mot : complément, sujet inconnu
        return if found.is_some_and(|(_, k)| toks[k].lower == "nous" || toks[k].lower == "vous") {
            None
        } else {
            found
        };
    }
    found
}

fn prev_index(toks: &[Token], i: usize, skip: &[&str]) -> Option<usize> {
    let mut j = i;
    while j > 0 {
        j -= 1;
        if toks[j].sent != toks[i].sent {
            return None;
        }
        if !skip.contains(&toks[j].lower.as_str()) {
            return Some(j);
        }
    }
    None
}

fn lemma_is(lex: &Lexicon, e: &Entry, names: &[&'static str]) -> Option<&'static str> {
    e.verbs.iter().find_map(|(l, _)| {
        let n = lex.lemma_name(*l);
        names.iter().find(|x| **x == n).copied()
    })
}

/// Auxiliaire (avoir / être) conjugué juste avant le mot `i`, avec un sujet.
fn aux_before(lex: &Lexicon, toks: &[Token], i: usize) -> Option<(&'static str, usize)> {
    let mut j = prev_index(toks, i, ADVERBS)?;
    // « as-tu acheté », « a-t-il fini » : le sujet est inversé, l'auxiliaire est avant lui
    let mut inverted = false;
    while toks[j].hyph && j > 0 && subject_of(&toks[j].lower).or((toks[j].lower == "t").then_some(3)).is_some() {
        j -= 1;
        inverted = true;
    }
    let e = lex.lookup(&toks[j].lower)?;
    let aux = lemma_is(lex, e, &["avoir", "être"])?;
    // « je regrette d'avoir négligé », « après être parti » : l'auxiliaire à l'infinitif n'a pas de sujet
    if matches!(toks[j].lower.as_str(), "avoir" | "être") {
        return Some((aux, j));
    }
    if !e.is_finite() || (!inverted && subject_before(toks, j).is_none() && noun_subject(lex, toks, j).is_none()) {
        return None;
    }
    Some((aux, j))
}

/// Mot (préposition ou verbe comme aller, pouvoir…) qui demande un infinitif après lui.
fn wants_infinitive(lex: &Lexicon, toks: &[Token], i: usize) -> Option<usize> {
    let mut skip: Vec<&str> = CLITICS.to_vec();
    skip.push("pas");
    let mut j = prev_index(toks, i, &skip)?;
    // « peux-tu fermer », « puis-je poser » : le verbe est avant le pronom inversé
    while toks[j].hyph && j > 0 && subject_of(&toks[j].lower).is_some() {
        j -= 1;
    }
    let w = toks[j].lower.as_str();
    if PREPS.contains(&w) {
        // « à la console », « de la tarte » : « la » est un article, le mot peut être un nom
        let article = j + 1 < i && matches!(toks[j + 1].lower.as_str(), "le" | "la" | "les" | "l'");
        if article && lex.lookup(&toks[i].lower).is_some_and(|e| e.has_tag("NOM")) {
            return None;
        }
        return Some(j);
    }
    let e = lex.lookup(w)?;
    if matches!(e.top_tag(), "VER" | "AUX") && lemma_is(lex, e, MODALS).is_some() {
        return Some(j);
    }
    None
}

/// Le déterminant devant le mot `i` (« les chats », « une grande maison ») : (genre-nombre demandé, indice).
fn det_number(toks: &[Token], i: usize, lex: &Lexicon) -> Option<(u8, usize)> {
    let mut j = i.checked_sub(1)?;
    // un adjectif peut se glisser entre les deux : « les petits chats »
    if toks[j].sent == toks[i].sent && lex.lookup(&toks[j].lower).is_some_and(|e| e.top_tag() == "ADJ") && j > 0 {
        let k = j - 1;
        if det_gn(&toks[k].lower).is_some() && toks[k].lower != "l'" {
            j = k;
        }
    }
    if toks[j].clause != toks[i].clause {
        return None;
    }
    let w = toks[j].lower.as_str();
    // « quelle équipe », « quel problème » : un nom suit, comme après un déterminant
    match w {
        "quel" => return Some((MS, j)),
        "quelle" => return Some((FS, j)),
        _ => {}
    }
    if !(det_plur(w) || DET_SING.contains(&w) || w == "l'") {
        return None;
    }
    let mut gn = det_gn(w)?;
    // « mon », « ton », « son » devant une consonne : masculin
    if matches!(w, "mon" | "ton" | "son") && j + 1 == i && !starts_with_vowel(&toks[i].lower) && !toks[i].lower.starts_with('h') {
        gn = MS;
    }
    Some((gn, j))
}

/// Ce que la phrase attend au mot `i` (pour classer les propositions).
pub fn hint(lex: &Lexicon, toks: &[Token], i: usize) -> Hint {
    let pronoun = subject_before(toks, i);
    // « les enfants mang… » -> mangent ; « les enfants qui jou… » -> jouent
    let group = if pronoun.is_none() { noun_subject(lex, toks, i).or_else(|| qui_subject(lex, toks, i)) } else { None };
    // « Paul corrgie le texte », « Scriba corrgie » : un prénom (inconnu, majuscule, en tête de proposition) juste avant
    let name = (pronoun.is_none() && group.is_none() && i > 0)
        .then(|| i - 1)
        .filter(|&k| {
            toks[k].sent == toks[i].sent
                && clause_start(toks, k) == k
                && toks[k].text.chars().next().is_some_and(|c| c.is_uppercase())
                && lex.lookup(&toks[k].lower).is_none()
        })
        .map(|k| (3u8, k));
    let group = group.or(name);
    Hint {
        person: pronoun.or(group).map(|(p, _)| p),
        pronoun: pronoun.is_some(),
        participle: aux_before(lex, toks, i).is_some(),
        etre: aux_before(lex, toks, i).is_some_and(|(a, _)| a == "être"),
        infinitive: wants_infinitive(lex, toks, i).is_some(),
        number: det_number(toks, i, lex).map(|(n, _)| n),
        to: toks
            .get(i + 1)
            .is_some_and(|n| n.sent == toks[i].sent && matches!(n.lower.as_str(), "à" | "a" | "au" | "aux" | "en" | "chez" | "dans")),
        // le mot d'avant, pour le modèle de contexte (le mot d'après n'est connu qu'une fois tapé : voir `check`)
        prev: if i > 0 && toks[i - 1].clause == toks[i].clause { lex.ngrams().id(&toks[i - 1].lower) } else { Some(0) },
        next: None,
        prev_cls: Cls::Any,
        next_cls: Cls::Any,
        next_vowel: false,
    }
}

fn match_case(model: &str, word: &str) -> String {
    let mut cs = model.chars();
    match cs.next() {
        Some(f) if f.is_uppercase() && model.chars().count() > 1 && cs.all(|c| !c.is_lowercase()) => word.to_uppercase(),
        Some(f) if f.is_uppercase() => {
            let mut w = word.chars();
            w.next().map(|c| c.to_uppercase().chain(w).collect()).unwrap_or_default()
        }
        _ => word.to_string(),
    }
}

/// « il ont », « elle sont », « il font » : le verbe au pluriel ne se prononce pas comme au singulier (a, est, fait) ;
/// c'est plus sûrement le sujet qui a perdu son s.
fn plural_pronoun(lex: &Lexicon, pron: &str, verb: &Entry) -> Option<&'static str> {
    let plural = match pron {
        "il" => "ils",
        "elle" => "elles",
        _ => return None,
    };
    if !verb.has_person(6) || verb.has_person(3) {
        return None;
    }
    let sing = verb.verbs.iter().find_map(|(l, fs)| {
        fs.iter().find(|f| f.person == 6).and_then(|f| lex.conj(*l, Form { person: 3, ..*f }))
    })?;
    (!same_sound(sing, &verb.word)).then_some(plural)
}

fn ending_tip(p: u8, subject: &str) -> String {
    let rule = match p {
        1 => "le verbe se termine souvent par -e, -s ou -x",
        2 => "le verbe se termine par -s (ou -x)",
        3 => "pas de -s : le verbe se termine par -e, -t ou -d",
        4 => "le verbe se termine par -ons",
        5 => "le verbe se termine par -ez",
        _ => "le verbe se termine par -ent (ou -ont)",
    };
    format!("Avec « {subject} », {rule}.")
}

fn plural_of(lex: &Lexicon, w: &str) -> Option<String> {
    let mut c = vec![format!("{w}s"), format!("{w}x")];
    if let Some(stem) = w.strip_suffix("al").or_else(|| w.strip_suffix("ail")) {
        c.insert(0, format!("{stem}aux"));
    }
    c.into_iter().find(|x| lex.lookup(x).is_some_and(|e| e.gn & PLUR != 0))
}

fn singular_of(lex: &Lexicon, w: &str) -> Option<String> {
    let mut c = Vec::new();
    if let Some(stem) = w.strip_suffix("aux") {
        c.push(format!("{stem}al"));
    }
    if let Some(stem) = w.strip_suffix('s').or_else(|| w.strip_suffix('x')) {
        c.push(stem.to_string());
    }
    c.into_iter().find(|x| lex.lookup(x).is_some_and(|e| e.gn & SING != 0))
}

/// Participe passé d'un verbe en -er, accordé avec le sujet si l'auxiliaire est « être ».
fn participle(lex: &Lexicon, lemma: &str, aux: &str, subject: &str) -> Option<String> {
    let stem = lemma.strip_suffix("er")?;
    let ending = match (aux, subject) {
        ("être", "elle") => "ée",
        ("être", "elles") => "ées",
        ("être", "ils") => "és",
        _ => "é",
    };
    let p = format!("{stem}{ending}");
    lex.lookup(&p).map(|_| p)
}

/// Mots qui ne se distinguent que par un accent : seul le sujet de la phrase permet de choisir.
/// (mot écrit sans accent, [(mot juste, indices du sens, écrits sans accent)])
type Cues = &'static [(&'static str, &'static [&'static str])];
const CUES: &[(&str, Cues)] = &[
    ("peche", &[
        ("pêche", &["poisson", "poissons", "canne", "mer", "riviere", "lac", "filet", "bateau", "truite", "saumon", "peche", "pecheur", "pecher",
                    "fruit", "fruits", "abricot", "nectarine", "tarte", "jus", "noyau", "peches", "dessert", "mange", "mangeons", "etang"]),
        ("pèche", &["ca", "probleme", "defaut", "erreur", "faute", "souci", "faiblesse", "ou"]),
        ("péché", &["eglise", "dieu", "confession", "pardon", "religion", "capital", "mignon", "mortel", "pretre", "cure", "diable", "enfer", "paradis", "ange", "bible"]),
    ]),
    ("tache", &[
        ("tache", &["vetement", "vetements", "chemise", "pull", "encre", "nettoyer", "enlever", "laver", "sale", "rousseur", "rousseurs", "soleil", "peau", "cafe", "sauce", "pantalon", "robe", "nappe", "detachant", "tee-shirt", "tshirt"]),
        ("tâche", &["devoir", "devoirs", "travail", "menagere", "menageres", "accomplir", "effectuer", "mission", "exercice", "projet", "difficile", "facile", "importante", "realiser", "terminer"]),
    ]),
    ("mur", &[
        ("mur", &["peinture", "brique", "briques", "maison", "escalier", "beton", "fissure", "grimpe", "affiche", "poster", "peindre"]),
        ("mûr", &["fruit", "fruits", "raisin", "tomate", "tomates", "banane", "cerise", "abricot", "melon", "pomme", "cueillir", "recolter", "arbre", "verger"]),
    ]),
    ("pate", &[
        ("pâte", &["pizza", "gateau", "tarte", "crepe", "crepes", "modeler", "farine", "dentifrice", "amande", "tartiner", "petrir", "cuisine", "recette"]),
        ("pâtes", &["spaghetti", "spaghettis", "cuire", "cuites", "nouilles", "diner", "dejeuner", "carbonara", "sauce", "bolognaise", "macaroni", "macaronis"]),
        ("pâté", &["foie", "campagne", "terrine", "viande", "tartine", "charcuterie", "croute"]),
    ]),
    ("pates", &[
        ("pâtes", &["spaghetti", "spaghettis", "cuire", "cuites", "nouilles", "diner", "dejeuner", "carbonara", "sauce", "bolognaise", "macaroni", "macaronis", "manger", "mange", "mangeons", "assiette", "fromage", "gratin", "tomate"]),
        ("pâtés", &["foie", "campagne", "terrine", "viande", "tartine", "charcuterie", "croute", "maison"]),
        ("pattes", &["chien", "chat", "animal", "animaux", "araignee", "poule", "oiseau", "griffes", "quatre", "arriere", "avant"]),
    ]),
    ("cote", &[
        ("côte", &["mer", "plage", "bretonne", "rotie", "roti", "porc", "boeuf", "os", "brisee", "cassee", "falaise", "ocean", "littoral", "bord"]),
        ("côté", &["a", "de", "du", "gauche", "droit", "droite", "autre", "cote", "dautre", "voisin", "coin", "pres"]),
    ]),
];

/// Le mot juste d'après les indices de la phrase (avant et après le mot) ; rien si les indices ne tranchent pas.
fn cue_choice(lex: &Lexicon, toks: &[Token], i: usize) -> Option<&'static str> {
    let plain = fold(&toks[i].lower);
    let (_, variants) = CUES.iter().find(|(p, _)| *p == plain)?;
    // on ne touche qu'à un mot écrit sans accent : un mot déjà accentué est présumé voulu
    if toks[i].lower != plain {
        return None;
    }
    let words: Vec<String> = toks
        .iter()
        .enumerate()
        .filter(|(j, t)| *j != i && t.sent == toks[i].sent)
        .map(|(_, t)| fold(t.lower.trim_end_matches('\'')))
        .collect();
    let mut scored: Vec<(&'static str, usize)> =
        variants.iter().map(|(v, cues)| (*v, words.iter().filter(|w| cues.contains(&w.as_str())).count())).collect();
    scored.sort_by_key(|s| std::cmp::Reverse(s.1));
    let (best, n) = scored[0];
    if n == 0 || scored.get(1).is_some_and(|s| s.1 == n) {
        return None;
    }
    // après « a », « est », « ont »… : le participe (« il a pêché un poisson »)
    if best == "pêche" && aux_before(lex, toks, i).is_some() {
        return Some("pêché");
    }
    Some(best)
}

/// Le mot `i` est-il de l'anglais ? Un mot de la liste anglaise n'est jamais corrigé (« very », « game »,
/// « live », « just »), même seul dans une phrase française. Deux exceptions seulement : un mot qui a une
/// version accentuée en français (« the » : thé), sauf s'il est voisin d'un autre mot anglais, et une
/// apostrophe oubliée juste après « je », « ne »… (« je men vais » : m'en).
fn is_english(lex: &Lexicon, toks: &[Token], i: usize) -> bool {
    let lower = toks[i].lower.as_str();
    if i > 0
        && missing_apostrophe(lex, lower).is_some()
        && toks[i - 1].sent == toks[i].sent
        && matches!(
            toks[i - 1].lower.as_str(),
            "je" | "j'" | "tu" | "il" | "elle" | "on" | "ils" | "elles" | "ne" | "n'" | "me" | "m'" | "te" | "t'" | "se" | "s'"
        )
    {
        return false;
    }
    // (un prénom avec sa majuscule n'en fait pas partie : « Paul » est aussi dans le dictionnaire anglais)
    let alien = |j: usize| {
        toks.get(j).is_some_and(|t| t.sent == toks[i].sent && !t.text.starts_with(char::is_uppercase) && english_only(lex, &t.lower))
    };
    if (i > 0 && alien(i - 1)) || alien(i + 1) {
        return true;
    }
    any_english(lex, lower) && lex.same_letters(lower).is_empty()
}

/// Un mot anglais : de la liste des mots courants (« very », « game », « live » : toujours), ou du grand
/// dictionnaire anglais s'il ne ressemble pas de près à un mot français courant (« exercise » : exercice,
/// « lesson » : leçon, « jaime » : j'aime restent des fautes d'élève ; « gameplay », « streamer » sont anglais).
fn any_english(lex: &Lexicon, w: &str) -> bool {
    crate::english::is_word(w)
        // (quatre lettres au moins : les mots anglais très courts qui comptent sont dans la liste courante)
        || (w.chars().count() >= 4 && crate::wordlist::english(w) && !lex.near_common(w) && missing_apostrophe(lex, w).is_none())
}

/// « le smots » -> (les, mots) ; « l etruc » -> (le, truc) ; « lesm ots » -> (les, mots). L'un des deux morceaux
/// tapés n'existe pas, les deux mots obtenus sont courants et vont souvent ensemble ; aucun mot anglais.
fn moved_space(lex: &Lexicon, a: &str, b: &str) -> Option<(String, String)> {
    let known = |w: &str| lex.lookup(w).is_some() || custom::knows(w);
    if (known(a) && known(b)) || english_only(lex, a) || english_only(lex, b) {
        return None;
    }
    if !a.chars().chain(b.chars()).all(|c| c.is_alphabetic()) {
        return None;
    }
    let (ac, bc): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut cands: Vec<(String, String)> = Vec::new();
    // (une lettre doublée par erreur n'est pas une espace mal placée : « vouss avez » est « vous avez »,
    // « ttrouver » est « trouver »)
    if bc.len() >= 3 && !known(b) && bc[0] != bc[1] {
        cands.push((ac.iter().chain(&bc[..1]).collect(), bc[1..].iter().collect()));
    }
    if ac.len() >= 2 && bc.len() >= 2 && !known(a) && !(ac.len() >= 2 && ac[ac.len() - 1] == ac[ac.len() - 2]) {
        cands.push((ac[..ac.len() - 1].iter().collect(), ac[ac.len() - 1..].iter().chain(&bc).collect()));
    }
    let mut best: Option<(String, String, u32)> = None;
    for (x, y) in cands {
        let (Some(ex), Some(ey)) = (lex.lookup(&x), lex.lookup(&y)) else { continue };
        // deux mots courants, que l'on rencontre souvent l'un après l'autre
        if ex.weight() < 3.0 || ey.weight() < 3.0 || y.chars().count() < 2 {
            continue;
        }
        let Some((n, assoc)) = lex.ngrams().pair_words(&x, &y) else { continue };
        if n < 5 || assoc < 0.0 {
            continue;
        }
        if best.as_ref().is_some_and(|(_, _, m)| *m >= n) {
            continue;
        }
        best = Some((x, y, n));
    }
    best.map(|(x, y, _)| (x, y))
}

/// Un mot anglais (de la liste, pas un mot français) : Grammalecte non plus ne doit pas y toucher, ni aux mots
/// collés à lui (« le game est cool » : pas « la game »).
fn english_only(lex: &Lexicon, w: &str) -> bool {
    let w = w.to_lowercase();
    any_english(lex, &w) && lex.lookup(&w).is_none() && lex.same_letters(&w).is_empty()
}

/// La nature d'un mot voisin (voir `Cls`) : de quoi écarter un candidat qui ne peut pas s'y trouver.
fn classify(lex: &Lexicon, w: &str) -> Cls {
    match w {
        "un" | "une" | "des" | "ce" | "cet" | "cette" | "ces" | "mon" | "ma" | "mes" | "ton" | "ta" | "tes" | "son" | "sa"
        | "ses" | "notre" | "votre" | "nos" | "vos" | "quelques" | "plusieurs" | "chaque" => Cls::Det,
        "me" | "te" | "se" | "ne" | "y" | "en" | "m'" | "t'" | "s'" | "n'" => Cls::Clitic,
        "de" | "d'" | "à" | "dans" | "par" | "pour" | "sur" | "sous" | "avec" | "sans" | "chez" | "vers" | "entre"
        | "contre" | "depuis" | "pendant" | "selon" => Cls::Prep,
        _ => match lex.lookup(w) {
            // un nom d'abord (« classe » est aussi un verbe, mais d'abord un nom)
            Some(e) if e.top_tag() == "NOM" && !["PRO", "PRE", "CON", "ART", "ONO"].iter().any(|t| e.has_tag(t)) => {
                Cls::NounOnly
            }
            Some(e)
                if matches!(e.top_tag(), "VER" | "AUX")
                    && e.is_finite()
                    && !e.is_infinitive()
                    && !e.is_participle()
                    && !e.has_tag("NOM")
                    && !e.has_tag("ADJ") =>
            {
                Cls::Verb
            }
            _ => Cls::Any,
        },
    }
}

/// « jai » -> « j'ai », « dorthograph » -> « d'orthographe » : l'apostrophe oubliée devant une voyelle.
fn missing_apostrophe(lex: &Lexicon, word: &str) -> Option<String> {
    // « quil » -> « qu'il », « quon » -> « qu'on »
    if let Some(rest) = word.strip_prefix("qu") {
        if starts_with_vowel(rest) && rest.chars().count() >= 2 {
            // « quil » -> qu'il ; mais « quan » n'est pas « qu'an » : un nom ne suit jamais « qu' »
            if let Some(e) = lex.lookup(rest).filter(|e| e.weight() >= 3.0 && !(e.has_tag("NOM") && !e.has_tag("PRO"))) {
                return Some(format!("qu'{}", e.word));
            }
        }
    }
    let first = word.chars().next()?;
    if !matches!(first, 'd' | 'l' | 'j' | 'm' | 'n' | 's' | 't' | 'c') {
        return None;
    }
    let rest: String = word.chars().skip(1).collect();
    if !rest.starts_with(['a', 'e', 'é', 'è', 'ê', 'i', 'o', 'u', 'h', 'y', 'â', 'î', 'ô', 'û']) {
        return None;
    }
    let found = if let Some(e) = lex.lookup(&rest).filter(|e| e.weight() >= 4.0 && rest.chars().count() >= 2) {
        // « jai », « lami » : le reste doit être un vrai mot courant (pas un simple morceau : « tois » n'est pas « t'ois »)
        // (« das » : dans ; « d'as » n'a pas de sens : le mot entier, s'il n'est pas un petit mot, passe d'abord)
        // (« jaime » reste « j'aime » : devant j', m', t', s', n', c', l'apostrophe est presque toujours la bonne lecture)
        if matches!(first, 'd' | 'l')
            && lex.confident(word, &Hint::default()).and_then(|w| lex.lookup(&w).map(|x| x.weight())).is_some_and(|w| w > e.weight() + 0.5)
        {
            return None;
        }
        // « d' » et « l' » : un nom, un adjectif ou un infinitif suit, pas un verbe conjugué (« d'as », « l'ont »)
        if matches!(first, 'd' | 'l') && !e.verbs.is_empty() && e.is_finite() && !e.is_infinitive() && !e.is_participle() {
            return None;
        }
        e.word.clone()
    } else if first == 'j'
        && lex.restore_accents(&rest, &Hint::default()).is_some_and(|(w, _)| lex.lookup(&w).is_some_and(|x| x.has_person(1)))
    {
        // « jetais » : j'étais (le reste, une fois ses accents rétablis, est un verbe à la 1re personne)
        lex.restore_accents(&rest, &Hint::default())?.0
    } else if lex.confident(word, &Hint::default()).is_some() {
        // le mot entier se corrige plus simplement (« depis » : depuis, pas « d'épis »)
        return None;
    } else if !lex.same_letters(&rest).is_empty() {
        // « lecole » : le reste n'a que ses accents à rétablir
        lex.restore_accents(&rest, &Hint::default())
            .filter(|(w, sure)| *sure && lex.lookup(w).is_some_and(|e| e.weight() >= 3.0))?
            .0
    } else if rest.chars().count() >= 7 {
        // « dorthograph » : un long mot mal écrit, qui se prononce comme le mot trouvé
        lex.confident(&rest, &Hint::default()).filter(|w| same_sound(&rest, w))?
    } else {
        return None;
    };
    // « j' », « m' », « t' », « s' », « n' », « c' » : seulement devant un verbe ou un pronom ; « l' », « d' » : partout
    if matches!(first, 'j' | 'm' | 't' | 's' | 'n' | 'c')
        && !matches!(found.as_str(), "en" | "y")
        && !lex.lookup(&found).is_some_and(|e| !e.verbs.is_empty() || e.top_tag() == "PRO")
    {
        return None;
    }
    // « j' » va avec la 1re personne (j'ai), « c' » avec la 3e (c'est), « s' » avec la 3e ou « il(s) »
    // (s'est, s'il) : « on sai » n'est pas « on s'ai »
    let person = |p: &[u8]| lex.lookup(&found).is_some_and(|e| p.iter().any(|p| e.has_person(*p)));
    let fits = match first {
        'j' => person(&[1]),
        'c' => person(&[3, 6]),
        's' => matches!(found.as_str(), "il" | "ils") || person(&[3, 6]),
        _ => true,
    };
    if !fits {
        return None;
    }
    Some(format!("{first}'{found}"))
}

/// Verbes suivis de la préposition « à » (« il est allé à l'école »).
const TO_VERBS: &[&str] = &[
    "aller", "venir", "arriver", "rentrer", "retourner", "passer", "penser", "jouer", "parler", "habiter", "rester",
    "répondre", "donner", "dire", "demander", "téléphoner", "ressembler", "tenir", "servir", "participer", "assister",
    "croire", "réfléchir", "renoncer", "appartenir", "obéir", "plaire", "manquer", "revenir", "monter", "descendre",
];
/// Verbes qui appellent « où » (« je vois où ça pèche », « dis-moi où il habite »).
const WHERE_VERBS: &[&str] = &[
    "voir", "savoir", "demander", "dire", "comprendre", "trouver", "chercher", "connaître", "regarder", "habiter",
    "aller", "venir", "mettre", "ranger", "poser", "vivre", "être", "retrouver", "deviner", "chercher", "indiquer",
    "montrer", "rester", "travailler",
];
/// Noms de lieu ou de temps suivis de « où » (« l'endroit où », « le jour où »).
const WHERE_NOUNS: &[&str] = &[
    "endroit", "jour", "moment", "lieu", "ville", "pays", "maison", "place", "côté", "là", "partout", "ailleurs",
    "part", "année", "soir", "matin", "époque", "école", "village", "quartier", "salle", "rue",
];
const SUBJECTS_AFTER_WHERE: &[&str] = &[
    "je", "j'", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "ça", "ce", "c'", "le", "la", "les", "l'",
    "un", "une", "mon", "ma", "mes", "ton", "ta", "tes", "son", "sa", "ses", "notre", "votre", "leur", "ce", "cette",
];

/// « ou » est en fait « où » : suivi d'être / aller (« ou est mon sac »), ou placé après un verbe
/// ou un nom de lieu et avant un sujet (« je vois ou ça pèche », « l'endroit ou il habite »).
fn ou_is_where(lex: &Lexicon, toks: &[Token], i: usize) -> bool {
    let next = toks.get(i + 1).filter(|n| n.sent == toks[i].sent).map(|n| n.lower.as_str());
    if next.is_some_and(|n| {
        matches!(n, "est" | "sont" | "était" | "étaient" | "va" | "vont" | "allez" | "es" | "êtes" | "étais" | "vas")
    }) {
        return true;
    }
    if !next.is_some_and(|n| SUBJECTS_AFTER_WHERE.contains(&n)) {
        return false;
    }
    // le mot d'avant, en sautant « pas », « plus », « bien »…
    let mut j = i;
    while j > 0 {
        j -= 1;
        let p = &toks[j];
        if p.sent != toks[i].sent {
            return false;
        }
        if ADVERBS.contains(&p.lower.as_str()) {
            continue;
        }
        if WHERE_NOUNS.contains(&p.lower.as_str()) {
            return true;
        }
        return lex.lookup(&p.lower).is_some_and(|e| {
            e.verbs.iter().any(|(l, _)| WHERE_VERBS.contains(&lex.lemma_name(*l)))
        });
    }
    false
}

/// Après « ces » / « ses », ces mots montrent qu'il fallait « c'est » (« ces un chat », « ses pour toi »).
const C_EST_NEXT: &[&str] = &[
    "un", "une", "le", "la", "les", "l'", "des", "du", "mon", "ma", "ton", "ta", "son", "sa", "notre", "votre", "leur",
    "à", "au", "aux", "pour", "quoi", "qui", "moi", "toi", "lui", "eux", "ça", "comme", "vrai", "faux", "bien", "dur",
];
/// Après « mes », ces mots montrent qu'il fallait « mais » (« mes il est parti »).
const MAIS_NEXT: &[&str] = &[
    "je", "j'", "tu", "il", "elle", "on", "ils", "elles", "ça", "c'", "ce", "non", "oui", "pourquoi", "quand", "si",
];
/// Devant « foi », ces mots montrent qu'il fallait « fois » (« une fois », « chaque fois »).
const FOIS_BEFORE: &[&str] = &[
    "une", "chaque", "cette", "quelle", "première", "dernière", "deuxième", "troisième", "autre", "plusieurs", "des",
    "les", "deux", "trois", "quatre", "cinq", "dix", "cent", "mille", "quelques", "combien", "prochaine", "seule",
    "certaines", "toutes", "nombreuses",
];
/// Noms en -s qui ne sont pas des pluriels (« une fois », pas « une foi »).
/// Adjectifs qui se placent devant le nom (« un bon conseil », « un gros travail »).
const PRENOMINAL: &[&str] = &[
    "bon", "bonne", "bons", "bonnes", "gros", "grosse", "grosses", "petit", "petite", "petits", "petites", "grand", "grande",
    "grands", "grandes", "beau", "bel", "belle", "beaux", "belles", "nouveau", "nouvel", "nouvelle", "nouveaux", "nouvelles",
    "vieux", "vieil", "vieille", "vieilles", "jeune", "jeunes", "mauvais", "mauvaise", "mauvaises", "joli", "jolie", "jolis",
    "jolies", "long", "longue", "longs", "longues", "vrai", "vraie", "vrais", "vraies", "premier", "première", "premiers",
    "premières", "dernier", "dernière", "derniers", "dernières", "meilleur", "meilleure", "meilleurs", "meilleures", "autre",
    "autres", "même", "mêmes", "seul", "seule", "seuls", "seules", "énorme", "énormes", "super", "vrai", "sacré", "sacrée",
];

/// « beaucoup de … », « plein de … », « trop de … »
const QUANTITY: &[&str] = &["beaucoup", "plein", "trop", "assez", "tellement", "autant", "combien", "énormément"];
/// Noms qui ne se comptent pas : « beaucoup de courage », « trop de monde », « plein de chance ».
const MASS: &[&str] = &[
    "courage", "chance", "monde", "temps", "argent", "patience", "bruit", "travail", "boulot", "mal", "peine", "place",
    "eau", "lait", "pain", "sucre", "sel", "vent", "soleil", "pluie", "neige", "plaisir", "succès", "talent", "respect",
    "sport", "musique", "faim", "soif", "peur", "sommeil", "attention", "force", "énergie", "haine", "amour", "bonheur",
    "tristesse", "joie", "aide", "importance", "intérêt", "humour", "goût", "retard", "avance", "monde", "fun", "stress",
    "chocolat", "café", "thé", "riz", "viande", "fromage", "beurre", "jus", "sang", "air", "espace", "lumière", "chaleur",
    "froid", "fatigue", "confiance", "envie", "honte", "colère", "calme", "silence", "sens", "succès", "chemin", "vocabulaire",
    "matériel", "monde", "pognon", "talent", "soutien", "potentiel", "contenu", "trafic", "public", "pratique",
    "cacao", "expérience", "imagination", "volonté", "chose",
];
const INVARIABLE: &[&str] = &["fois", "gens", "mœurs", "alentours", "environs"];

/// Mots collés que l'on écrit en plusieurs morceaux.
fn fused(w: &str) -> Option<&'static str> {
    Some(match w {
        "parceque" | "parcque" | "parsque" | "parske" | "parcke" => "parce que",
        "sava" | "çava" | "cava" => "ça va",
        "ilya" | "ilia" => "il y a",
        "ilyavait" | "iliavait" => "il y avait",
        "ilfaut" => "il faut",
        "biensur" | "biensûr" => "bien sûr",
        "tanpis" | "tempis" | "tantpis" => "tant pis",
        "peutetre" | "peutêtre" | "peutètre" | "peutettre" => "peut-être",
        "toutafait" | "toutàfait" => "tout à fait",
        "toutalheure" => "tout à l'heure",
        "toutdesuite" | "tousuite" | "toutsuite" | "toudsuite" => "tout de suite",
        "parcontre" => "par contre",
        "apeupres" | "apeuprès" => "à peu près",
        "quandmeme" | "quandmême" | "kanmeme" | "kanmême" => "quand même",
        "dutout" => "du tout",
        "enfaite" => "en fait",
        "atoutalheure" => "à tout à l'heure",
        "aujourdui" | "aujourdhui" | "ojourdui" | "ojourdhui" => "aujourd'hui",
        "quelquun" | "quelqun" | "kelkun" => "quelqu'un",
        "nimporte" => "n'importe",
        "cestadire" => "c'est-à-dire",
        _ => return None,
    })
}

/// Petits mots souvent collés au suivant (« lesenfants », « unami »).
const SPLIT_HEADS: &[&str] = &[
    "il", "je", "tu", "on", "ça", "de", "la", "le", "les", "un", "une", "en", "et", "au", "aux", "ne", "pas", "plus",
    "tout", "très", "trop", "pour", "par", "mon", "ma", "mes", "ton", "ta", "tes", "son", "sa", "ses", "des", "du",
    "dans", "sur", "avec", "sans", "chez", "bien", "mais", "que", "qui", "ce", "cette", "nos", "vos", "leur", "leurs",
];

/// « lesenfants » -> « les enfants » : un petit mot + un mot courant, et un seul découpage possible.
fn split_words(lex: &Lexicon, w: &str) -> Option<String> {
    if w.chars().count() < 5 {
        return None;
    }
    let mut found: Option<String> = None;
    for head in SPLIT_HEADS {
        let Some(rest) = w.strip_prefix(head) else { continue };
        if rest.chars().count() < 3 {
            continue;
        }
        // au moins ~20 fois par million de mots : pas un mot rare qui tomberait par hasard
        let Some(e) = lex.lookup(rest).filter(|e| e.weight() >= 3.0) else { continue };
        // « de eux » s'écrit « d'eux » : ce n'est pas une espace oubliée
        if matches!(*head, "de" | "que" | "ce" | "se" | "me" | "te" | "ne" | "le" | "la" | "si" | "je") && starts_with_vowel(&e.word) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(format!("{head} {}", e.word));
    }
    if found.is_some() {
        return found;
    }
    // deux mots courants qui vont très souvent ensemble (« quelquechose », « entrain », « pluto ») : un seul découpage
    let chars: Vec<char> = w.chars().collect();
    let mut best: Option<(String, u32)> = None;
    for k in 2..chars.len().saturating_sub(1) {
        let (a, b): (String, String) = (chars[..k].iter().collect(), chars[k..].iter().collect());
        let (Some(ea), Some(eb)) = (lex.lookup(&a), lex.lookup(&b)) else { continue };
        if ea.weight() < 3.5 || eb.weight() < 3.5 {
            continue;
        }
        let Some((n, assoc)) = lex.ngrams().pair_words(&a, &b) else { continue };
        if n >= 30 && assoc >= 2.5 {
            if best.is_some() {
                return None;
            }
            best = Some((format!("{a} {b}"), n));
        }
    }
    best.map(|(s, _)| s)
}

/// La proposition a déjà un verbe conjugué avec son sujet avant le mot `i` (« il mange des pâtes | a »).
fn clause_has_verb(lex: &Lexicon, toks: &[Token], i: usize) -> bool {
    (clause_start(toks, i)..i).any(|j| {
        lex.lookup(&toks[j].lower).is_some_and(|e| e.is_finite() && matches!(e.top_tag(), "VER" | "AUX"))
            && (subject_before(toks, j).is_some() || noun_subject(lex, toks, j).is_some())
    })
}

/// « les enfants qui jouent », « c'est moi qui ai » : le sujet de « qui » est le mot d'avant.
fn qui_subject(lex: &Lexicon, toks: &[Token], i: usize) -> Option<(u8, usize)> {
    let j = prev_index(toks, i, CLITICS)?;
    if toks[j].lower != "qui" {
        return None;
    }
    let a = j.checked_sub(1)?;
    // « dis-moi qui sont tes amis » : « moi » complément de « dis », pas le sujet de « qui »
    if toks[a].clause != toks[j].clause || toks[a].hyph {
        return None;
    }
    let p = match toks[a].lower.as_str() {
        "moi" => 1,
        "toi" => 2,
        "lui" | "elle" => 3,
        "nous" => 4,
        "vous" => 5,
        "eux" | "elles" => 6,
        w => {
            let n = lex.lookup(w).filter(|n| n.top_tag() == "NOM")?;
            let (dm, _) = det_number(toks, a, lex)?;
            if dm & SING == 0 && n.gn & PLUR != 0 {
                6
            } else if dm & PLUR == 0 && n.gn & SING != 0 {
                3
            } else {
                return None;
            }
        }
    };
    Some((p, a))
}

/// « les enfants », « moi » : le groupe sujet, pour l'explication.
fn group_label(lex: &Lexicon, toks: &[Token], k: usize) -> String {
    match det_number(toks, k, lex) {
        Some((_, d)) if lex.lookup(&toks[k].lower).is_some_and(|e| e.top_tag() == "NOM") => {
            toks[subject_start(lex, toks, d)..=k].iter().map(|t| t.lower.as_str()).collect::<Vec<_>>().join(" ")
        }
        _ => toks[k].lower.clone(),
    }
}

/// « masculin pluriel », « féminin singulier »…
fn gn_name(need: u8) -> &'static str {
    let fem = need & (MS | MP) == 0;
    let masc = need & (FS | FP) == 0;
    match (fem, masc, need & SING == 0, need & PLUR == 0) {
        (true, _, true, _) => "féminin pluriel",
        (true, _, _, true) => "féminin singulier",
        (true, _, _, _) => "féminin",
        (_, true, true, _) => "masculin pluriel",
        (_, true, _, true) => "masculin singulier",
        (_, _, true, _) => "pluriel",
        _ => "singulier",
    }
}

/// Le déterminant `i` n'a pas le genre du nom qui suit : le bon déterminant, le nom, nom féminin ?
fn det_for_noun(lex: &Lexicon, toks: &[Token], i: usize) -> Option<(&'static str, String, bool)> {
    let det = toks[i].lower.as_str();
    if !matches!(det, "le" | "la" | "un" | "une" | "mon" | "ton" | "son" | "ma" | "ta" | "sa" | "ce" | "cet" | "cette") {
        return None;
    }
    // « il le porte », « je la vois » : ici « le », « la » sont des pronoms
    if matches!(det, "le" | "la") && subject_before(toks, i).is_some() {
        return None;
    }
    let first = toks.get(i + 1).filter(|n| n.clause == toks[i].clause)?;
    // c'est le mot juste après le déterminant qui décide de l'élision (« mon amie », « cet arbre »)
    let vowel = starts_with_vowel(&first.lower);
    let h = first.lower.starts_with('h');
    let mut k = i + 1;
    if lex.lookup(&first.lower).is_some_and(|e| e.top_tag() == "ADJ" && !e.has_tag("NOM")) {
        k += 1;
    }
    let n = toks.get(k).filter(|n| n.clause == toks[i].clause)?;
    if toks.get(k + 1).is_some_and(|x| x.hyph) {
        return None;
    }
    // « la game », « le live » : devant un mot anglais, on laisse le déterminant choisi par l'élève
    if crate::english::is_word(&n.lower) || crate::wordlist::english(&n.lower) && lex.lookup(&n.lower).is_some_and(|e| e.weight() < 3.0) {
        return None;
    }
    let noun = lex.lookup(&n.lower)?;
    // « de la revoir », « pour le voir » : devant un infinitif, « le », « la » sont des pronoms
    if noun.is_infinitive() && matches!(det, "le" | "la") {
        return None;
    }
    if noun.top_tag() != "NOM" || noun.gn & SING == 0 {
        return None;
    }
    let g = genders(noun.gn);
    let fem = g == FS | FP;
    let masc = g == MS | MP;
    if !fem && !masc {
        return None;
    }
    let target = match det {
        "le" if fem && !vowel && !h => "la",
        "la" if masc && !vowel && !h => "le",
        "un" if fem => "une",
        "une" if masc => "un",
        "mon" if fem && !vowel && !h => "ma",
        "ton" if fem && !vowel && !h => "ta",
        "son" if fem && !vowel && !h => "sa",
        "ma" if masc || vowel => "mon",
        "ta" if masc || vowel => "ton",
        "sa" if masc || vowel => "son",
        "ce" | "cet" if fem => "cette",
        "ce" if masc && vowel => "cet",
        "cet" if masc && !vowel && !h => "ce",
        "cette" if masc => {
            if vowel || h {
                "cet"
            } else {
                "ce"
            }
        }
        _ => return None,
    };
    Some((target, n.lower.clone(), fem))
}

/// L'adjectif `i` (avant ou après le nom) ne s'accorde pas avec son nom : (genre-nombre voulu, nom).
fn adj_agreement(lex: &Lexicon, toks: &[Token], i: usize, e: &Entry) -> Option<(u8, String)> {
    let is_adj = e.top_tag() == "ADJ" || (e.is_participle() && e.has_tag("ADJ"));
    if !is_adj || e.gn == 0 {
        return None;
    }
    let clause = toks[i].clause;
    let noun_at = |k: usize| {
        toks.get(k)
            .filter(|x| x.clause == clause)
            .and_then(|x| lex.lookup(&x.lower))
            .filter(|n| n.top_tag() == "NOM" && n.gn != 0)
    };
    let det_at = |k: usize| toks[k].clause == clause && det_gn(&toks[k].lower).is_some();
    let adj_at = |k: usize| toks[k].clause == clause && lex.lookup(&toks[k].lower).is_some_and(|x| x.top_tag() == "ADJ");
    // devant le nom : « une grande maison » ; après : « des chats noirs », « une petite robe verte »
    let (k, d) = if i >= 1 && det_at(i - 1) && noun_at(i + 1).is_some() {
        (i + 1, i - 1)
    } else if i >= 2 && noun_at(i - 1).is_some() && det_at(i - 2) {
        (i - 1, i - 2)
    } else if i >= 3 && noun_at(i - 1).is_some() && adj_at(i - 2) && det_at(i - 3) {
        (i - 1, i - 3)
    } else {
        return None;
    };
    let det = toks[d].lower.as_str();
    // « il les porte » : pronom, pas déterminant
    if matches!(det, "le" | "la" | "les" | "l'") && subject_before(toks, d).is_some() {
        return None;
    }
    let noun = noun_at(k)?;
    let dmask = det_gn(det)?;
    // déterminant et nom en désaccord (« une fois ») : on ne sait pas qui a raison
    if noun.gn & dmask == 0 {
        return None;
    }
    let g = match genders(noun.gn) {
        all if all == MS | MP | FS | FP => genders(dmask),
        g => g,
    };
    let num = if dmask & SING == 0 || noun.gn & SING == 0 {
        PLUR
    } else if dmask & PLUR == 0 || noun.gn & PLUR == 0 {
        SING
    } else {
        SING | PLUR
    };
    let need = g & num;
    if need == 0 || e.gn & need != 0 {
        return None;
    }
    Some((need, toks[k].lower.clone()))
}

/// « mangée » -> « mangé », « prises » -> « pris » : le participe au masculin singulier.
/// Le participe passé masculin singulier d'un verbe (« partir » -> parti, pas « partie »).
fn base_participle(lex: &Lexicon, lemma: u32) -> Option<String> {
    let p = lex.conj(lemma, Form { mode: PAR, tense: PAS, person: 0 })?;
    if lex.lookup(p).is_some_and(|x| x.gn == 0 || x.gn & MS != 0) {
        return Some(p.to_string());
    }
    masculine_participle(lex, p).or_else(|| Some(p.to_string()))
}

fn masculine_participle(lex: &Lexicon, w: &str) -> Option<String> {
    ["es", "e", "s"].iter().find_map(|suffix| {
        let m = w.strip_suffix(suffix)?;
        lex.lookup(m).filter(|e| e.is_participle() && e.gn & MS != 0).map(|e| e.word.clone())
    })
}

/// Vérifie les mots terminés de la phrase (pas le mot en cours de frappe).
/// Toutes les corrections de la phrase : celles des mots (règles de Scriba), puis la grammaire de Grammalecte
/// quand il est disponible (accords, conjugaisons, confusions), qui remplace les règles de grammaire de Scriba
/// là où les deux se prononcent.
pub fn check(lex: &Lexicon, chars: &[char]) -> Vec<Correction> {
    let mut out = check_rules(lex, chars);
    let text: String = chars.iter().collect();
    let Some(errs) = crate::grammalecte::errors(&text) else { return out };
    let done = |end: usize| end < chars.len() && !chars[end].is_alphabetic();
    // après ce mot, rien que des déterminants et adjectifs : le nom n'est pas encore tapé (« une grand| »)
    let noun_not_typed = |end: usize| {
        let rest: String = chars[end..].iter().collect();
        rest.split(|c: char| !c.is_alphabetic() && c != '\'').filter(|w| !w.is_empty()).all(|w| {
            let w = w.to_lowercase();
            DETS.contains(&w.as_str()) || lex.lookup(&w).is_some_and(|x| x.top_tag() == "ADJ")
        })
    };
    let waits_for_noun = |w: &str| DETS.contains(&w) || lex.lookup(w).is_some_and(|x| x.top_tag() == "ADJ");
    const DETS: &[&str] = &["le", "la", "les", "l'", "un", "une", "des", "du", "mon", "ma", "mes", "ton", "ta", "tes", "son", "sa", "ses", "ce", "cet", "cette", "ces", "notre", "votre", "nos", "vos", "leur", "leurs"];
    // « je les ai vu », « la lettre que j'ai écrit » : le complément placé avant le verbe est sûr (les, la, l', que) ;
    // « nous a raconté », « me l'a dit »… peuvent attendre la suite (« une histoire » : pas d'accord)
    let cod_before = |pos: usize| {
        let words: Vec<String> = chars[..pos]
            .iter()
            .collect::<String>()
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
            .rev()
            .take(2)
            .map(|w| w.to_lowercase())
            .collect();
        words.get(1).is_some_and(|w| matches!(w.as_str(), "les" | "la" | "l" | "que" | "qu"))
    };
    let mut found: Vec<Correction> = Vec::new();
    for e in errs {
        // les types qui relèvent de la grammaire ; la typographie et le style ne sont pas pour un élève
        let auto_kind = matches!(e.kind.as_str(), "gn" | "conj" | "ppas" | "infi" | "conf");
        if !auto_kind && !matches!(e.kind.as_str(), "loc" | "imp" | "inte" | "vmode" | "eleu") {
            continue;
        }
        if e.end > chars.len() || e.start >= e.end || e.sugg.is_empty() {
            continue;
        }
        let original: String = chars[e.start..e.end].iter().collect();
        let lower = original.to_lowercase();
        // un mot anglais, ou un mot voisin d'un mot anglais : on laisse
        let word_before: String = chars[..e.start].iter().rev().skip_while(|c| !c.is_alphabetic()).take_while(|c| c.is_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
        let word_after: String = chars[e.end..].iter().skip_while(|c| !c.is_alphabetic()).take_while(|c| c.is_alphabetic()).collect();
        if original.split(|c: char| !c.is_alphabetic()).any(|w| english_only(lex, w)) || english_only(lex, &word_before) || english_only(lex, &word_after) {
            continue;
        }
        // « ils mange » : Grammalecte propose aussi « il mange » ; on corrige le verbe, jamais le sujet
        if matches!(lower.as_str(), "je" | "tu" | "il" | "elle" | "on" | "nous" | "vous" | "ils" | "elles") {
            continue;
        }
        // les règles de Scriba, réglées sur des fautes d'élèves, passent d'abord ; Grammalecte complète.
        // Un mot voisin d'une correction de Scriba est le même désaccord vu de l'autre côté (« une chien » : Scriba
        // met « un », Grammalecte voudrait « chienne ») : on n'y touche pas non plus.
        if out.iter().any(|c| c.start <= e.end + 1 && e.start <= c.end + 1) {
            continue;
        }
        let sugg = e.sugg[0].replace('’', "'");
        // « d'ici à chez vous » : « a » (le verbe avoir) demande un sujet juste avant
        if lower == "à" && sugg == "a" {
            let before: String = chars[..e.start].iter().rev().skip_while(|c| !c.is_alphabetic()).take_while(|c| c.is_alphabetic()).collect();
            let before: String = before.chars().rev().collect::<String>().to_lowercase();
            let subject_like = matches!(before.as_str(), "il" | "elle" | "on" | "qui" | "ça" | "cela" | "tout" | "personne" | "rien")
                || lex.lookup(&before).is_some_and(|b| b.top_tag() == "NOM");
            if !subject_like {
                continue;
            }
        }
        // un accord change la fin du mot, jamais le mot lui-même (« le maison » : pas « méson »)
        if e.kind == "gn" && !DETS.contains(&lower.as_str()) {
            let stem = |w: &str| crate::lexicon::fold(w).chars().take(3).collect::<String>();
            if stem(&lower) != stem(&sugg) {
                continue;
            }
        }
        let replacement = match_case(&original, &sugg);
        if replacement == original || custom::ignored(&original, &replacement) {
            continue;
        }
        let kind = if matches!(e.kind.as_str(), "conf" | "loc") { "homophone" } else { "accord" };
        found.push(Correction {
            start: e.start,
            end: e.end,
            original,
            replacement,
            reason: e.msg.replace('“', "« ").replace('”', " »").trim().to_string(),
            kind,
            // une seule proposition, et le mot est terminé : assez sûr pour être appliqué tout seul.
            // Un déterminant ou un adjectif en fin de phrase attend son nom (« une grand… » -> « une grande maison »).
            auto: auto_kind && e.sugg.len() == 1 && done(e.end) && !(waits_for_noun(&lower) && noun_not_typed(e.end))
                // une confusion (a / à, et / est) se tranche avec le mot suivant : on l'attend ; un participe aussi
                // (« ma mère nous a raconté | une histoire » : le complément vient après, pas d'accord)
                && !((e.kind == "conf" || (e.kind == "ppas" && !cod_before(e.start)))
                    && !chars[e.end..].iter().any(|c| c.is_alphabetic())),
        });
    }
    // deux mots voisins signalés pour le même désaccord sont deux façons de le corriger, pas deux fautes :
    // « le maison » -> on change le déterminant ; « a manger » -> on change le verbe, pas « a » en « à »
    found.sort_by_key(|c| c.start);
    let mut drop = vec![false; found.len()];
    for a in 0..found.len() {
        if drop[a] {
            continue;
        }
        for b in a + 1..found.len() {
            if drop[b] {
                continue;
            }
            let (x, y) = (&found[a], &found[b]);
            if y.start.saturating_sub(x.end) > 1 {
                continue;
            }
            if x.end > y.start {
                drop[b] = true;
                continue;
            }
            let short = |c: &Correction| c.original.chars().count() <= 3;
            if DETS.contains(&x.original.to_lowercase().as_str()) && x.kind == "accord" {
                drop[b] = true;
            } else if short(x) && !short(y) {
                drop[a] = true;
                break;
            } else if short(y) && !short(x) {
                drop[b] = true;
            }
        }
    }
    out.extend(found.into_iter().zip(drop).filter(|(_, d)| !d).map(|(c, _)| c));
    out.sort_by_key(|c| c.start);
    out
}

fn check_rules(lex: &Lexicon, chars: &[char]) -> Vec<Correction> {
    let mut toks = tokenize(lex, chars);
    let mut out: Vec<Correction> = Vec::new();
    let mut pre: Vec<Correction> = Vec::new();
    let done = |t: &Token| t.end < chars.len() && !chars[t.end].is_alphabetic();

    // 0. accents manquants : rétablis d'abord, de gauche à droite, pour que les mots suivants
    //    soient lus avec le bon contexte (« ca peche » -> « ça pèche », donc un verbe après « ça »)
    for i in 0..toks.len() {
        let lower = toks[i].lower.clone();
        if lex.lookup(&lower).is_none() && is_english(lex, &toks, i) {
            continue;
        }
        // « the » : thé ou l'article anglais ? tant que le mot suivant n'est pas tapé, on ne tranche pas
        let just_typed = chars.get(toks[i].end) == Some(&' ') && toks[i].end + 1 == chars.len();
        if just_typed && lex.lookup(&lower).is_none() && crate::english::is_word(&lower) {
            continue;
        }
        // le sens de la phrase tranche entre « pêche », « pèche », « péché » (ou « tache » / « tâche »…)
        if let Some(word) = cue_choice(lex, &toks, i) {
            if word != lower {
                let t = &toks[i];
                let replacement = match_case(&t.text, word);
                if done(t) && !custom::ignored(&t.text, &replacement) {
                    pre.push(Correction {
                        start: t.start,
                        end: t.end,
                        original: t.text.clone(),
                        replacement,
                        reason: format!("D'après le sens de la phrase : « {word} »."),
                        kind: "orthographe",
                        auto: true,
                    });
                }
                toks[i].lower = word.to_string();
                continue;
            }
        }
        if lex.lookup(&lower).is_some() || lower.ends_with('\'') || lower.chars().count() < 2 || custom::knows(&lower) {
            continue;
        }
        let capital = toks[i].text.chars().next().is_some_and(|c| c.is_uppercase());
        let first = i == 0 || toks[i - 1].sent != toks[i].sent;
        if capital && !first {
            continue;
        }
        let Some((word, true)) = lex.restore_accents(&lower, &hint(lex, &toks, i)) else { continue };
        let t = &toks[i];
        let replacement = match_case(&t.text, &word);
        if done(t) && !custom::ignored(&t.text, &replacement) {
            pre.push(Correction {
                start: t.start,
                end: t.end,
                original: t.text.clone(),
                replacement,
                reason: format!("Attention aux accents : « {word} »."),
                kind: "orthographe",
                auto: true,
            });
        }
        toks[i].lower = word.to_lowercase();
    }

    // 0 bis. l'espace tapée une lettre trop tôt ou trop tard (« le smots » : les mots, « l etruc » : le truc)
    let mut moved: Vec<usize> = Vec::new();
    for i in 1..toks.len() {
        let (a, b) = (&toks[i - 1], &toks[i]);
        if a.sent != b.sent || b.start != a.end + 1 || chars[a.end] != ' ' || !done(b) || moved.contains(&(i - 1)) {
            continue;
        }
        if let Some((x, y)) = moved_space(lex, &a.lower, &b.lower) {
            let replacement = match_case(&a.text, &format!("{x} {y}"));
            let original: String = chars[a.start..b.end].iter().collect();
            if !custom::ignored(&original, &replacement) {
                out.push(Correction {
                    start: a.start,
                    end: b.end,
                    original,
                    replacement,
                    reason: format!("L'espace n'est pas à sa place : « {x} {y} »."),
                    kind: "orthographe",
                    auto: true,
                });
                moved.extend([i - 1, i]);
            }
        }
    }

    for i in 0..toks.len() {
        if moved.contains(&i) {
            continue;
        }
        // un mot déjà corrigé est relu avec sa correction (« le chat à mangé » : « a », puis « mangé » reste)
        if let Some(c) = out.last() {
            if let Some(k) = toks[..i].iter().rposition(|x| x.start == c.start) {
                toks[k].lower = c.replacement.to_lowercase();
            }
        }
        let t = toks[i].clone();
        let toks = &toks;
        if !done(&t) {
            continue;
        }
        let lower = t.lower.as_str();
        let next = toks.get(i + 1).filter(|n| n.sent == t.sent);
        let prev = if i > 0 && toks[i - 1].sent == t.sent { Some(toks[i - 1].lower.as_str()) } else { None };
        let first_of_sentence = i == 0 || toks[i - 1].sent != t.sent;
        // ce qui suit le mot : « il est la. » (fin de proposition) ou « la-bas »
        let after = chars.get(t.end).copied();
        // le mot vient d'être terminé par une espace et rien n'est encore tapé derrière : il lui manque son voisin
        // de droite, qui dit souvent seul quel mot est voulu (« cett montagne » : cette, pas ce). On attend ce
        // voisin pour corriger sans demander ; une ponctuation ou Entrée, elles, finissent la phrase tout de suite.
        let pending = after == Some(' ') && t.end + 1 == chars.len();
        // modèle de contexte : le mot d'avant (début de proposition = 0) et celui d'après s'il est terminé
        let ctx_prev = if i > 0 && toks[i - 1].clause == t.clause { lex.ngrams().id(&toks[i - 1].lower) } else { Some(0) };
        let ctx_next = next.filter(|n| n.clause == t.clause && done(n)).and_then(|n| lex.ngrams().id(&n.lower));
        let mut fix = |replacement: String, reason: String, kind: &'static str, auto: bool| {
            let replacement = match_case(&t.text, &replacement);
            if custom::ignored(&t.text, &replacement) || replacement == t.text {
                return;
            }
            // un vrai mot qui va très bien avec ses voisins, remplacé par un mot qui va mal avec eux : on n'y touche pas
            let single = !replacement.contains([' ', '\'']);
            if single && lex.ngrams().keeps(ctx_prev, &t.lower, &replacement.to_lowercase(), ctx_next) {
                return;
            }
            out.push(Correction { start: t.start, end: t.end, original: t.text.clone(), replacement, reason, kind, auto });
        };

        // 1. orthographe
        let Some(e) = lex.lookup(lower) else {
            if lower.ends_with('\'') || lower.chars().count() < 2 || custom::knows(lower) {
                continue;
            }
            // un mot anglais n'est pas une faute de français (et « the » : thé ou l'article anglais ? on attend le mot suivant)
            if is_english(lex, toks, i) || (pending && crate::english::is_word(lower)) {
                continue;
            }
            // un mot français juste mais rare (« relookâmes », « multipolaire ») : ce n'est pas une faute
            // (sauf tout près d'un mot courant : « envi » existe, mais c'est « envie » que l'élève veut)
            let rare = crate::wordlist::french_rare(lower) && !lex.near_common(lower);
            let capital = t.text.chars().next().is_some_and(|c| c.is_uppercase());
            if capital && !first_of_sentence {
                continue; // nom propre
            }
            let mut h = hint(lex, toks, i);
            // le mot d'après, s'il est terminé, départage aussi les candidats (« je suis contant de te voir »)
            h.next = next.filter(|n| done(n)).and_then(|n| lex.ngrams().id(&n.lower));
            // la nature des voisins écarte un candidat qui ne peut pas s'y trouver (« se montagne », « me vos livres »)
            h.prev_cls = prev.map_or(Cls::Any, |p| classify(lex, p));
            let done_next = next.filter(|n| done(n));
            h.next_cls = done_next.map_or(Cls::Any, |n| classify(lex, &n.lower));
            h.next_vowel = done_next.is_some_and(|n| starts_with_vowel(&n.lower));
            // « Paul a faim », « paul mange » : un mot inconnu en tête de proposition, sans déterminant et
            // suivi d'un verbe conjugué, est un prénom ; on ne le remplace pas par un nom commun (« pôle »)
            let name_like = clause_start(toks, i) == i
                && next.and_then(|n| lex.lookup(&n.lower)).is_some_and(|n| !n.verbs.is_empty() && n.is_finite());
            let common_noun = |w: &str| name_like && lex.lookup(w).is_some_and(|e| e.top_tag() == "NOM");
            if let Some(words) = fused(lower) {
                fix(words.into(), format!("Ce sont plusieurs mots : « {words} »."), "orthographe", true);
            } else if let Some((best, sure)) = lex.restore_accents(lower, &h).filter(|(b, sure)| *sure || lex.confident(lower, &h).is_none_or(|c| c == *b)) {
                fix(best.clone(), format!("Attention aux accents : « {best} »."), "orthographe", sure);
            } else if let Some(fixed) = missing_apostrophe(lex, lower) {
                fix(fixed.clone(), format!("Il manque une apostrophe : « {fixed} »."), "orthographe", true);
            } else if let Some(word) = liaison(lex, prev, lower).and_then(|w| {
                // « les zami », « un nami » : le son de liaison écrit en trop devant un vrai mot
                lex.lookup(w).map(|e| {
                    let plural = h.number.is_some_and(|n| n & SING == 0) && e.gn & PLUR == 0;
                    if plural { plural_of(lex, &e.word).unwrap_or_else(|| e.word.clone()) } else { e.word.clone() }
                })
            }) {
                fix(
                    word.clone(),
                    format!("On entend la liaison, mais on ne l'écrit pas : « {} {word} ».", prev.unwrap_or("")),
                    "orthographe",
                    true,
                );
            } else if rare {
                // rien à corriger tout seul ; tout au plus une proposition, si un mot très courant est à une lettre
                if let Some(w) = lex.confident(lower, &h).filter(|w| {
                    lex.lookup(w).is_some_and(|e| e.weight() >= 5.0) && crate::lexicon::edit_distance(fold(w).as_bytes(), fold(lower).as_bytes()) <= 1
                }) {
                    fix(w.clone(), format!("« {lower} » existe, mais c'est un mot rare. Tu voulais écrire « {w} » ?"), "orthographe", false);
                }
            } else if let Some(sure) = lex.confident(lower, &h).filter(|w| !common_noun(w)).filter(|w| !capital || lower.chars().count() >= 7 || same_sound(lower, w)) {
                // en tête de proposition, un nom commun remplacerait peut-être un prénom : on attend le mot
                // suivant pour le corriger tout seul (« mezon de campagne » oui, « paul a faim » non)
                // (seulement s'ils se prononcent pareil : « bonojur » est une faute de frappe, pas un prénom)
                // après « les », « des » : le pluriel du mot trouvé (« les exercise » -> exercices)
                let sure = if h.number.is_some_and(|n| n & SING == 0)
                    && lex.lookup(&sure).is_some_and(|x| x.top_tag() == "NOM" && x.gn & PLUR == 0)
                {
                    plural_of(lex, &sure).unwrap_or(sure)
                } else {
                    sure
                };
                let wait = clause_start(toks, i) == i
                    && next.is_none()
                    && lex.lookup(&sure).is_some_and(|e| e.top_tag() == "NOM")
                    && same_sound(lower, &sure);
                // un mot nettement plus court que ce qui a été tapé, à deux lettres ou plus de distance, est le plus
                // souvent un autre mot (« gentilless » n'est pas « gentille », « cassett » pas « casse ») : mesuré sur
                // 1 700 fautes, c'est là que se trouvent les corrections inventées. On propose, sans corriger seul.
                let (ft, fs) = (fold(lower), fold(&sure));
                let invented = fs.len() < ft.len() && crate::lexicon::edit_distance(ft.as_bytes(), fs.as_bytes()) >= 2;
                fix(sure.clone(), format!("Mot inconnu. Tu voulais écrire « {sure} » ?"), "orthographe", !wait && !pending && !invented);
            } else if let Some(w) = lex.short_typo(lower, &h).filter(|_| !capital) {
                // « avc », « dns », « ele » : un mot très courant, une lettre oubliée ; on attend toujours le voisin
                fix(w.clone(), format!("Une lettre oubliée ? « {w} »."), "orthographe", !pending && next.is_some());
            } else if name_like {
                // un prénom : rien à proposer
            } else if let Some(words) = split_words(lex, lower).filter(|_| !capital) {
                fix(words.clone(), format!("Il manque une espace : « {words} »."), "orthographe", true);
            } else if let Some(sure) = liaison(lex, prev, lower).and_then(|w| {
                lex.lookup(w)
                    .map(|e| {
                        // « les zami » : le pluriel que demande « les »
                        let plural = h.number.is_some_and(|n| n & SING == 0) && e.gn & PLUR == 0;
                        if plural { plural_of(lex, &e.word).unwrap_or_else(|| e.word.clone()) } else { e.word.clone() }
                    })
                    .or_else(|| lex.confident(w, &h))
            }) {
                fix(
                    sure.clone(),
                    format!("On entend la liaison, mais on ne l'écrit pas : « {} {sure} ».", prev.unwrap_or("")),
                    "orthographe",
                    true,
                );
            } else if let Some(s) = lex.suggest(lower, &h, 1).first() {
                // en début de phrase, un prénom (« Paul ») n'est pas une faute :
                // on ne corrige que si la proposition se prononce pareil
                let sure = !capital || same_sound(lower, &s.word);
                if s.word != lower && sure {
                    // proposition nettement devant les autres : appliquée sans demander
                    let clear = !capital && !pending && lex.guess(lower, &h).is_some_and(|g| g == s.word);
                    fix(s.word.clone(), format!("Mot inconnu. Tu voulais écrire « {} » ?", s.word), "orthographe", clear);
                }
            }
            continue;
        };

        // 2. homophones
        let subj = subject_before(toks, i);
        let noun_subj = noun_subject(lex, toks, i);
        let next_entry = next.and_then(|n| lex.lookup(&n.lower));
        let next_is_participle =
            next_entry.is_some_and(|n| matches!(n.top_tag(), "VER" | "AUX") && n.is_participle() && !n.is_infinitive());
        // le mot suivant en sautant les adverbes (« il et tres grand »)
        let next_word_entry = toks[i + 1..]
            .iter()
            .take_while(|n| n.sent == t.sent)
            .find(|n| !ADVERBS.contains(&n.lower.as_str()))
            // un déterminant (« mon », « ce ») est noté adjectif par Lexique : il ne compte pas
            .filter(|n| det_gn(&n.lower).is_none())
            .and_then(|n| lex.lookup(&n.lower));
        // « il c'est trompé » -> s'est ; « s'est mon livre » -> c'est. Un mot élidé (« c' », « s' ») n'est jamais
        // jugé seul : on le juge avec « est », qui le suit
        if matches!(lower, "est" | "était") && i >= 1 && toks[i - 1].end == t.start && matches!(toks[i - 1].lower.as_str(), "c'" | "s'") {
            let el = &toks[i - 1];
            let before = if i >= 2 && toks[i - 2].clause == t.clause { Some(toks[i - 2].lower.as_str()) } else { None };
            let want = if el.lower == "c'" && before.is_some_and(|p| matches!(p, "il" | "elle" | "on")) {
                Some(("s'", "Après « il », « elle », « on » : « s'est » (se tromper, se lever…)."))
            } else if el.lower == "s'"
                && clause_start(toks, i - 1) == i - 1
                && subject_before(toks, i - 1).is_none()
                && next.filter(|x| done(x)).is_some_and(|x| {
                    det_gn(&x.lower).is_some()
                        || lex.lookup(&x.lower).is_some_and(|w| !w.is_participle() && matches!(w.top_tag(), "NOM" | "ADJ" | "ADV" | "PRO"))
                })
            {
                // (« Paul s'est trompé » ne change pas : c'est un participe qui suit)
                Some(("c'", "« c'est » = cela est (« s'est » va avec un verbe : il s'est levé)."))
            } else {
                None
            };
            if let Some((w, why)) = want {
                let replacement = match_case(&el.text, w);
                if !custom::ignored(&el.text, &replacement) {
                    out.push(Correction {
                        start: el.start,
                        end: el.end,
                        original: el.text.clone(),
                        replacement,
                        reason: why.into(),
                        kind: "homophone",
                        auto: true,
                    });
                    continue;
                }
            }
        }
        match lower {
            "a" if subj.is_none()
                && next.is_some()
                && i > 0
                && toks[i - 1].sent == t.sent
                && lex.lookup(&toks[i - 1].lower).is_some_and(|p| {
                    p.verbs.iter().any(|(l, _)| TO_VERBS.contains(&lex.lemma_name(*l)))
                }) =>
            {
                fix("à".into(), "Après ce verbe, c'est la préposition « à » (on ne peut pas dire « avait »).".into(), "homophone", true);
                continue;
            }
            // « a demain », « a plus tard », « a toi de jouer » : en tête de phrase, sans sujet, c'est « à »
            "a" if (i == 0 || toks[i - 1].sent != t.sent)
                && next.is_some_and(|n| n.sent == t.sent && !n.hyph && !lex.lookup(&n.lower).is_some_and(|x| x.is_participle() && !x.has_tag("ADJ") && !x.has_tag("NOM"))) =>
            {
                fix("à".into(), "Sans sujet devant (on ne peut pas dire « avait »), c'est la préposition « à ».".into(), "homophone", true);
                continue;
            }
            // « j'ai pris mais affaires » : juste après un verbe, devant un nom au pluriel, c'est « mes »
            "mais" if prev.and_then(|p| lex.lookup(p)).is_some_and(|p| !p.verbs.is_empty() && matches!(p.top_tag(), "VER" | "AUX"))
                && next_entry.is_some_and(|n| n.top_tag() == "NOM" && n.gn != 0 && n.gn & SING == 0) =>
            {
                fix("mes".into(), "Devant un nom au pluriel : « mes » (les miens), pas « mais ».".into(), "homophone", true);
                continue;
            }
            "voila" => {
                fix("voilà".into(), "« voilà » s'écrit avec un accent grave.".into(), "orthographe", true);
                continue;
            }
            "sur" if {
                let before = if i > 0 && toks[i - 1].sent == t.sent { toks[i - 1].lower.as_str() } else { "" };
                let after = next.map(|n| n.lower.as_str());
                (before == "bien" && after.is_none_or(|n| SUBJECTS_AFTER_WHERE.contains(&n) || n == "que" || n == "qu'"))
                    || (matches!(before, "est" | "suis" | "es" | "sommes" | "êtes" | "sont" | "étais" | "était" | "pas")
                        && after.is_some_and(|n| matches!(n, "de" | "d'" | "que" | "qu'")))
            } =>
            {
                fix("sûr".into(), "« sûr » avec un accent circonflexe : on peut dire « certain ».".into(), "homophone", true);
                continue;
            }
            "ou" if ou_is_where(lex, toks, i) => {
                fix("où".into(), "« où » avec un accent : on peut dire « à quel endroit ».".into(), "homophone", true);
                continue;
            }
            "à" if subj.is_some_and(|(p, _)| p == 3) => {
                fix("a".into(), "« il a » : c'est le verbe avoir (on peut dire « il avait »), sans accent.".into(), "homophone", true);
                continue;
            }
            // « le chat à mangé » : devant un participe passé, c'est le verbe avoir
            "à" if next_is_participle && prev != Some("tout") => {
                fix("a".into(), "Devant « mangé », « fini »… c'est le verbe avoir (on peut dire « avait ») : « a ».".into(), "homophone", true);
                continue;
            }
            "a" if subj.is_none()
                && next_entry.is_some_and(|n| n.is_infinitive() && n.top_tag() == "VER")
                && i > 0
                && lex.lookup(&toks[i - 1].lower).is_some_and(|p| p.top_tag() == "VER" && p.is_finite()) =>
            {
                fix("à".into(), "On ne peut pas dire « avait » ici : c'est la préposition « à ».".into(), "homophone", true);
                continue;
            }
            // « il mange des pâtes a la sauce » : la proposition a déjà son verbe, ce « a » est « à »
            "a" if subj.is_none()
                && next.is_some()
                && !next_is_participle
                && noun_subj.is_none()
                && clause_has_verb(lex, toks, i) =>
            {
                fix("à".into(), "La phrase a déjà son verbe : ici, c'est la préposition « à » (on ne peut pas dire « avait »).".into(), "homophone", true);
                continue;
            }
            "et" if matches!(prev, Some("il" | "elle" | "on" | "c'" | "ce"))
                && next_word_entry.is_some_and(|n| n.top_tag() == "ADJ" || n.is_participle()) =>
            {
                fix("est".into(), "On peut dire « il était » : c'est le verbe être, « est ».".into(), "homophone", true);
                continue;
            }
            // « le ciel et bleu » : après un sujet, devant un adjectif seul
            "et" if noun_subj.is_some()
                && next_word_entry.is_some_and(|n| n.top_tag() == "ADJ")
                && !prev.and_then(|p| lex.lookup(p)).is_some_and(|p| p.top_tag() == "ADJ" || p.is_participle())
                && toks.get(i + 2).filter(|x| x.clause == t.clause).is_none_or(|x| {
                    !lex.lookup(&x.lower).is_some_and(|e| e.top_tag() == "NOM")
                }) =>
            {
                fix("est".into(), "On peut dire « était » : c'est le verbe être, « est ».".into(), "homophone", true);
                continue;
            }
            "son" if matches!(prev, Some("ils" | "elles")) || noun_subj.is_some_and(|(p, _)| p == 6) => {
                fix("sont".into(), "On peut dire « ils étaient » : c'est le verbe être, « sont ».".into(), "homophone", true);
                continue;
            }
            "on" if matches!(prev, Some("ils" | "elles"))
                || (noun_subj.is_some_and(|(p, _)| p == 6)
                    && (next_is_participle
                        || next_entry.is_some_and(|n| n.top_tag() == "VER" && n.is_infinitive() && n.lemma().is_some_and(|l| lex.lemma_name(l).ends_with("er")))
                        || next.is_some_and(|n| {
                            matches!(n.lower.as_str(), "faim" | "soif" | "peur" | "froid" | "chaud" | "raison" | "tort" | "besoin" | "envie" | "mal")
                        }))) =>
            {
                fix("ont".into(), "On peut dire « ils avaient » : c'est le verbe avoir, « ont ».".into(), "homophone", true);
                continue;
            }
            // « ont va au parc » : devant un verbe conjugué, c'est le pronom « on »
            "ont" if subj.is_none()
                && clause_start(toks, i) == i
                && next_entry.is_some_and(|n| matches!(n.top_tag(), "VER" | "AUX") && n.has_person(3) && !n.is_participle()) =>
            {
                fix("on".into(), "Devant un verbe, c'est le pronom « on » (on peut dire « il »).".into(), "homophone", true);
                continue;
            }
            // « il a mis sont manteau » : devant un nom, c'est le déterminant « son »
            "sont" if subj.is_none()
                && noun_subj.is_none()
                && !matches!(prev, Some("ce" | "c'" | "où" | "qui" | "que" | "qu'"))
                && next_entry.is_some_and(|n| n.top_tag() == "NOM" && n.verbs.is_empty() && n.gn & SING != 0 && n.gn & PLUR == 0) =>
            {
                fix("son".into(), "Devant un nom, c'est « son » (on peut dire « mon ») : son manteau.".into(), "homophone", true);
                continue;
            }
            // « mon chien et mon chat ce battent » : devant un verbe (autre qu'être, avoir…), c'est « se »
            "ce" if ((matches!(prev, Some("il" | "elle" | "on" | "ils" | "elles")) && !toks[i - 1].hyph)
                || next_entry.is_some_and(|n| {
                    matches!(n.top_tag(), "VER") && n.is_finite() && !n.is_participle()
                        && lemma_is(lex, n, &["être", "avoir", "pouvoir", "devoir", "falloir", "faire", "paraître", "sembler", "rester"]).is_none()
                        && !n.has_tag("NOM") && !n.has_tag("ADJ")
                }) && next.is_some_and(|n| !matches!(n.lower.as_str(), "qui" | "que" | "qu'" | "dont"))) =>
            {
                fix("se".into(), "Devant un verbe, on écrit « se » (se laver, se dire).".into(), "homophone", true);
                continue;
            }
            // « tout les jours » : devant un pluriel, « tous »
            "tout" if next.is_some_and(|n| matches!(n.lower.as_str(), "les" | "mes" | "tes" | "ses" | "ces" | "nos" | "vos" | "leurs")) => {
                fix("tous".into(), "Devant un pluriel : « tous » (tous les jours).".into(), "accord", true);
                continue;
            }
            // « la voiture de mon père et en panne » : « et » devant un complément, sans verbe dans la phrase
            "et" if next.is_some_and(|n| matches!(n.lower.as_str(), "en" | "dans" | "sur" | "chez" | "très" | "pas"))
                && !clause_has_verb(lex, toks, i)
                && clause_start(toks, i) == 0
                && i >= 2
                && next_word_entry.is_some_and(|n| n.top_tag() != "VER") =>
            {
                fix("est".into(), "On peut dire « était » : c'est le verbe être, « est ».".into(), "homophone", true);
                continue;
            }
            "c'" if matches!(prev, Some("il" | "elle" | "on")) => {
                fix("s'".into(), "« il s'est… » : c'est « se », le verbe est pronominal.".into(), "homophone", true);
                continue;
            }
            // « il ses levé » -> « il s'est levé »
            "ses" | "ces" | "sait" | "sais" if matches!(prev, Some("il" | "elle" | "on")) && next_is_participle => {
                fix("s'est".into(), "« il s'est levé » : c'est « se » + le verbe être.".into(), "homophone", true);
                continue;
            }
            // « tu tes trompé » -> « tu t'es trompé »
            "tes" if prev == Some("tu") => {
                fix("t'es".into(), "« tu t'es… » : c'est « te » + le verbe être.".into(), "homophone", true);
                continue;
            }
            // « ces un chat », « ses pour toi » -> « c'est »
            "ces" | "ses" if subj.is_none()
                && next.is_some_and(|n| {
                    C_EST_NEXT.contains(&n.lower.as_str()) || (n.lower == "pas" && clause_start(toks, i) == i)
                        // « ces beau » : un adjectif au singulier ne va pas avec « ces » (sauf « ses petit chats »)
                        || (next_entry.is_some_and(|x| x.top_tag() == "ADJ" && x.gn != 0 && x.gn & PLUR == 0)
                            && toks.get(i + 2).filter(|x| x.clause == t.clause).is_none_or(|x| {
                                !lex.lookup(&x.lower).is_some_and(|e| e.has_tag("NOM"))
                            }))
                }) =>
            {
                fix("c'est".into(), "On peut dire « cela est » : on écrit « c'est ».".into(), "homophone", true);
                continue;
            }
            // « mes il est parti » -> « mais »
            "mes" if next.is_some_and(|n| MAIS_NEXT.contains(&n.lower.as_str())) => {
                fix("mais".into(), "On peut dire « pourtant » : c'est « mais ».".into(), "homophone", true);
                continue;
            }
            // « il est la. » -> « là » ; « la-bas » -> « là-bas »
            "la" if (after == Some('-')
                && next.is_some_and(|n| matches!(n.lower.as_str(), "bas" | "haut" | "dessus" | "dessous" | "dedans")))
                || (matches!(after, Some('.' | '!' | '?' | ',' | ';' | ':' | '\n' | '\r'))
                    && prev.is_some_and(|p| {
                        matches!(p, "par" | "de" | "d'")
                            || lex.lookup(p).is_some_and(|e| e.is_finite() && lemma_is(lex, e, &["être"]).is_some())
                    })) =>
            {
                fix("là".into(), "« là » avec un accent : on peut dire « ici ».".into(), "homophone", true);
                continue;
            }
            "sa" if next_entry.is_some_and(|n| n.top_tag() == "VER" && n.is_finite())
                // « pourquoi tu dis sa. », « c'est quoi sa » + Entrée : rien après, ce n'est pas un déterminant
                || (next.is_none() && matches!(after, Some('.' | '!' | '?' | ',' | ';' | ':' | '\n' | '\r')))
                // « sa me plaît », « sa ne va pas », « sa y est »
                || next.is_some_and(|n| matches!(n.lower.as_str(), "me" | "m'" | "te" | "t'" | "ne" | "n'" | "y" | "en" | "lui" | "leur" | "nous" | "vous" | "se" | "s'" | "c'" | "ce" | "c'est" | "aussi" | "alors" | "quoi")) =>
            {
                fix("ça".into(), "On peut dire « cela » : on écrit « ça ».".into(), "homophone", true);
                continue;
            }
            // « ça maison » -> « sa maison »
            "ça" if next_entry.is_some_and(|n| {
                n.top_tag() == "NOM" && n.verbs.is_empty() && n.gn & FS != 0 && n.gn & (MS | MP | FP) == 0
            }) =>
            {
                fix("sa".into(), "Devant un nom, c'est « sa » (on peut dire « ma ») : sa maison.".into(), "homophone", true);
                continue;
            }
            "peu" if matches!(subj, Some((1..=3, _))) => {
                let (p, _) = subj.unwrap();
                let target = if p == 3 { "peut" } else { "peux" };
                fix(target.into(), format!("Avec « {} », c'est le verbe pouvoir : « {target} » (on peut dire « {} pouvait »).", pronoun(p), pronoun(p)), "homophone", true);
                continue;
            }
            "ma" | "ta" | "la"
                if (next_entry.is_some_and(|n| n.top_tag() == "VER" && n.is_participle())
                    || next_word_entry.is_some_and(|n| n.top_tag() == "VER" && n.is_participle() && !n.is_finite())
                    || next_entry.is_some_and(|n| {
                        n.top_tag() == "VER" && n.is_infinitive() && n.lemma().is_some_and(|l| lex.lemma_name(l).ends_with("er"))
                    }))
                    && (matches!(prev, Some("il" | "elle" | "on" | "qui"))
                        || subj.is_some_and(|(p, _)| p == 3)
                        || noun_subj.is_some_and(|(p, _)| p == 3))
                    // « elle la fait » : « la » est un pronom, « fait » un verbe (« ma » ne peut pas être un pronom)
                    && (lower != "la" || next_entry.is_none_or(|n| !n.is_finite())) =>
            {
                let (target, who) = match lower {
                    "ma" => ("m'a", "me"),
                    "ta" => ("t'a", "te"),
                    _ => ("l'a", "le"),
                };
                fix(
                    target.into(),
                    format!("Devant un verbe, c'est « {who} » + « a » (avoir) : « {target} »."),
                    "homophone",
                    true,
                );
                continue;
            }
            "se" if next_entry.is_some_and(|n| n.top_tag() == "NOM" && n.verbs.is_empty() && n.gn & SING != 0) => {
                fix("ce".into(), "Devant un nom, on écrit « ce » (ce chat, ce matin).".into(), "homophone", true);
                continue;
            }
            "leur" if next_entry.is_some_and(|n| n.top_tag() == "NOM" && n.gn != 0 && n.gn & SING == 0) => {
                fix("leurs".into(), "Devant un nom au pluriel, « leur » prend un -s.".into(), "accord", true);
                continue;
            }
            // « il était une foi » -> « fois »
            "foi" if prev.is_some_and(|p| FOIS_BEFORE.contains(&p))
                || (prev == Some("la") && i > 1 && toks[i - 2].lower == "à") =>
            {
                fix("fois".into(), "« une fois » (on peut dire « une seule fois ») s'écrit avec un -s.".into(), "homophone", true);
                continue;
            }
            _ => {}
        }

        // 2 bis. le déterminant prend le genre du nom : « la maison », « un chien », « cet arbre »
        if let Some((target, noun, fem)) = det_for_noun(lex, toks, i) {
            let reason = if fem && matches!(target, "mon" | "ton" | "son" | "cet") {
                format!("Devant une voyelle, on écrit « {target} » : « {target} {noun} ».")
            } else {
                format!("« {noun} » est un nom {} : « {target} {noun} ».", if fem { "féminin" } else { "masculin" })
            };
            fix(target.into(), reason, "accord", true);
            continue;
        }

        let verb_first = matches!(e.top_tag(), "VER" | "AUX");
        let lemma = e.lemma().map(|l| lex.lemma_name(l)).unwrap_or("");

        // 3. -er / -é après avoir ou être : « il a mangé »
        if verb_first && lemma.ends_with("er") && !e.is_participle() {
            if let Some((aux, j)) = aux_before(lex, toks, i) {
                let subject = subject_before(toks, j).map(|(_, k)| toks[k].lower.as_str()).unwrap_or("");
                if let Some(p) = participle(lex, lemma, aux, subject).filter(|p| e.is_infinitive() || same_sound(lower, p) || fold(p) == fold(lower)) {
                    let tip = if aux == "avoir" { " Astuce : remplace par « vendu »." } else { "" };
                    fix(p.clone(), format!("Après « {aux} », on met le participe passé : « {p} ».{tip}"), "verbe", true);
                    continue;
                }
            }
        }

        // 3 bis. après avoir ou être, une forme conjuguée qui se prononce comme le participe : « il a finit » -> fini
        if verb_first && e.is_finite() && !e.is_participle() && !lemma.ends_with("er") && !lemma.is_empty() {
            if let (Some((aux, j)), Some(l)) = (aux_before(lex, toks, i), e.lemma()) {
                let pp = base_participle(lex, l).map(|p| match etre_subject(lex, toks, j).filter(|_| aux == "être") {
                    Some((need, _)) if lex.lookup(&p).is_some_and(|x| x.gn & need == 0) => agree(lex, &p, need).unwrap_or(p),
                    _ => p,
                });
                if let Some(p) = pp.filter(|p| p != lower && same_sound(lower, p)) {
                    fix(p.to_string(), format!("Après « avoir » ou « être », on met le participe passé : « {p} »."), "verbe", true);
                    continue;
                }
            }
        }

        // 4. infinitif après « pour », « de », « il va »… : « pour manger »
        if verb_first && lemma.ends_with("er") && !e.is_infinitive() && aux_before(lex, toks, i).is_none() {
            if let Some(j) = wants_infinitive(lex, toks, i) {
                // « à verse », « à pied » : après « à », un nom est possible, on ne fait que proposer
                let sure = !(e.has_tag("NOM") && PREPS.contains(&toks[j].lower.as_str()))
                    // la faute d'élève est d'écrire le son « é » autrement (pour mangé, il va mangez) ; « qui aiment ne
                    // doutent », « lequel de vous gagnera », « allez, mange » sont justes : on ne fait que proposer
                    && same_sound(lower, lemma)
                    && !prev.is_some_and(|p| matches!(p, "ne" | "n'"));
                fix(
                    lemma.to_string(),
                    format!("Après « {} », on met l'infinitif : « {lemma} ». Astuce : remplace par « vendre ».", toks[j].text),
                    "verbe",
                    sure,
                );
                continue;
            }
        }

        // 4 bis. juste après le sujet, un infinitif ou un participe : « vous mangé » -> « vous mangez »
        if let Some((p, k)) = subj {
            if verb_first
                && lemma.ends_with("er")
                && !e.is_finite()
                && (e.is_infinitive() || e.is_participle())
                && aux_before(lex, toks, i).is_none()
                && wants_infinitive(lex, toks, i).is_none()
            {
                let cands: Vec<&Entry> = lex.homophones(e).into_iter().filter(|h| h.lemma() == e.lemma()).collect();
                let has = |h: &Entry, tense: u8| h.forms().any(|(_, f)| f.mode == IND && f.tense == tense && f.person == p);
                let target = cands.iter().find(|h| has(h, PRE)).or_else(|| cands.iter().find(|h| has(h, IMPF)));
                if let Some(h) = target {
                    let who = toks[k].lower.trim_end_matches('\'');
                    let who = if who == "j" { "je" } else { who };
                    fix(h.word.clone(), format!("Après « {who} », le verbe est conjugué : « {who} {} ».", h.word), "verbe", true);
                    continue;
                }
            }
        }

        // 5. accord sujet-verbe : « ils mangent », « les chats dorment », « les enfants qui jouent »
        // « le patron lui a », « les fans lui demandent » : « lui », « leur » sont des pronoms, pas « luire »
        let pronoun_word = e.top_tag() == "PRO" || CLITICS.contains(&lower);
        let other_word = matches!(e.top_tag(), "ADV" | "PRE" | "CON" | "PRO" | "ART") || (e.is_participle() && e.has_tag("ADJ"));
        let group_subj = if subj.is_none() && e.is_finite() && !pronoun_word && !other_word && (verb_first || !e.has_tag("ADJ")) {
            noun_subj.filter(|(_, k)| toks[*k].lower != "fois").or_else(|| qui_subject(lex, toks, i))
        } else {
            None
        };
        // « il ont raison » : « ont » ne se lit pas « a » : c'est le sujet qui a perdu son s, on corrige « il »
        if let Some((_, k)) = subj.filter(|(_, k)| k + 1 == i) {
            if let Some(pl) = plural_pronoun(lex, &toks[k].lower, e) {
                let replacement = match_case(&toks[k].text, pl);
                if !custom::ignored(&toks[k].text, &replacement) {
                    out.push(Correction {
                        start: toks[k].start,
                        end: toks[k].end,
                        original: toks[k].text.clone(),
                        replacement,
                        reason: format!("« {} » est au pluriel : le sujet aussi, « {pl} ».", t.text),
                        kind: "accord",
                        auto: true,
                    });
                    continue;
                }
            }
        }
        if let Some((p, k)) = subj.or(group_subj) {
            if e.is_finite() && !pronoun_word && !e.has_person(p) && (verb_first || i == k + 1 || group_subj.is_some()) {
                let target = e
                    .verbs
                    .iter()
                    .flat_map(|(l, fs)| {
                        let mut fs: Vec<Form> = fs.iter().copied().filter(|f| f.finite()).collect();
                        fs.sort_by_key(|f| !(f.mode == IND && f.tense == PRE));
                        fs.into_iter().map(move |f| (*l, f))
                    })
                    .find_map(|(l, f)| lex.conj(l, Form { person: p, ..f }));
                // d'abord la forme qui se prononce comme ce qui a été tapé : c'est le son que l'élève a écrit
                // (« nous somme » : sommes, pas sommons ; « tu devrai » : devrais ; « il viendrai » : viendrait)
                let sound = lex
                    .homophones(e)
                    .into_iter()
                    .filter(|h| h.has_person(p) && matches!(h.top_tag(), "VER" | "AUX") && h.weight() >= 2.0)
                    .max_by(|a, b| a.weight().total_cmp(&b.weight()))
                    .map(|h| h.word.as_str());
                let target = sound.or(target);
                if let Some(target) = target {
                    let tip = if group_subj.is_some() {
                        let who = pronoun(p);
                        format!(
                            "« {} » = « {who} » : {}",
                            group_label(lex, toks, k),
                            ending_tip(p, who).trim_start_matches(&format!("Avec « {who} », ")[..])
                        )
                    } else {
                        let who = toks[k].lower.trim_end_matches('\'');
                        let who = if who == "j" { "je" } else { who };
                        ending_tip(p, if who.is_empty() { pronoun(p) } else { who })
                    };
                    let sure = match group_subj {
                        None => true,
                        Some((p, k)) => {
                            matches!(toks[k].lower.as_str(), "moi" | "toi" | "lui" | "elle" | "nous" | "vous" | "eux" | "elles")
                                // « le chat et le chien » : pluriel sûr, même si chaque nom est au singulier
                                || (p == 6 && subject_start(lex, toks, clause_start(toks, k)) != clause_start(toks, k))
                                || lex.lookup(&toks[k].lower).is_some_and(|n| {
                                    if p == 6 { n.gn & PLUR != 0 } else { n.gn & SING != 0 }
                                })
                        }
                    };
                    fix(target.to_string(), tip, "accord", sure);
                    continue;
                }
            }
        }

        // 5 septies. « jetais content » : un verbe rare, conjugué, sans sujet avant lui, qui se lit « j' » + un verbe
        // courant à la 1re personne (j'étais) ; l'apostrophe a été oubliée
        if lower.starts_with('j') && e.is_finite() && e.weight() < 2.5 && subj.is_none() && noun_subj.is_none() && !prev.is_some_and(|p| CLITICS.contains(&p)) {
            if let Some(f) = missing_apostrophe(lex, lower) {
                let better = f.strip_prefix("j'").and_then(|r| lex.lookup(r)).is_some_and(|x| x.has_person(1) && x.weight() >= e.weight() + 2.0);
                if better {
                    fix(f.clone(), format!("Il manque une apostrophe : « {f} »."), "orthographe", true);
                    continue;
                }
            }
        }

        // 5 octies. « je lai vu », « il lavait dit », « elle tavait prévenu » : juste après le sujet, un mot rare qui se lit
        // « l' », « m' », « t' », « s' », « n' » + un verbe courant conjugué avec ce sujet ; l'apostrophe a été oubliée
        if let Some((p, k)) = subj.filter(|(_, k)| k + 1 == i) {
            let pron = toks[k].lower.as_str();
            if e.weight() < 2.5 && !e.has_person(p) && matches!(pron, "je" | "tu" | "il" | "elle" | "on" | "nous" | "vous" | "ils" | "elles") {
                let mut cs = lower.chars();
                let head = cs.next();
                let rest: String = cs.collect();
                let verb = lex.lookup(&rest).filter(|v| v.has_person(p) && v.weight() >= 3.0 && starts_with_vowel(&rest));
                if let (Some(h @ ('l' | 'm' | 't' | 's' | 'n')), Some(v)) = (head, verb) {
                    if !(h == 's' && !matches!(pron, "il" | "elle" | "on" | "ils" | "elles")) {
                        let f = format!("{h}'{}", v.word);
                        fix(f.clone(), format!("Il manque une apostrophe : « {f} »."), "orthographe", true);
                        continue;
                    }
                }
            }
        }

        // 5 nonies. « je voudrai savoir », « j'aimerai bien venir » : pour demander ou souhaiter, c'est le conditionnel
        // (-rais) ; le futur ne reste que s'il est annoncé (« demain », « quand »…)
        if subj.is_some_and(|(p, k)| p == 1 && k + 1 == i) && matches!(lower, "voudrai" | "aimerai" | "souhaiterai" | "préférerai" | "adorerai") {
            let wish = next.is_some_and(|n| n.lower == "bien" || lex.lookup(&n.lower).is_some_and(|x| x.is_infinitive()) || matches!(n.lower.as_str(), "que" | "qu'" | "un" | "une" | "du" | "des" | "te" | "vous" | "le" | "la" | "les"));
            let announced = toks.iter().filter(|x| x.sent == t.sent).any(|x| matches!(x.lower.as_str(), "quand" | "lorsque" | "lorsqu'" | "demain" | "bientôt" | "plus" | "tard" | "jour"));
            if wish && !announced {
                let cnd = format!("{lower}s");
                fix(cnd.clone(), format!("Pour demander ou souhaiter, c'est le conditionnel : « {cnd} » (on peut dire « nous voudrions »)."), "accord", true);
                continue;
            }
        }

        // 5 sexies. « quand je serais grand », « demain je mangerais » : le futur (-rai), pas le conditionnel (-rais)
        if subj.is_some_and(|(p, _)| p == 1) && lower.ends_with("rais") && e.forms().any(|(_, f)| f.mode == CND && f.person == 1) {
            let before: Vec<&str> = toks[..i].iter().filter(|x| x.sent == t.sent).map(|x| x.lower.as_str()).collect();
            let when = before.iter().any(|w| matches!(*w, "quand" | "lorsque" | "lorsqu'" | "demain" | "bientôt"));
            let hypothesis = before.iter().any(|w| matches!(*w, "si" | "s'"));
            let fut = &lower[..lower.len() - 1];
            if when && !hypothesis && lex.lookup(fut).is_some_and(|f| f.forms().any(|(_, x)| x.mode == IND && x.tense == FUT && x.person == 1)) {
                fix(fut.to_string(), "Avec « quand » ou « demain », c'est le futur : « je …rai », sans s.".into(), "accord", true);
                continue;
            }
        }

        // 5 ter. « ça ces bien », « ça ses nul » : c'est « ça c'est … » (« ça » sujet, en tête de proposition)
        if let Some((_, k)) = subj {
            if k + 1 == i && toks[k].lower == "ça" && matches!(lower, "ces" | "ses" | "sé" | "cé") {
                fix("c'est".into(), "« ça c'est … » : c'est = cela est.".into(), "homophone", true);
                continue;
            }
        }

        // 5 bis. juste après un sujet, un mot qui n'est pas un verbe : son homophone verbe
        if let Some((p, k)) = subj {
            let det_before_noun = DETERMINERS.contains(&lower)
                && next.and_then(|n| lex.lookup(&n.lower)).is_some_and(|n| n.has_tag("NOM") || n.has_tag("ADJ"));
            if e.verbs.is_empty() && lower.chars().count() > 2 && matches!(e.top_tag(), "NOM" | "ADJ") && !det_before_noun {
                let verb = lex
                    .homophones(e)
                    .into_iter()
                    .find(|h| h.has_person(p) && matches!(h.top_tag(), "VER" | "AUX"))
                    // « je pence » : le dictionnaire prononce « pence » à l'anglaise ; un mot rare se lit comme il s'écrit
                    .or_else(|| {
                        (e.weight() < 2.5)
                            .then(|| lex.confident(lower, &hint(lex, toks, i)))
                            .flatten()
                            .and_then(|w| lex.lookup(&w))
                            .filter(|h| h.has_person(p) && matches!(h.top_tag(), "VER" | "AUX") && h.weight() >= 3.0)
                    });
                if let Some(h) = verb {
                    let who = toks[k].lower.trim_end_matches('\'');
                    let who = if who == "j" { "je" } else { who };
                    fix(
                        h.word.clone(),
                        format!("Après « {who} », il faut un verbe conjugué : « {} ».", h.word),
                        "homophone",
                        true,
                    );
                    continue;
                }
            }
        }

        // 5 bis (suite). juste après un sujet nom (« mon père », « le prof »), un nom qui se prononce comme le verbe
        // attendu (« mon père travail » -> travaille) ; « le père Noël » : le modèle de contexte le garde
        if subj.is_none() {
            if let Some((p, k)) = noun_subj.filter(|(_, k)| k + 1 == i) {
                let other = ["ADV", "PRE", "CON", "PRO", "ADJ", "ART"].iter().any(|x| e.has_tag(x));
                // « mes parents veule pas » : un adjectif rare qui se prononce comme un verbe bien plus courant
                let rare_adj = e.verbs.is_empty() && e.top_tag() == "ADJ" && e.weight() < 2.5 && lower.chars().count() > 3;
                let verb_far_commoner = |h: &Entry| h.weight() >= e.weight() + 2.0;
                if (e.verbs.is_empty() && e.top_tag() == "NOM" && !other && lower.chars().count() > 2) || rare_adj {
                    if let Some(h) = lex.homophones(e).into_iter().find(|h| h.has_person(p) && matches!(h.top_tag(), "VER" | "AUX") && (!rare_adj || verb_far_commoner(h))) {
                        let who = group_label(lex, toks, k);
                        fix(h.word.clone(), format!("Après « {who} », il faut un verbe conjugué : « {} ».", h.word), "homophone", true);
                        continue;
                    }
                }
            }
        }

        // 5 quinquies. là où il faut un nom (« un », « au », « un bon »…, ou « le » en tête de phrase devant un
        // verbe), un verbe qui se prononce comme un nom : le nom (« au restaurent », « un bon conseille »)
        if !e.verbs.is_empty() && e.is_finite() && !e.has_tag("NOM") && !e.has_tag("ADJ") && !e.has_tag("ADV") {
            let mut j = i;
            // (« un très bon conseil » : un adverbe peut précéder l'adjectif)
            while j > 0
                && i - j < 3
                && toks[j - 1].clause == t.clause
                && (PRENOMINAL.contains(&toks[j - 1].lower.as_str())
                    || (i - j == 1 && matches!(toks[j - 1].lower.as_str(), "très" | "trop" | "si" | "plus" | "assez" | "vraiment" | "super")))
            {
                j -= 1;
            }
            let det = j.checked_sub(1).filter(|&d| toks[d].clause == t.clause).map(|d| toks[d].lower.as_str());
            // (« ce sont », « ce serait » : « ce » est souvent devant un verbe)
            let strict = det.is_some_and(|d| {
                matches!(
                    d,
                    "un" | "une" | "du" | "au" | "aux" | "des" | "mon" | "ma" | "mes" | "ton" | "ta" | "tes" | "son" | "sa" | "ses"
                        | "cet" | "cette" | "ces" | "notre" | "votre" | "nos" | "vos" | "chaque" | "quelques" | "plusieurs"
                )
            });
            // « le réveille a sonné » : « le » devant un verbe, sans sujet avant, suivi d'un verbe conjugué
            let article = det.is_some_and(|d| matches!(d, "le" | "la" | "les" | "l'"))
                && subject_before(toks, i).is_none()
                && next
                    .filter(|n| done(n))
                    .and_then(|n| lex.lookup(&n.lower))
                    .is_some_and(|n| n.is_finite() && matches!(n.top_tag(), "VER" | "AUX"));
            if strict || article {
                let want = det.and_then(det_gn);
                let fits = |h: &Entry| h.has_tag("NOM") && h.weight() >= 2.0 && want.is_none_or(|g| h.gn == 0 || h.gn & g != 0);
                let noun = lex
                    .homophones(e)
                    .into_iter()
                    .find(|h| fits(h))
                    // « restaurent » : « -ent » s'entend « an » dans un nom (restaurant), pas dans « ils restaurent »
                    .or_else(|| lower.strip_suffix("ent").and_then(|st| lex.lookup(&format!("{st}ant"))).filter(|h| fits(h)))
                    .or_else(|| (e.weight() < 2.5).then(|| lex.sound_alikes(lower)).and_then(|v| v.into_iter().find(|h| fits(h))));
                if let Some(h) = noun {
                    fix(h.word.clone(), format!("Ici il faut un nom : « {} ».", h.word), "homophone", true);
                    continue;
                }
            }
        }

        // 5 quater. après un déterminant, un verbe qui n'est jamais nom ni adjectif : un nom mal tapé (« un chient » -> chien)
        if prev.is_some_and(|p| matches!(p, "un" | "une" | "du" | "au" | "mon" | "ma" | "ton" | "ta" | "son" | "sa" | "cet" | "cette" | "notre" | "votre"))
            && !e.has_tag("NOM") && !e.has_tag("ADJ") && !e.has_tag("ADV") && !e.verbs.is_empty() && e.is_finite()
        {
            if let Some((noun, cost)) = lex.noun_typo(lower) {
                fix(noun.clone(), format!("Après « {} », il faut un nom : « {noun} » ?", prev.unwrap_or("")), "orthographe", cost <= 0.9);
                continue;
            }
        }

        // 6. accord avec le déterminant : « les chats », « un cheval », « nos devoirs »
        let noun_like = matches!(e.top_tag(), "NOM" | "ADJ")
            || (e.has_tag("NOM") && prev.is_some_and(|p| det_plur(p) && p != "les"));
        if noun_like && e.gn != 0 && !INVARIABLE.contains(&lower) {
            if let Some((n, j)) = det_number(toks, i, lex) {
                let det = toks[j].text.as_str();
                if n & SING == 0 && e.gn & PLUR == 0 {
                    if let Some(p) = plural_of(lex, lower) {
                        fix(p.clone(), format!("Après « {det} », on met le pluriel : « {p} »."), "accord", true);
                        continue;
                    }
                } else if n & PLUR == 0 && e.gn & SING == 0 {
                    if let Some(s) = singular_of(lex, lower) {
                        fix(s.clone(), format!("Après « {det} », on met le singulier : « {s} »."), "accord", true);
                        continue;
                    }
                }
            }
        }

        // 6 ter. après « beaucoup de », « plein de », « trop de »… un nom qui se compte se met au pluriel
        // (« beaucoup de voitures ») ; pas un nom qui ne se compte pas (« beaucoup de courage », « trop de monde »)
        if e.has_tag("NOM") && e.gn != 0 && e.gn & PLUR == 0 && i >= 2 && !INVARIABLE.contains(&lower) && !MASS.contains(&lower) {
            let q = toks[i - 2].lower.as_str();
            if matches!(toks[i - 1].lower.as_str(), "de" | "d'") && toks[i - 2].sent == t.sent && QUANTITY.contains(&q) {
                // le pluriel doit être d'usage courant : « voitures » oui, « courages » non
                let countable = |pl: &String| lex.lookup(pl).is_some_and(|x| x.weight() >= 2.5 && x.weight() >= e.weight() - 2.0);
                if let Some(pl) = plural_of(lex, lower).filter(|pl| e.top_tag() != "ADJ" && countable(pl)) {
                    // (pas de veto du modèle de contexte : « de voiture » est courant, mais pas après « plein »)
                    let replacement = match_case(&t.text, &pl);
                    if !custom::ignored(&t.text, &replacement) {
                        out.push(Correction {
                            start: t.start,
                            end: t.end,
                            original: t.text.clone(),
                            replacement,
                            reason: format!("Après « {q} de », un nom que l'on peut compter se met au pluriel : « {pl} »."),
                            kind: "accord",
                            auto: true,
                        });
                    }
                    continue;
                }
            }
        }

        // 6 bis. l'adjectif s'accorde avec le nom : « une grande maison », « des chats noirs »
        // (« cette ferme produit », « l'occasion fait le larron » : juste après le sujet, sans autre verbe, c'est le verbe)
        let is_the_verb = e.is_finite() && noun_subj.is_some_and(|(_, k)| k + 1 == i) && !clause_has_verb(lex, toks, i);
        if let Some((need, noun)) = adj_agreement(lex, toks, i, e).filter(|_| !is_the_verb) {
            if let Some(f) = agree(lex, lower, need) {
                fix(f.clone(), format!("« {f} » s'accorde avec « {noun} » ({}).", gn_name(need)), "accord", true);
                continue;
            }
        }

        // 7 bis. après « être », un verbe qui n'est ni adjectif ni participe passé : l'adjectif qui se prononce
        // pareil, accordé (« mes parents sont contant » -> contents)
        if !e.verbs.is_empty() && !e.is_participle() && !e.is_infinitive() && !e.has_tag("ADJ") && !e.has_tag("NOM") {
            let etre = prev_index(toks, i, ADVERBS).filter(|&j| {
                lex.lookup(&toks[j].lower).is_some_and(|x| x.is_finite() && lemma_is(lex, x, &["être"]).is_some())
            });
            if let Some(j) = etre {
                // « il est partit », « elle est sortit » : le participe passé du même verbe, qui se prononce pareil
                let own = e.verbs.iter().find_map(|(l, _)| base_participle(lex, *l)).filter(|p| same_sound(p, lower));
                if let Some(base) = own {
                    let word = match etre_subject(lex, toks, j) {
                        Some((need, _)) if lex.lookup(&base).is_some_and(|x| x.gn & need == 0) => agree(lex, &base, need).unwrap_or(base),
                        _ => base,
                    };
                    fix(word.clone(), format!("Après « {} », c'est le participe passé : « {word} ».", toks[j].lower), "homophone", true);
                    continue;
                }
                if let Some(h) = lex.homophones(e).into_iter().find(|h| h.has_tag("ADJ") && h.weight() >= 2.0) {
                    let base = h.word.clone();
                    let word = match etre_subject(lex, toks, j) {
                        Some((need, _)) if h.gn & need == 0 => agree(lex, &base, need).unwrap_or(base),
                        _ => base,
                    };
                    fix(word.clone(), format!("Après « {} », il faut un adjectif : « {word} ».", toks[j].lower), "homophone", true);
                    continue;
                }
            }
        }

        // 7. accord après être : « elle est partie », « les filles sont parties », « la porte est fermée »
        if (e.top_tag() == "ADJ" || e.is_participle()) && e.gn != 0 {
            if let Some(("être", j)) = aux_before(lex, toks, i).or_else(|| plural_etre_before(toks, i).map(|j| ("être", j))) {
                // « ils se sont lavé les mains » : le complément vient après, pas d'accord avec le sujet
                let reflexive = (clause_start(toks, j)..j).any(|k| matches!(toks[k].lower.as_str(), "se" | "s'" | "me" | "m'" | "te" | "t'"))
                    || (j >= 2 && matches!(toks[j - 1].lower.as_str(), "nous" | "vous") && matches!(toks[j - 2].lower.as_str(), "nous" | "vous"));
                let det_after = next.is_some_and(|n| det_gn(&n.lower).is_some());
                // tant que la suite n'est pas tapée, on ne sait pas si un complément va venir (« lavé | les mains ») :
                // on propose sans corriger tout seul
                let pending = reflexive && next.is_none() && pending;
                if let Some((need, who)) = etre_subject(lex, toks, j).filter(|_| !(reflexive && det_after)) {
                    if e.gn & need == 0 {
                        // « sont partie » avec un sujet masculin : on revient d'abord au masculin singulier (parti), puis au pluriel
                        let masc = || masculine_participle(lex, lower);
                        let agreed = if need == MS {
                            masc()
                        } else {
                            agree(lex, lower, need).or_else(|| {
                                masc().and_then(|m| if need & (FS | FP) == 0 { agree(lex, &m, need) } else { None })
                            })
                        };
                        if let Some(f) = agreed {
                            fix(f.clone(), format!("Avec « {who} » et le verbe être, on accorde au {} : « {f} ».", gn_name(need)), "accord", !pending);
                            continue;
                        }
                    }
                }
            }
        }

        // 8. avec avoir, le participe ne s'accorde pas avec le sujet : « elle a mangé »
        if e.is_participle() && verb_first && e.gn != 0 && e.gn & MS == 0 {
            if let Some(("avoir", j)) = aux_before(lex, toks, i) {
                let sent_start = toks[..j].iter().rposition(|x| x.sent != t.sent).map_or(0, |x| x + 1);
                // « les pommes qu'il a mangées », « il les a mangés » : le complément est avant, on accorde
                let subject = subject_before(toks, j).or_else(|| noun_subject(lex, toks, j)).map(|(_, k)| k);
                // « l'avez-vous entendue », « les as-tu vus » : sujet inversé, le pronom complément est en tête
                let inverted = toks.get(j + 1).is_some_and(|x| x.hyph);
                let from = if inverted { Some(sent_start) } else { subject.map(|k| k + 1) };
                let pronoun_object = from.is_some_and(|k| {
                    toks[k..j].iter().any(|x| {
                        matches!(x.lower.as_str(), "l'" | "le" | "la" | "les" | "me" | "m'" | "te" | "t'" | "nous" | "vous")
                    })
                });
                let object_before = pronoun_object
                    || toks[sent_start..j].iter().any(|x| {
                        matches!(
                            x.lower.as_str(),
                            "que" | "qu'" | "combien" | "quel" | "quelle" | "quels" | "quelles" | "lesquels" | "lesquelles" | "laquelle"
                        )
                    });
                if !object_before {
                    if let Some(m) = masculine_participle(lex, lower) {
                        fix(m.clone(), format!("Avec « avoir », le participe ne s'accorde pas avec le sujet : « {m} »."), "accord", true);
                        continue;
                    }
                }
            }
        }
    }
    // les accents rétablis au début restent, sauf si une règle a donné mieux pour le même mot
    for c in pre {
        if !out.iter().any(|o| o.start == c.start) {
            out.push(c);
        }
    }
    out.sort_by_key(|c| c.start);
    out
}

/// « les zamis » : le son de liaison a été écrit au début du mot. Renvoie le mot sans lui.
fn liaison<'a>(lex: &Lexicon, prev: Option<&str>, word: &'a str) -> Option<&'a str> {
    const Z: &[&str] = &[
        "les", "des", "ces", "mes", "tes", "ses", "nos", "vos", "leurs", "aux", "deux", "trois", "six", "dix",
        "nous", "vous", "ils", "elles", "chez", "très", "quelques", "plusieurs", "mes", "dans", "sans",
    ];
    const N: &[&str] = &["un", "on", "en", "mon", "ton", "son", "aucun", "bien", "rien"];
    const T: &[&str] = &["petit", "grand", "quand", "est", "sont", "ont", "fait", "tout"];
    let prev = prev?;
    let rest = word.strip_prefix('z').filter(|_| Z.contains(&prev))
        .or_else(|| word.strip_prefix('n').filter(|_| N.contains(&prev)))
        .or_else(|| word.strip_prefix('t').filter(|_| T.contains(&prev)))?;
    (rest.chars().count() >= 2 && lex.lookup(word).is_none()).then_some(rest)
}

/// Le mot accordé (féminin, pluriel) qui existe dans le dictionnaire.
fn agree(lex: &Lexicon, w: &str, need: u8) -> Option<String> {
    let mut c: Vec<String> = Vec::new();
    if need & MP != 0 {
        if let Some(stem) = w.strip_suffix("al") {
            c.push(format!("{stem}aux"));
        }
        if w.ends_with("eau") {
            c.push(format!("{w}x"));
        }
    }
    // le pluriel d'un mot déjà au bon genre : « partie » -> « parties », « gentil » -> « gentils »
    if need & (MP | FP) != 0 && !w.ends_with(['s', 'x']) {
        c.push(format!("{w}s"));
    }
    if need & (MS | MP) == 0 {
        // le féminin : tous les modèles possibles, le dictionnaire dit lequel existe
        let mut fems: Vec<String> = [
            ("eux", "euse"), ("eur", "euse"), ("teur", "trice"), ("if", "ive"), ("f", "ve"), ("el", "elle"), ("eil", "eille"),
            ("il", "ille"), ("en", "enne"), ("on", "onne"), ("et", "ette"), ("et", "ète"), ("er", "ère"), ("c", "che"),
            ("g", "gue"), ("eau", "elle"), ("x", "se"), ("ou", "olle"), ("ul", "ulle"),
        ]
        .iter()
        .filter_map(|(a, b)| w.strip_suffix(a).map(|stem| format!("{stem}{b}")))
        .collect();
        fems.push(format!("{w}e"));
        for fem in fems {
            if need & FS != 0 {
                c.push(fem.clone());
            }
            if need & FP != 0 {
                c.push(format!("{fem}s"));
            }
        }
    }
    c.into_iter().find(|x| lex.lookup(x).is_some_and(|e| e.gn & need != 0))
}

/// Jusqu'où on revient en arrière pour corriger un mot que la suite de la phrase éclaire.
const LOOK_BACK: usize = 60;

fn glued(sentence: &[char], start: usize) -> bool {
    start > 0
        && !matches!(
            sentence[start - 1],
            ' ' | '\u{a0}' | '(' | '[' | '«' | '"' | '“' | '”' | '\'' | '’' | '‘' | '-' | '—' | '–' | '…' | '\n'
        )
}

/// Les corrections à appliquer toutes seules quand un mot se termine (juste avant `term`) :
/// celle du mot lui-même, et celles des mots précédents que ce mot vient confirmer
/// (« il commence a manger » : le « a » devient « à » quand « manger » est tapé).
/// Triées dans l'ordre de la phrase, sans chevauchement. `mode` : voir `custom`.
pub fn auto_fixes(lex: &Lexicon, sentence: &[char], term: char, mode: u8) -> Vec<Correction> {
    if mode == custom::OFF {
        return Vec::new();
    }
    let end = sentence.len();
    // Entrée ou ponctuation après « mot␠ » (« une voitture ? ») : le dernier mot attendait son voisin, qui ne viendra pas
    let word_end = if !matches!(term, ' ' | '\u{a0}') && sentence.last() == Some(&' ') { end - 1 } else { end };
    let word_len = sentence[..word_end].iter().rev().take_while(|c| c.is_alphabetic()).count();
    if word_len == 0 || word_len > 40 {
        return Vec::new();
    }
    // le mot qui se termine est collé à autre chose (adresse, fichier, mot de passe) : on ne fait rien
    if glued(sentence, word_end - word_len) {
        return Vec::new();
    }
    let mut chars = sentence.to_vec();
    chars.push(term);
    let mut out: Vec<Correction> = check(lex, &chars)
        .into_iter()
        .filter(|c| c.auto && c.end <= end && end - c.start <= LOOK_BACK)
        .filter(|c| mode == custom::FULL || c.kind == "orthographe")
        .filter(|c| !glued(sentence, c.start))
        // sigles et mots en majuscules (SMS, USB) : jamais
        .filter(|c| !(c.original.chars().count() > 1 && c.original.chars().all(|ch| !ch.is_lowercase())))
        .collect();
    out.sort_by_key(|c| c.start);
    out.dedup_by(|b, a| b.start < a.end);
    out
}

/// La correction du seul mot qui vient de se terminer (pour les tests).
#[cfg(test)]
pub fn auto_fix(lex: &Lexicon, sentence: &[char], term: char, mode: u8) -> Option<Correction> {
    auto_fixes(lex, sentence, term, mode).into_iter().find(|c| c.end == sentence.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexicon::tests::lex;

    fn fixes(s: &str) -> Vec<(String, String)> {
        let chars: Vec<char> = s.chars().collect();
        check(lex(), &chars).into_iter().map(|c| (c.original, c.replacement)).collect()
    }

    fn one(s: &str, from: &str, to: &str) -> bool {
        let f = fixes(s);
        let ok = f.iter().any(|(a, b)| a == from && b == to);
        println!("{s:<40} -> {f:?}");
        ok
    }

    #[test]
    fn corrections() {
        let cases = [
            ("ils mange une pomme.", "mange", "mangent"),
            ("tu mange bien ", "mange", "manges"),
            ("je manges ", "manges", "mange"),
            ("nous mangez ", "mangez", "mangeons"),
            ("il les mangent ", "mangent", "mange"),
            ("Elles parle fort ", "parle", "parlent"),
            ("il a manger ", "manger", "mangé"),
            ("j'ai mangez ", "mangez", "mangé"),
            ("elle est aller ", "aller", "allée"),
            ("pour mangé ", "mangé", "manger"),
            ("il va mangé ", "mangé", "manger"),
            ("il commence a manger ", "a", "à"),
            ("il à faim ", "à", "a"),
            ("il et grand ", "et", "est"),
            ("ils son partis ", "son", "sont"),
            ("ils on mangé ", "on", "ont"),
            ("il ce lave ", "ce", "se"),
            ("sa va ", "sa", "ça"),
            ("les chat ", "chat", "chats"),
            ("les cheval ", "cheval", "chevaux"),
            ("un chevaux ", "chevaux", "cheval"),
            ("la mezon ", "mezon", "maison"),
            ("une ecole ", "ecole", "école"),
            ("leur parents ", "leur", "leurs"),
            ("Mezon de campagne ", "Mezon", "Maison"),
            ("les chats dorme ", "dorme", "dorment"),
            ("Le petit chien aboient ", "aboient", "aboie"),
        ];
        let failed: Vec<&str> = cases.iter().filter(|(s, a, b)| !one(s, a, b)).map(|(s, _, _)| *s).collect();

        // phrases correctes : aucune alerte
        let clean = [
            "il nous parle ",
            "nous nous lavons ",
            "les enfants nous parlent ",
            "il a mangé une pomme ",
            "elle est partie ",
            "je vais manger ",
            "il commence à manger ",
            "aujourd'hui il fait beau ",
            "elle et moi ",
            "il a envie de manger ",
            "Paul mange une pomme ",
            "peut-être demain ",
            "le temps passe ",
            "vous êtes là ",
            "je suis content ",
            "c'est bien ",
            "ils ont mangé ",
            "on a gagné ",
            "les enfants jouent ",
            "le chat dort ",
            "les livres de mon frère sont ",
        ];
        let noisy: Vec<String> =
            clean.iter().filter_map(|s| { let f = fixes(s); (!f.is_empty()).then(|| format!("{s} -> {f:?}")) }).collect();
        assert!(failed.is_empty() && noisy.is_empty(), "manqués : {failed:?}\nfausses alertes : {noisy:#?}");
    }

    #[test]
    fn indices() {
        let chars: Vec<char> = "ils mang".chars().collect();
        let toks = tokenize(lex(), &chars);
        let h = hint(lex(), &toks, toks.len() - 1);
        assert_eq!(h.person, Some(6));
    }
}

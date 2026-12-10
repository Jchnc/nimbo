//! Fuzzy matching for the command palette: the query's letters must appear in
//! order in the text, and tighter, earlier and word-aligned matches score
//! higher. Case and accents are ignored, so "imagenes" finds "Imágenes".

/// Score of one matched letter.
const MATCH: i32 = 16;
/// Extra for a letter that directly follows the previous matched one.
const CONSECUTIVE: i32 = 12;
/// Extra for a letter that opens the text.
const AT_START: i32 = 16;
/// Extra for a letter that opens a word.
const AT_WORD: i32 = 10;
/// Cost of each skipped letter between two matched ones.
const GAP: i32 = 1;
/// Most a late first match can cost.
const LEAD_CAP: i32 = 3;
/// One point is taken off per this many letters of text, so that among equal
/// matches the shorter text wins.
const LENGTH_DIVISOR: usize = 8;
const NO_MATCH: i32 = i32::MIN / 2;

/// `text` lower-cased and stripped of accents, one char per input char.
pub fn fold(text: &str) -> Vec<char> {
    text.chars().map(fold_char).collect()
}

fn fold_char(c: char) -> char {
    let lower = c.to_lowercase().next().unwrap_or(c);
    match lower {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        other => other,
    }
}

fn is_separator(c: char) -> bool {
    !c.is_alphanumeric()
}

/// How well `query` matches `text`, both already [`fold`]ed; `None` when the
/// query's letters do not appear in order. An empty query matches with 0.
pub fn score(query: &[char], text: &[char]) -> Option<u32> {
    if query.is_empty() {
        return Some(0);
    }
    if !is_subsequence(query, text) {
        return None;
    }
    let mut previous = vec![NO_MATCH; text.len()];
    let mut current = vec![NO_MATCH; text.len()];
    for (i, &wanted) in query.iter().enumerate() {
        // Best score of a match of the first `i` letters that ended at least
        // two letters before the current position, minus the gap so far.
        let mut gapped = NO_MATCH;
        for (j, &letter) in text.iter().enumerate() {
            if j >= 2 {
                gapped = gapped.max(previous[j - 2]).saturating_sub(GAP);
            } else {
                gapped = NO_MATCH;
            }
            current[j] = NO_MATCH;
            if letter != wanted {
                continue;
            }
            let bonus = if j == 0 {
                AT_START
            } else if is_separator(text[j - 1]) {
                AT_WORD
            } else {
                0
            };
            let base = MATCH + bonus;
            let best = if i == 0 {
                base - (j as i32).min(LEAD_CAP)
            } else {
                let joined = if j > 0 && previous[j - 1] > NO_MATCH {
                    previous[j - 1] + CONSECUTIVE
                } else {
                    NO_MATCH
                };
                let skipped = gapped;
                let from = joined.max(skipped);
                if from <= NO_MATCH {
                    continue;
                }
                from + base
            };
            current[j] = best;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    let best = previous.iter().copied().max().filter(|&s| s > NO_MATCH)?;
    let length_cost = i32::try_from(text.len() / LENGTH_DIVISOR).unwrap_or(i32::MAX);
    Some(u32::try_from((best - length_cost).max(1)).unwrap_or(1))
}

fn is_subsequence(query: &[char], text: &[char]) -> bool {
    let mut wanted = query.iter();
    let mut next = wanted.next();
    for letter in text {
        match next {
            Some(want) if want == letter => next = wanted.next(),
            Some(_) => {}
            None => break,
        }
    }
    next.is_none()
}

/// Convenience over [`score`] for text that is not folded yet.
pub fn fuzzy_score(query: &str, text: &str) -> Option<u32> {
    score(&fold(query), &fold(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_must_appear_in_order() {
        assert!(fuzzy_score("pyc", "Proyectos").is_some());
        assert!(fuzzy_score("cyp", "Proyectos").is_none());
        assert!(fuzzy_score("xyz", "Proyectos").is_none());
    }

    #[test]
    fn an_empty_query_matches_anything() {
        assert_eq!(fuzzy_score("", "anything"), Some(0));
    }

    #[test]
    fn case_and_accents_are_ignored() {
        assert!(fuzzy_score("IMAGENES", "Imágenes").is_some());
        assert!(fuzzy_score("ano", "Año").is_some());
    }

    #[test]
    fn a_prefix_beats_a_scattered_match() {
        let prefix = fuzzy_score("pro", "Proyectos").unwrap();
        let scattered = fuzzy_score("pro", "Plan de respaldo online").unwrap();
        assert!(prefix > scattered);
    }

    #[test]
    fn word_starts_beat_the_middle_of_words() {
        let word = fuzzy_score("ar", "Mis archivos").unwrap();
        let middle = fuzzy_score("ar", "Cartas").unwrap();
        assert!(word > middle);
    }

    #[test]
    fn consecutive_letters_beat_spread_ones() {
        let tight = fuzzy_score("abc", "xabcx").unwrap();
        let loose = fuzzy_score("abc", "xaxbxcx").unwrap();
        assert!(tight > loose);
    }

    #[test]
    fn shorter_text_wins_among_equal_matches() {
        let short = fuzzy_score("doc", "Docs").unwrap();
        let long = fuzzy_score("doc", "Docs of the whole company, 2019 to 2024").unwrap();
        assert!(short > long);
    }

    #[test]
    fn separators_start_words() {
        let path = fuzzy_score("pa", "Mi unidad/Proyectos/Assets").unwrap();
        assert!(path > 0);
    }
}

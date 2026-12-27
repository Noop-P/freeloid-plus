//! Демонстрационный модуль разбиения текста на слоги и транслитерации.
//!
//! Модуль работает полностью локально и детерминированно. Это эвристика для
//! черновой расстановки слогов по нотам, а не фонетический движок:
//! - не учитывается ударение и смысловое деление слова;
//! - латинские заимствования и правила чтения английского языка упрощены
//!   (`y` считается гласной, кроме начала слова перед гласной);
//! - парные гласные объединяются только для частых дифтонгов;
//! - кириллица переводится практической транслитерацией без передачи мягкости
//!   согласных (`люблю` -> `lyublyu`);
//! - нелатинские слова (например, кана) остаются одним слогом без изменений;
//! - результат всегда можно исправить вручную: в поле слогов и в нотах.

fn is_latin_letter(character: char) -> bool {
    character.is_ascii_alphabetic()
}

fn is_cyrillic(character: char) -> bool {
    matches!(character, '\u{0400}'..='\u{04FF}')
}

fn is_latin_vowel_or_y(character: char) -> bool {
    matches!(
        character.to_ascii_lowercase(),
        'a' | 'e' | 'i' | 'o' | 'u' | 'y'
    )
}

fn transliterate_character(
    character: char,
    at_word_start: bool,
    previous: Option<char>,
) -> &'static str {
    let previous = previous.map(|value| value.to_lowercase().next().unwrap_or(value));
    let soft_start = at_word_start
        || previous.is_some_and(|value| {
            matches!(
                value,
                'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я' | 'й' | 'ь' | 'ъ'
            )
        });
    match character.to_lowercase().next().unwrap_or(character) {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' | 'ґ' => "g",
        'д' => "d",
        'е' | 'є' => {
            if soft_start {
                "ye"
            } else {
                "e"
            }
        }
        'ё' => "yo",
        'ж' => "zh",
        'з' => "z",
        'и' | 'і' => "i",
        'ї' => "yi",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ъ' | 'ь' => "",
        'ы' => "y",
        'э' => "e",
        'ю' => "yu",
        'я' => "ya",
        _ => "",
    }
}

fn without_cyrillic(character: char) -> char {
    match character {
        'ё' | 'Ё' => 'е',
        _ => character,
    }
}

/// Переводит кириллицу в практическую латиницу (ромадзи-подобную запись).
/// Некириллические символы сохраняются в нижнем регистре.
pub fn transliterate_cyrillic(input: &str) -> String {
    let mut output = String::with_capacity(input.len() * 2);
    let mut at_word_start = true;
    let mut previous: Option<char> = None;
    for original in input.chars() {
        let character = original.to_lowercase().next().unwrap_or(original);
        if is_cyrillic(character) {
            output.push_str(transliterate_character(character, at_word_start, previous));
        } else {
            output.push(character);
        }
        if character.is_alphabetic() {
            at_word_start = false;
        } else {
            at_word_start = true;
        }
        previous = Some(without_cyrillic(character));
    }
    output
}

fn is_vowel_at(chars: &[char], index: usize) -> bool {
    let character = chars[index];
    if matches!(character, 'a' | 'e' | 'i' | 'o' | 'u') {
        return true;
    }
    if character != 'y' {
        return false;
    }
    // В начале слова `y` перед гласной — согласный звук (yes, you).
    !(index == 0
        && chars
            .get(1)
            .is_some_and(|next| matches!(next, 'a' | 'e' | 'i' | 'o' | 'u')))
}

fn is_diphthong(first: char, second: char) -> bool {
    matches!(
        (first, second),
        ('a', 'i' | 'u' | 'y' | 'w' | 'e')
            | ('e', 'i' | 'y' | 'a' | 'e' | 'w' | 'u')
            | ('i', 'a' | 'e' | 'o' | 'u')
            | ('o', 'a' | 'i' | 'o' | 'u' | 'w' | 'y')
            | ('u', 'a' | 'e' | 'i' | 'o' | 'y')
            | ('y', 'a' | 'e' | 'o' | 'u')
    )
}

fn valid_onset(onset: &str) -> bool {
    const ONSETS: &[&str] = &[
        "bl", "br", "ch", "cl", "cr", "dr", "dw", "fl", "fr", "gh", "gl", "gr", "kh", "kl", "kn",
        "kr", "ng", "ph", "pl", "pr", "ps", "qu", "sc", "sh", "sk", "sl", "sm", "sn", "sp", "sq",
        "st", "sw", "th", "tr", "tw", "wh", "wr", "zh", "ts", "by", "dy", "fy", "gy", "hy", "ky",
        "ly", "my", "ny", "py", "ry", "sy", "ty", "vy", "zy", "scr", "shr", "spl", "spr", "str",
        "thr",
    ];
    onset.len() == 1
        && onset
            .chars()
            .all(|value| value.is_ascii_alphabetic() && !is_latin_vowel_or_y(value))
        || ONSETS.contains(&onset)
}

fn split_latin_word(word: &str) -> Vec<String> {
    let chars = word.chars().collect::<Vec<_>>();
    if chars.is_empty() {
        return Vec::new();
    }
    let mut nuclei: Vec<(usize, usize)> = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if !is_vowel_at(&chars, index) {
            index += 1;
            continue;
        }
        let start = index;
        index += 1;
        while index < chars.len()
            && is_vowel_at(&chars, index)
            && is_diphthong(chars[index - 1], chars[index])
        {
            index += 1;
        }
        nuclei.push((start, index));
    }
    if nuclei.is_empty() {
        return vec![word.to_owned()];
    }
    let mut starts = vec![0usize];
    for pair in nuclei.windows(2) {
        let cluster_start = pair[0].1;
        let cluster_end = pair[1].0;
        let cluster = &chars[cluster_start..cluster_end];
        if cluster.is_empty() {
            starts.push(pair[1].0);
            continue;
        }
        let max_onset = cluster.len().min(3);
        let mut onset_len = 1;
        for length in (1..=max_onset).rev() {
            let candidate = cluster[cluster.len() - length..].iter().collect::<String>();
            if valid_onset(&candidate) {
                onset_len = length;
                break;
            }
        }
        starts.push(cluster_end - onset_len);
    }
    let mut syllables = Vec::with_capacity(starts.len());
    for (position, &start) in starts.iter().enumerate() {
        let end = starts.get(position + 1).copied().unwrap_or(chars.len());
        if end > start {
            syllables.push(chars[start..end].iter().collect());
        }
    }
    if syllables.is_empty() {
        vec![word.to_owned()]
    } else {
        syllables
    }
}

/// Разбивает текст на слоги. Слова разделяются пробелами/знаками препинания;
/// кириллица перед разбиением транслитерируется.
pub fn split_syllables(input: &str) -> Vec<String> {
    let normalized = transliterate_cyrillic(input);
    let mut syllables = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, syllables: &mut Vec<String>| {
        if word.is_empty() {
            return;
        }
        if word.chars().all(is_latin_letter) {
            syllables.extend(split_latin_word(&word.to_ascii_lowercase()));
        } else {
            syllables.push(word.to_lowercase());
        }
        word.clear();
    };
    for character in normalized.chars() {
        if character.is_alphabetic() {
            word.push(character);
        } else {
            flush(&mut word, &mut syllables);
        }
    }
    flush(&mut word, &mut syllables);
    syllables
}

/// Строка слогов через пробел: `"Kasane Teto"` -> `"ka sa ne te to"`,
/// `"привет"` -> `"pri vet"`.
pub fn format_syllables(input: &str) -> String {
    split_syllables(input).join(" ")
}

/// Разбирает отредактированную пользователем строку слогов.
pub fn parse_edited_syllables(input: &str) -> Vec<String> {
    input
        .split_whitespace()
        .map(|syllable| syllable.trim().to_lowercase())
        .filter(|syllable| !syllable.is_empty())
        .collect()
}

/// Предпросмотр слога для подсказки в пиано-ролле: первый слог строки.
pub fn first_syllable_preview(input: &str) -> Option<String> {
    split_syllables(input).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kasane_teto_splits_into_five_romaji_syllables() {
        assert_eq!(
            split_syllables("Kasane Teto"),
            ["ka", "sa", "ne", "te", "to"]
        );
        assert_eq!(format_syllables("Kasane Teto"), "ka sa ne te to");
    }

    #[test]
    fn russian_privet_transliterates_and_splits() {
        assert_eq!(transliterate_cyrillic("привет"), "privet");
        assert_eq!(split_syllables("привет"), ["pri", "vet"]);
        assert_eq!(format_syllables("привет"), "pri vet");
        assert_eq!(format_syllables("Привет!"), "pri vet");
    }

    #[test]
    fn mixed_text_keeps_order_and_drops_punctuation() {
        assert_eq!(
            format_syllables("Привет, Kasane Teto!"),
            "pri vet ka sa ne te to"
        );
    }

    #[test]
    fn common_russian_digraphs_are_transliterated() {
        assert_eq!(transliterate_cyrillic("ёж"), "yozh");
        assert_eq!(transliterate_cyrillic("щука"), "shchuka");
        assert_eq!(transliterate_cyrillic("счастье"), "schastye");
        assert_eq!(transliterate_cyrillic("моя"), "moya");
        assert_eq!(transliterate_cyrillic("еда"), "yeda");
    }

    #[test]
    fn latin_onsets_and_digraphs_stay_in_one_syllable() {
        assert_eq!(split_syllables("teacher"), ["tea", "cher"]);
        assert_eq!(split_syllables("hello"), ["hel", "lo"]);
        assert_eq!(split_syllables("you"), ["you"]);
        assert_eq!(split_syllables("string"), ["string"]);
    }

    #[test]
    fn manual_syllables_are_trimmed_and_lowercased() {
        assert_eq!(
            parse_edited_syllables("  Ka  SA ne\nte to "),
            ["ka", "sa", "ne", "te", "to"]
        );
    }

    #[test]
    fn empty_input_produces_no_syllables() {
        assert!(split_syllables("  ... ").is_empty());
        assert_eq!(first_syllable_preview("привет"), Some("pri".to_owned()));
    }
}

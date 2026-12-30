//! In which language a text is, to choose a voice for it: by its letters, and where many languages share them by their small words.

// stays English
const WORDS: [(&str, &str); 9] = [
    ("en", "the and you is that of to it for with this are was what have in on we be not i"),
    ("de", "der die und das ist nicht ich ein eine wir mit auf für sie es zu den von im wie"),
    ("fr", "le la les des est et vous une un pas que dans pour je nous ce il sur avec"),
    ("es", "el la los que es una un por con para como y las no en del se está muy"),
    ("it", "il che di è una un per non sono con gli della la e questo si come ma"),
    ("pt", "o a que não uma um para com os você é do da em e isso se mais"),
    ("nl", "het een van ik niet dat en je zijn voor de is op met wat we"),
    ("pl", "nie się jest to na w i że jak co z do ten czy tak"),
    ("tr", "bir ve bu için çok ne de ile var mı ben sen o"),
];

/// None when there is not enough to tell.
pub fn language_of(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase();
    let has = |letters: &str| low.contains(|c| letters.contains(c));
    let count = |from: char, to: char| low.chars().filter(|c| (from..=to).contains(c)).count();
    let scripts = [
        // names of programs and brands stand in texts of all languages
        ((count('a', 'z') + count('à', 'ɏ')).div_ceil(4), "latin"),
        (count('\u{400}', '\u{52f}'), "cyrillic"),
        (count('\u{370}', '\u{3ff}'), "el"),
        (count('\u{530}', '\u{58f}'), "hy"),
        (count('\u{590}', '\u{5ff}'), "he"),
        (count('\u{600}', '\u{6ff}'), "ar"),
        (count('\u{900}', '\u{97f}'), "hi"),
        (count('\u{e00}', '\u{e7f}'), "th"),
        (count('\u{10a0}', '\u{10ff}'), "ka"),
        (count('\u{ac00}', '\u{d7a3}'), "ko"),
        (count('\u{3040}', '\u{30ff}') * 100, "ja"),
        (count('\u{4e00}', '\u{9fff}'), "zh"),
    ];
    let (most, script) = scripts.into_iter().max_by_key(|s| s.0)?;
    Some(match script {
        _ if most == 0 => return None,
        "cyrillic" if has("ў") => "be",
        "cyrillic" if has("әғқңөұү") => "kk",
        "cyrillic" if has("іїєґ") => "uk",
        "cyrillic" if has("ђјљњћџ") => "sr",
        "cyrillic" => "ru",
        "latin" => {
            let said: Vec<&str> = low.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect();
            let hits = |words: &str| said.iter().filter(|w| words.split(' ').any(|x| x == **w)).count();
            // the first of those with as many
            let best = WORDS.iter().rev().map(|(code, words)| (hits(words), *code)).max_by_key(|h| h.0)?;
            return (best.0 > 0).then_some(best.1);
        }
        one => one,
    })
}

#[test]
fn a_text_says_its_language() {
    for (text, want) in [
        ("Привет, как дела?", Some("ru")),
        ("Привіт, як справи? Їжак", Some("uk")),
        ("This is how you do it", Some("en")),
        ("So wird das gemacht, und zwar mit Liebe", Some("de")),
        ("Voilà, c'est pour vous et les autres", Some("fr")),
        ("Esto es para los que no lo saben", Some("es")),
        ("こんにちは世界", Some("ja")),
        ("你好世界", Some("zh")),
        ("Открой YouTube и Premiere Pro", Some("ru")),
        ("Hello", None),
        ("123 ...", None),
        ("", None),
    ] {
        assert_eq!(language_of(text), want, "{text}");
    }
}

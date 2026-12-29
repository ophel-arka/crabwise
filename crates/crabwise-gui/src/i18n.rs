//! Embedded GUI messages. File names, user content and CLI output never go through Fluent.
use crate::settings::CURRENT;
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use std::cell::RefCell;

pub(crate) struct Language {
    pub code: &'static str,
    pub name: &'static str,
    labels: &'static [(&'static str, &'static str)],
    patterns: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/languages.rs"));

macro_rules! msg {
    ($id:ident, $($field:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::$id { $($field:($value).into()),+ }.render()
    };
}

mod diagnostics;
pub use diagnostics::diagnostic;

type Bundle = FluentBundle<FluentResource>;

impl Language {
    fn label(&self, key: &str) -> Option<&'static str> {
        self.labels
            .binary_search_by_key(&key, |p| p.0)
            .ok()
            .map(|n| self.labels[n].1)
    }
    fn bundle(&self) -> Bundle {
        let mut bundle = Bundle::new(vec![self.code.parse().expect("validated language code")]);
        bundle.set_use_isolating(false);
        bundle
            .add_resource(
                FluentResource::try_new(self.patterns.to_owned())
                    .expect("validated Fluent patterns"),
            )
            .expect("unique message IDs");
        bundle
    }
}

pub(crate) fn language(code: &str) -> &'static Language {
    LANGUAGES
        .iter()
        .find(|l| l.code.eq_ignore_ascii_case(code))
        .unwrap_or_else(english)
}

fn english() -> &'static Language {
    LANGUAGES
        .iter()
        .find(|l| l.code == "en")
        .expect("build requires English")
}

pub(crate) fn locale() -> &'static str {
    CURRENT.get().language
}

pub(crate) fn select(code: &str) {
    SELECTED.with_borrow_mut(|bundle| *bundle = None);
    let mut settings = CURRENT.get();
    settings.language = language(code).code;
    CURRENT.set(settings);
}

pub fn tr(key: &'static str) -> &'static str {
    language(locale())
        .label(key)
        .or_else(|| english().label(key))
        .unwrap_or_else(|| panic!("unknown GUI label {key}"))
}

// Only fixed status messages supplied by the comparison engine or stored before
// a language change are mapped. A path or arbitrary diagnostic stays verbatim.
pub fn message(text: &str) -> &str {
    if locale() == "en" {
        return text;
    }
    english()
        .labels
        .iter()
        .find_map(|&(id, value)| (text == value).then(|| tr(id)))
        .unwrap_or(text)
}

thread_local! {
    static ENGLISH: Bundle = english().bundle();
    static SELECTED:RefCell<Option<(&'static str,Bundle)>>=const{RefCell::new(None)};
}

fn resolve(bundle: &Bundle, key: &str, args: &FluentArgs<'_>) -> Option<String> {
    let value = bundle.get_message(key)?.value()?;
    let mut errors = Vec::new();
    let result = bundle.format_pattern(value, Some(args), &mut errors);
    debug_assert!(errors.is_empty(), "{key}: {errors:?}");
    errors.is_empty().then(|| result.into_owned())
}

fn format_message(key: &str, args: &FluentArgs<'_>) -> String {
    let code = locale();
    if code != "en"
        && let Some(s) = SELECTED.with_borrow_mut(|current| {
            if current.as_ref().is_none_or(|(c, _)| *c != code) {
                *current = Some((code, language(code).bundle()));
            }
            resolve(&current.as_ref().unwrap().1, key, args)
        })
    {
        return s;
    }
    ENGLISH
        .with(|bundle| resolve(bundle, key, args))
        .expect("English fallback")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_bundled_language_has_valid_resolvable_resources() {
        for lang in LANGUAGES {
            assert!(!lang.name.trim().is_empty());
            let _ = lang.bundle();
        }
    }

    #[test]
    fn all_static_call_sites_have_an_english_label() {
        fn visit(dir: &std::path::Path, labels: &regex::Regex) {
            for file in std::fs::read_dir(dir).unwrap() {
                let p = file.unwrap().path();
                if p.is_dir() {
                    visit(&p, labels);
                    continue;
                }
                if p.extension().is_none_or(|s| s != "rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&p).unwrap();
                for cap in labels.captures_iter(&source) {
                    assert!(
                        english().label(&cap[1]).is_some(),
                        "{} missing {}",
                        p.display(),
                        &cap[1]
                    );
                }
            }
        }
        visit(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src")
                .as_path(),
            &regex::Regex::new(r#"\b(?:tr|set_message)\(\s*"([^"]+)""#).unwrap(),
        );
    }
}

#[cfg(test)]
pub(crate) mod coverage {
    use super::*;

    pub(crate) fn assert_translation(code: &str, key: &'static str) {
        assert_eq!(locale(), code);
        let expected = language(code).label(key).expect("translated label");
        assert_ne!(Some(expected), english().label(key));
        assert_eq!(tr(key), expected);
    }

    // Render the expected CLDR branch directly so translators can change its
    // wording and word order without editing Rust tests.
    fn check_plural(key: &str, category: &str, count: usize, rendered: String) {
        use fluent_syntax::ast::{Expression, PatternElement, VariantKey};

        let bundle = language(locale()).bundle();
        let message = bundle.get_message(key).expect("translated message");
        let [
            PatternElement::Placeable {
                expression: Expression::Select { variants, .. },
            },
        ] = message.value().unwrap().elements.as_slice()
        else {
            panic!("expected a plural selector for {key}");
        };
        let branch = variants
            .iter()
            .find(|v| v.key == VariantKey::Identifier { name: category })
            .unwrap_or_else(|| panic!("missing {key} [{category}]"));
        let mut args = FluentArgs::new();
        args.set("count", count);
        let mut errors = Vec::new();
        let expected = bundle.format_pattern(&branch.value, Some(&args), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(rendered, expected);
    }

    #[test]
    fn plural_categories_and_per_message_fallback_follow_the_selected_locale() {
        select("en");
        assert_eq!(msg!(count_lines, count = 1), "1 line");
        assert_eq!(msg!(count_lines, count = 12), "12 lines");
        select("it");
        check_plural("count-rows", "one", 1, msg!(count_rows, count = 1));
        check_plural("count-rows", "other", 3, msg!(count_rows, count = 3));
        select("pl-PL");
        check_plural("count-lines", "one", 1, msg!(count_lines, count = 1));
        check_plural("count-lines", "few", 22, msg!(count_lines, count = 22));
        check_plural("count-lines", "many", 12, msg!(count_lines, count = 12));
        if language("pl-PL").name.ends_with("· test") {
            assert_translation("pl-PL", "shell-settings");
            assert!(tr("shell-language").len() > 50);
            assert_eq!(tr("controls-cancel"), "Cancel");
            assert_eq!(msg!(count_rows, count = 2), "2 changed rows");
        }
        select("en");
    }
}

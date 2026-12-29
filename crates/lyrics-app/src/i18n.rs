use std::borrow::Cow;
use std::collections::HashMap;

use fluent_templates::fluent_bundle::FluentValue;
use fluent_templates::{LanguageIdentifier, Loader, static_loader};
use lyrics_core::plugin::PluginManifest;

static_loader! {
    static LOCALES = {
        locales: "./locales",
        fallback_language: "en",
        customise: |bundle| bundle.set_use_isolating(false),
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AppLocale {
    En,
    De,
    Fr,
    It,
    Es,
}

impl AppLocale {
    pub(crate) const ALL: [Self; 5] = [Self::En, Self::De, Self::Fr, Self::It, Self::Es];

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
            Self::It => "it",
            Self::Es => "es",
        }
    }

    pub(crate) fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::De => "Deutsch",
            Self::Fr => "Français",
            Self::It => "Italiano",
            Self::Es => "Español",
        }
    }

    pub(crate) fn lang_id(self) -> LanguageIdentifier {
        self.code()
            .parse()
            .unwrap_or_else(|_| LanguageIdentifier::default())
    }

    pub(crate) fn from_code(code: &str) -> Option<Self> {
        let primary = code
            .trim()
            .split(['-', '_', '.'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match primary.as_str() {
            "en" => Some(Self::En),
            "de" => Some(Self::De),
            "fr" => Some(Self::Fr),
            "it" => Some(Self::It),
            "es" => Some(Self::Es),
            _ => None,
        }
    }

    pub(crate) fn detect_system() -> Self {
        sys_locale::get_locale()
            .as_deref()
            .and_then(Self::from_code)
            .unwrap_or(Self::En)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct I18n {
    locale: AppLocale,
    lang_id: LanguageIdentifier,
}

impl I18n {
    pub(crate) fn new(locale: AppLocale) -> Self {
        Self {
            locale,
            lang_id: locale.lang_id(),
        }
    }

    pub(crate) fn locale(&self) -> AppLocale {
        self.locale
    }

    pub(crate) fn set_locale(&mut self, locale: AppLocale) {
        self.locale = locale;
        self.lang_id = locale.lang_id();
    }

    pub(crate) fn t(&self, key: &str) -> String {
        LOCALES.lookup(&self.lang_id, key)
    }

    pub(crate) fn t_or(&self, key: &str, fallback: &str) -> String {
        LOCALES
            .try_lookup(&self.lang_id, key)
            .unwrap_or_else(|| fallback.to_owned())
    }

    pub(crate) fn plugin_name(&self, manifest: &PluginManifest) -> String {
        let key = format!("plugin-{}-name", plugin_key_slug(manifest.id.as_str()));
        self.t_or(&key, &manifest.name)
    }

    pub(crate) fn plugin_description(&self, manifest: &PluginManifest) -> String {
        let key = format!("plugin-{}-desc", plugin_key_slug(manifest.id.as_str()));
        self.t_or(&key, &manifest.description)
    }

    pub(crate) fn t_args(&self, key: &str, args: &[(&'static str, FluentValue<'_>)]) -> String {
        let map: HashMap<Cow<'static, str>, FluentValue<'_>> = args
            .iter()
            .map(|(name, value)| (Cow::Borrowed(*name), value.clone()))
            .collect();
        LOCALES.lookup_with_args(&self.lang_id, key, &map)
    }

    pub(crate) fn t_count(&self, key: &str, count: usize) -> String {
        self.t_args(key, &[("count", FluentValue::from(count))])
    }

    pub(crate) fn t_one(
        &self,
        key: &str,
        name: &'static str,
        value: impl Into<String>,
    ) -> String {
        let value = value.into();
        self.t_args(key, &[(name, FluentValue::from(value.as_str()))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extract_ftl_keys(source: &str) -> Vec<String> {
        source
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.is_empty()
                    || trimmed.starts_with('#')
                    || line.starts_with(' ')
                    || line.starts_with('\t')
                {
                    return None;
                }
                trimmed
                    .split_once('=')
                    .map(|(key, _)| key.trim().to_owned())
            })
            .collect()
    }

    #[test]
    fn parses_bcp47_and_posix_locale_codes() {
        assert_eq!(AppLocale::from_code("de-DE"), Some(AppLocale::De));
        assert_eq!(AppLocale::from_code("fr_CH.UTF-8"), Some(AppLocale::Fr));
        assert_eq!(AppLocale::from_code("it-IT"), Some(AppLocale::It));
        assert_eq!(AppLocale::from_code("es-419"), Some(AppLocale::Es));
        assert_eq!(AppLocale::from_code("en-US"), Some(AppLocale::En));
        assert_eq!(AppLocale::from_code("ja-JP"), None);
    }

    #[test]
    fn all_locales_contain_every_english_key() {
        let en_keys = extract_ftl_keys(include_str!("../locales/en/main.ftl"));
        assert!(!en_keys.is_empty());

        let sources = [
            ("de", include_str!("../locales/de/main.ftl")),
            ("fr", include_str!("../locales/fr/main.ftl")),
            ("it", include_str!("../locales/it/main.ftl")),
            ("es", include_str!("../locales/es/main.ftl")),
        ];

        for (code, source) in sources {
            let keys = extract_ftl_keys(source);
            for key in &en_keys {
                assert!(
                    keys.contains(key),
                    "locale '{code}' is missing translation key '{key}'"
                );
            }
        }
    }

    #[test]
    fn formats_pluralized_category_confirmation_without_bidi_marks() {
        let en = I18n::new(AppLocale::En);
        let one = en.t_count("dialog-category-confirm-body", 1);
        let many = en.t_count("dialog-category-confirm-body", 3);
        assert_eq!(
            one,
            "This action will affect 1 song and save all files. Continue?"
        );
        assert_eq!(
            many,
            "This action will affect 3 songs and save all files. Continue?"
        );
        assert!(!many.contains('\u{2068}'));
        assert!(!many.contains('\u{2069}'));

        let de = I18n::new(AppLocale::De);
        assert_eq!(de.t("sidebar-title"), "Songs");
    }

    #[test]
    fn translates_all_builtin_plugins_and_falls_back_for_third_party_plugins() {
        let registry = lyrics_core::plugin::PluginRegistry::with_builtins();
        let de = I18n::new(AppLocale::De);
        let en = I18n::new(AppLocale::En);

        for entry in registry.all_entries() {
            let name_de = de.plugin_name(entry.manifest);
            let desc_de = de.plugin_description(entry.manifest);
            assert!(!name_de.is_empty());
            assert!(!desc_de.is_empty());
            // German descriptions must actually be localized rather than falling back to English.
            assert_ne!(
                desc_de,
                en.plugin_description(entry.manifest),
                "built-in plugin '{}' description should be translated into German",
                entry.manifest.id
            );
        }

        let third_party = PluginManifest {
            schema_version: 1,
            id: lyrics_core::plugin::PluginId::from("community.import.opensong"),
            name: "OpenSong Importer".to_owned(),
            version: "1.0.0".to_owned(),
            author: "Community".to_owned(),
            description: "Custom third-party plugin description.".to_owned(),
            kind: lyrics_core::plugin::PluginKind::Import,
            default_enabled: true,
            default_targets: Vec::new(),
            supported_targets: Vec::new(),
            file_extensions: Vec::new(),
            builtin: false,
            sbom: Vec::new(),
        };
        assert_eq!(de.plugin_name(&third_party), "OpenSong Importer");
        assert_eq!(
            de.plugin_description(&third_party),
            "Custom third-party plugin description."
        );
    }
}

fn plugin_key_slug(plugin_id: &str) -> String {
    plugin_id
        .chars()
        .map(|ch| match ch {
            '.' | '_' => '-',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

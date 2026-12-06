//! Validation shared by extension archives and online version indexes.

use std::collections::{BTreeMap, BTreeSet};

use alcomd_application::ExtensionLocalization;
use serde::{Deserialize, Deserializer, de::Error};

use crate::json::{Object, UniqueMap};

pub(crate) fn optional_text<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub(crate) fn valid_display_name(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 120 && !value.chars().any(char::is_control)
}

pub(crate) fn valid_description(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 2048 && !value.contains('\0')
}

pub(crate) fn localizations<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, ExtensionLocalization>, D::Error> {
    let UniqueMap(entries) = UniqueMap::<Object<ExtensionLocalization>>::deserialize(deserializer)?;
    let mut seen = BTreeSet::new();
    entries
        .into_iter()
        .map(|(tag, Object(value))| {
            if !valid_language_region_tag(&tag) || !seen.insert(tag.to_ascii_lowercase()) {
                return Err(D::Error::custom("invalid or duplicate localization tag"));
            }
            if (value.display_name.is_none() && value.description.is_none())
                || value
                    .display_name
                    .as_deref()
                    .is_some_and(|v| !valid_display_name(v))
                || value
                    .description
                    .as_deref()
                    .is_some_and(|v| !valid_description(v))
            {
                return Err(D::Error::custom("invalid extension localization text"));
            }
            Ok((tag, value))
        })
        .collect()
}

fn ascii_letters(subtag: &str, len: usize) -> bool {
    subtag.len() == len && subtag.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn is_region(subtag: &str) -> bool {
    ascii_letters(subtag, 2)
        || (subtag.len() == 3 && subtag.bytes().all(|byte| byte.is_ascii_digit()))
}

fn alphanumeric_subtag(subtag: &str, minimum: usize) -> bool {
    (minimum..=8).contains(&subtag.len()) && subtag.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn is_variant(subtag: &str) -> bool {
    alphanumeric_subtag(subtag, 5)
        || (subtag.len() == 4
            && subtag.as_bytes()[0].is_ascii_digit()
            && alphanumeric_subtag(subtag, 4))
}

fn valid_language_region_tag(tag: &str) -> bool {
    // BCP 47 langtag syntax with a required region, matching the listing templates.
    let mut subtags = tag.split('-').peekable();
    let Some(language) = subtags.next() else {
        return false;
    };
    if !(2..=8).contains(&language.len()) || !ascii_letters(language, language.len()) {
        return false;
    }
    if language.len() <= 3 {
        for _ in 0..3 {
            if subtags.next_if(|subtag| ascii_letters(subtag, 3)).is_none() {
                break;
            }
        }
    }
    subtags.next_if(|subtag| ascii_letters(subtag, 4));
    if !subtags.next().is_some_and(is_region) {
        return false;
    }
    let mut variants = BTreeSet::new();
    while let Some(variant) = subtags.next_if(|subtag| is_variant(subtag)) {
        if !variants.insert(variant.to_ascii_lowercase()) {
            return false;
        }
    }
    let mut extensions = BTreeSet::new();
    while let Some(singleton) = subtags.next() {
        if singleton.eq_ignore_ascii_case("x") {
            return subtags
                .next()
                .is_some_and(|subtag| alphanumeric_subtag(subtag, 1))
                && subtags.all(|subtag| alphanumeric_subtag(subtag, 1));
        }
        if singleton.len() != 1
            || !alphanumeric_subtag(singleton, 1)
            || !extensions.insert(singleton.to_ascii_lowercase())
            || subtags
                .next_if(|subtag| alphanumeric_subtag(subtag, 2))
                .is_none()
        {
            return false;
        }
        while subtags
            .next_if(|subtag| alphanumeric_subtag(subtag, 2))
            .is_some()
        {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::valid_language_region_tag;

    #[test]
    fn language_tags_require_a_region_and_preserve_valid_bcp47_subtags() {
        for tag in [
            "en-US",
            "es-419",
            "yue-Hant-HK",
            "de-CH-1996",
            "en-US-u-hc-h12",
            "en-US-X-qa",
        ] {
            assert!(valid_language_region_tag(tag), "{tag}");
        }
        for tag in [
            "en",
            "zh-Hant",
            "en_US",
            "en-US-",
            "en-US-u",
            "en-US-x",
            "en-US-1996-1996",
            "en-US-u-hc-h12-U-ca-gregory",
        ] {
            assert!(!valid_language_region_tag(tag), "{tag}");
        }
    }
}

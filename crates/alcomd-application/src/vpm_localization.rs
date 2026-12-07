//! VPM localizations are optional presentation data carried separately from identity.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_LOCALIZATIONS: usize = 128;
const MAX_LOCALIZATION_BYTES: usize = 16 * 1024;
const MAX_LOCALE_TAG_BYTES: usize = 255;
const MAX_NAME_BYTES: usize = 4_096;
const MAX_DESCRIPTION_BYTES: usize = 65_536;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryLocalization {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageLocalization {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

pub fn normalize_repository_localizations(
    value: Option<&Value>,
) -> BTreeMap<String, RepositoryLocalization> {
    normalize_localizations(value, "name", |name, description| RepositoryLocalization {
        name,
        description,
    })
    .unwrap_or_default()
}

pub(crate) fn normalize_package_localizations(
    value: Option<&Value>,
) -> BTreeMap<String, PackageLocalization> {
    normalize_localizations(value, "displayName", |display_name, description| {
        PackageLocalization {
            display_name,
            description,
        }
    })
    .unwrap_or_default()
}

pub fn vpm_display_description(value: &Value) -> Option<&str> {
    let description = localization_description(value)?;
    fits_serialized(&description).then_some(description)
}

fn localization_description(value: &Value) -> Option<&str> {
    let value = value.as_str()?;
    (value.len() <= MAX_DESCRIPTION_BYTES
        && !value.trim().is_empty()
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
    .then_some(value)
}

fn vpm_display_name(value: &Value) -> Option<&str> {
    let value = value.as_str()?;
    (value.len() <= MAX_NAME_BYTES
        && !value.trim().is_empty()
        && !value.chars().any(char::is_control))
    .then_some(value)
}

fn normalize_localizations<T: Serialize>(
    value: Option<&Value>,
    name_key: &str,
    entry: impl Fn(Option<String>, Option<String>) -> T,
) -> Option<BTreeMap<String, T>> {
    let values = value?.as_object()?;
    if values.len() > MAX_LOCALIZATIONS {
        return None;
    }

    let mut tags = BTreeSet::new();
    let mut bytes = 0;
    let mut result = BTreeMap::new();
    for (tag, value) in values {
        if tag.len() > MAX_LOCALE_TAG_BYTES
            || !valid_language_region_tag(tag)
            || !tags.insert(tag.to_ascii_lowercase())
        {
            return None;
        }

        let fields = value.as_object()?;
        if fields.is_empty() {
            return None;
        }
        let mut name = None;
        let mut description = None;
        for (key, field) in fields {
            match key.as_str() {
                key if key == name_key => name = Some(vpm_display_name(field)?),
                "description" => description = Some(localization_description(field)?),
                _ => return None,
            }
        }

        bytes += tag.len() + name.map_or(0, str::len) + description.map_or(0, str::len);
        if bytes > MAX_LOCALIZATION_BYTES {
            return None;
        }
        result.insert(
            tag.clone(),
            entry(name.map(str::to_owned), description.map(str::to_owned)),
        );
    }
    fits_serialized(&result).then_some(result)
}

pub(crate) fn fits_serialized(value: &impl Serialize) -> bool {
    struct ByteBudget(usize);

    impl Write for ByteBudget {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or(io::ErrorKind::FileTooLarge)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    serde_json::to_writer(ByteBudget(MAX_LOCALIZATION_BYTES), value).is_ok()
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

pub fn valid_language_region_tag(tag: &str) -> bool {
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
    use super::*;
    use serde_json::json;

    #[test]
    fn installed_extension_projection_keeps_verified_originals_when_localizations_exceed_budget() {
        let localizations = BTreeMap::from([(
            "zh-CN".to_owned(),
            crate::ExtensionLocalization {
                display_name: Some("示例".to_owned()),
                description: None,
            },
        )]);
        let verified = crate::ExtensionPresentation::from_verified_manifest(
            "Fixture",
            Some("Publisher description"),
            &localizations,
        );
        assert_eq!(verified.localizations, localizations);

        let oversized = (100..109)
            .map(|region| {
                (
                    format!("en-{region}"),
                    crate::ExtensionLocalization {
                        display_name: None,
                        description: Some("x".repeat(2048)),
                    },
                )
            })
            .collect();
        let projected = crate::ExtensionPresentation::from_verified_manifest(
            "Fixture",
            Some("Publisher description"),
            &oversized,
        );
        assert_eq!(projected.display_name, "Fixture");
        assert_eq!(
            projected.description.as_deref(),
            Some("Publisher description")
        );
        assert!(projected.localizations.is_empty());
    }

    #[test]
    fn optional_localizations_require_named_fields_and_fit_presentation_bounds() {
        let values = json!({
            "en-US": {"name": "Original name"},
            "zh-Hant-TW": {"description": "段落一\r\n段落二"},
        });
        let result = normalize_repository_localizations(Some(&values));
        assert_eq!(result["en-US"].name.as_deref(), Some("Original name"));
        assert_eq!(result["en-US"].description, None);
        assert_eq!(result["zh-Hant-TW"].name, None);
        assert_eq!(
            result["zh-Hant-TW"].description.as_deref(),
            Some("段落一\r\n段落二")
        );
        assert!(normalize_package_localizations(Some(&values)).is_empty());
        assert_eq!(
            normalize_package_localizations(Some(
                &json!({"en-US": {"displayName": "Original name"}})
            ))["en-US"]
                .display_name
                .as_deref(),
            Some("Original name")
        );

        for invalid in [
            json!({"en": {"name": "missing region"}}),
            json!({"en-US": {"name": "a"}, "EN-us": {"name": "b"}}),
            json!({"en-US": {}}),
            json!({"en-US": {"name": null}}),
            json!({"en-US": {"name": "\u{0000}"}}),
            json!({"en-US": {"name": " "}}),
            json!({"en-US": {"name": "X".repeat(MAX_NAME_BYTES + 1)}}),
            json!(
                (100..229)
                    .map(|region| (format!("en-{region}"), json!({"name": "X"})))
                    .collect::<BTreeMap<_, _>>()
            ),
            json!(
                (100..104)
                    .map(|region| (
                        format!("en-{region}"),
                        json!({"description": "X".repeat(MAX_DESCRIPTION_BYTES)})
                    ))
                    .collect::<BTreeMap<_, _>>()
            ),
        ] {
            assert!(normalize_repository_localizations(Some(&invalid)).is_empty());
        }

        let text = "X".repeat(MAX_LOCALIZATION_BYTES);
        let locale = json!({"en-US": {"description": text}});
        assert!(normalize_package_localizations(Some(&locale)).is_empty());
        assert!(normalize_repository_localizations(Some(&locale)).is_empty());
        let quoted = json!({"en-US": {"description": "\"".repeat(MAX_LOCALIZATION_BYTES / 2)}});
        assert!(normalize_package_localizations(Some(&quoted)).is_empty());
        assert!(vpm_display_description(&json!("X".repeat(MAX_LOCALIZATION_BYTES))).is_none());
    }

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

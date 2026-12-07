//! Validation shared by extension archives and online version indexes.

use std::collections::{BTreeMap, BTreeSet};

use alcomd_application::{ExtensionLocalization, valid_language_region_tag};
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

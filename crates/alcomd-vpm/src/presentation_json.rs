//! Preserve duplicate-key evidence for the optional VPM localization fields.

use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

#[derive(Clone, Copy)]
pub(crate) enum Scope {
    Repository,
    Packages,
    Package,
    Versions,
    Manifest,
    Localizations,
    Locale,
}

impl Scope {
    fn child(self, key: &str) -> Option<Self> {
        match (self, key) {
            (Self::Repository, "packages") => Some(Self::Packages),
            (Self::Packages, _) => Some(Self::Package),
            (Self::Package, "versions") => Some(Self::Versions),
            (Self::Versions, _) => Some(Self::Manifest),
            (Self::Repository | Self::Manifest, "localizations") => Some(Self::Localizations),
            (Self::Localizations, _) => Some(Self::Locale),
            _ => None,
        }
    }
}

pub(crate) struct PresentationDocument {
    pub(crate) value: Value,
    // Keep the same last-value JSON representation for authority and integrity
    // checks when the presentation view discards duplicate localization keys.
    pub(crate) authority: Option<Value>,
}

pub(crate) fn parse(bytes: &[u8], scope: Scope) -> serde_json::Result<PresentationDocument> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut json = serde_json::Deserializer::from_slice(bytes);
    let parsed = scope.deserialize(&mut json)?;
    json.end()?;
    Ok(PresentationDocument {
        value: parsed.value,
        authority: parsed
            .discarded_duplicates
            .then(|| serde_json::from_slice(bytes))
            .transpose()?,
    })
}

pub(crate) struct ParsedValue {
    value: Value,
    discarded_duplicates: bool,
}

impl From<Value> for ParsedValue {
    fn from(value: Value) -> Self {
        Self {
            value,
            discarded_duplicates: false,
        }
    }
}

impl<'de> DeserializeSeed<'de> for Scope {
    type Value = ParsedValue;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<ParsedValue, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Scope {
    type Value = ParsedValue;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<ParsedValue, A::Error> {
        let mut fields = Map::new();
        let mut duplicate = false;
        let mut discarded_duplicates = false;
        while let Some(key) = map.next_key::<String>()? {
            let value = match self.child(&key) {
                Some(scope) => {
                    let parsed = map.next_value_seed(scope)?;
                    discarded_duplicates |= parsed.discarded_duplicates;
                    parsed.value
                }
                None => map.next_value()?,
            };
            if fields.contains_key(&key) {
                if matches!(self, Self::Localizations | Self::Locale) {
                    duplicate = true;
                }
                if matches!(self, Self::Repository | Self::Manifest) && key == "localizations" {
                    fields.insert(key, Value::Null);
                    discarded_duplicates = true;
                    continue;
                }
            }
            fields.insert(key, value);
        }
        // Null is an invalid optional localization map or locale, so presentation
        // discards it. Preserve the existing last-value semantics elsewhere.
        Ok(ParsedValue {
            value: if duplicate {
                Value::Null
            } else {
                Value::Object(fields)
            },
            discarded_duplicates: duplicate || discarded_duplicates,
        })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ParsedValue, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element()? {
            values.push(value);
        }
        Ok(Value::Array(values).into())
    }

    fn visit_str<E>(self, value: &str) -> Result<ParsedValue, E> {
        Ok(Value::from(value).into())
    }

    fn visit_string<E>(self, value: String) -> Result<ParsedValue, E> {
        Ok(Value::from(value).into())
    }

    fn visit_bool<E>(self, value: bool) -> Result<ParsedValue, E> {
        Ok(Value::from(value).into())
    }

    fn visit_i64<E>(self, value: i64) -> Result<ParsedValue, E> {
        Ok(Value::from(value).into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<ParsedValue, E> {
        Ok(Value::from(value).into())
    }

    fn visit_f64<E>(self, value: f64) -> Result<ParsedValue, E> {
        Ok(Value::from(value).into())
    }

    fn visit_unit<E>(self) -> Result<ParsedValue, E> {
        Ok(Value::Null.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_duplicates_invalidate_only_the_optional_localizations() {
        let document = br#"{
            "name": "Original repository",
            "localizations": {"en-US": {"name": "a"}, "en-US": {"name": "b"}},
            "packages": {
                "localizations": {"versions": {"1.0.0": {
                    "name": "localizations",
                    "localizations": {"en-US": {"displayName": "valid"}, "en-GB": {"displayName": "a", "displayName": "b"}}
                }}},
                "com.example.package": {"versions": {"1.0.0": {
                    "name": "com.example.package",
                    "localizations": {},
                    "localizations": {"en-US": {"displayName": "duplicate map"}}
                }}}
            }
        }"#;
        let parsed = parse(document, Scope::Repository).expect("parse published index");
        let index = parsed.value;
        assert_eq!(
            parsed.authority.expect("retained repository evidence")["localizations"]["en-US"]["name"],
            "b"
        );
        assert_eq!(index["name"], "Original repository");
        assert!(index["localizations"].is_null());
        for id in ["localizations", "com.example.package"] {
            let package = &index["packages"][id]["versions"]["1.0.0"];
            assert_eq!(package["name"], id);
            let display = alcomd_application::normalize_package_display_metadata(package)
                .expect("remaining package metadata");
            assert!(display.localizations.is_empty());
        }
    }
}

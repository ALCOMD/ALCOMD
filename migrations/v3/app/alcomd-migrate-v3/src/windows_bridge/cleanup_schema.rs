//! Conservative field audit for source JSON before retiring a v3 profile file.

use std::collections::BTreeMap;
use std::fmt;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde::de::{self, MapAccess, SeqAccess, Visitor};

enum Value {
    Null,
    Bool,
    Number,
    String(String),
    Array(Vec<Self>),
    Object(BTreeMap<String, Self>),
}

// serde_json::Value accepts duplicate object keys by keeping the last value.
// A cleanup decision must see every field in the original document.
impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: de::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        struct ValueVisitor;

        impl<'de> Visitor<'de> for ValueVisitor {
            type Value = Value;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON value without duplicate object keys")
            }

            fn visit_unit<E: de::Error>(self) -> std::result::Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> std::result::Result<Value, E> {
                Ok(Value::Bool)
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> std::result::Result<Value, E> {
                Ok(Value::Number)
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> std::result::Result<Value, E> {
                Ok(Value::Number)
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> std::result::Result<Value, E> {
                Ok(Value::Number)
            }

            fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Value, E> {
                Ok(Value::String(value.to_owned()))
            }

            fn visit_string<E: de::Error>(self, value: String) -> std::result::Result<Value, E> {
                Ok(Value::String(value))
            }

            fn visit_none<E: de::Error>(self) -> std::result::Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_some<D: de::Deserializer<'de>>(
                self,
                deserializer: D,
            ) -> std::result::Result<Value, D::Error> {
                Value::deserialize(deserializer)
            }

            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut sequence: A,
            ) -> std::result::Result<Value, A::Error> {
                let mut values = Vec::new();
                while let Some(value) = sequence.next_element()? {
                    values.push(value);
                }
                Ok(Value::Array(values))
            }

            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Value, A::Error> {
                let mut values = BTreeMap::new();
                while let Some((key, value)) = map.next_entry()? {
                    if values.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate JSON field"));
                    }
                }
                Ok(Value::Object(values))
            }
        }

        deserializer.deserialize_any(ValueVisitor)
    }
}

/// True only if every field of this exact v3 file is accounted for by profile::read.
/// The caller must independently verify that the parsed data committed to v4.
pub(super) fn fully_understood_json(relative: &str, bytes: &[u8]) -> Result<bool> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    let value: Value = serde_json::from_slice(bytes).context("malformed v3 cleanup JSON")?;
    match relative {
        "settings.json" => settings(&value),
        "config/gui-config.json" => gui(&value),
        "config/theme-config.json" => fields(&value, &["theme"], |key, value| {
            ensure!(key == "theme");
            nullable_string(value)
        }),
        "config/repositories.json" => repositories(&value),
        "config/repository-settings.json" => fields(
            &value,
            &["ignoreOfficialRepository", "ignoreCuratedRepository"],
            |_, value| boolean(value),
        ),
        _ => Ok(false),
    }
}

fn object(value: &Value) -> Result<&BTreeMap<String, Value>> {
    match value {
        Value::Object(fields) => Ok(fields),
        _ => anyhow::bail!("v3 cleanup JSON object has an invalid shape"),
    }
}

fn array(value: &Value) -> Result<&[Value]> {
    match value {
        Value::Array(items) => Ok(items),
        _ => anyhow::bail!("v3 cleanup JSON array has an invalid shape"),
    }
}

fn string(value: &Value) -> Result<&str> {
    match value {
        Value::String(text) => Ok(text),
        _ => anyhow::bail!("v3 cleanup JSON string has an invalid shape"),
    }
}

fn nullable_string(value: &Value) -> Result<bool> {
    if matches!(value, Value::Null) {
        Ok(true)
    } else {
        string(value).map(|_| true)
    }
}

fn boolean(value: &Value) -> Result<bool> {
    ensure!(
        matches!(value, Value::Bool),
        "v3 cleanup JSON boolean has an invalid shape"
    );
    Ok(true)
}

fn list_of_strings(value: &Value) -> Result<bool> {
    for item in array(value)? {
        string(item)?;
    }
    Ok(true)
}

fn fields(
    value: &Value,
    allowed: &[&str],
    mut check: impl FnMut(&str, &Value) -> Result<bool>,
) -> Result<bool> {
    for (key, value) in object(value)? {
        if !allowed.contains(&key.as_str()) || !check(key, value)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn settings(value: &Value) -> Result<bool> {
    const ALLOWED: &[&str] = &[
        "userProjects",
        "unityEditors",
        "userPackageFolders",
        "userRepos",
        "pathToUnityHub",
        "defaultProjectPath",
        "projectBackupPath",
        "showPrereleasePackages",
    ];
    fields(value, ALLOWED, |key, value| match key {
        "userProjects" | "unityEditors" | "userPackageFolders" => list_of_strings(value),
        "userRepos" => {
            for item in array(value)? {
                if !remote_setting(item)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        "pathToUnityHub" | "defaultProjectPath" | "projectBackupPath" => nullable_string(value),
        "showPrereleasePackages" => boolean(value),
        _ => Ok(false),
    })
}

fn remote_setting(value: &Value) -> Result<bool> {
    fields(
        value,
        &["localPath", "url", "id", "name", "headers"],
        |key, value| {
            match key {
                "localPath" => string(value).map(|_| true),
                "url" | "id" | "name" => nullable_string(value),
                "headers" => {
                    for value in object(value)?.values() {
                        string(value)?;
                    }
                    // The JSON alone cannot prove that credential transfer committed.
                    Ok(object(value)?.is_empty())
                }
                _ => Ok(false),
            }
        },
    )
}

fn gui(value: &Value) -> Result<bool> {
    const ALLOWED: &[&str] = &[
        "guiHiddenRepositories",
        "hideLocalUserPackages",
        "fullscreen",
        "language",
        "backupFormat",
        "useAlcomForVccProtocol",
        "defaultUnityArguments",
        "guiAnimation",
        "unityDiscordSharingEnabled",
        "unityDiscordDisplayOptions",
        "favoriteTemplates",
        "lastUsedTemplate",
        "sidebarExtensions",
        "extensions",
    ];
    fields(value, ALLOWED, |key, value| match key {
        "guiHiddenRepositories" | "favoriteTemplates" => {
            list_of_strings(value)?;
            // Entries can refer to repositories or templates that were not imported.
            Ok(array(value)?.is_empty())
        }
        "hideLocalUserPackages" | "fullscreen" | "guiAnimation" => boolean(value),
        "language" => nullable_string(value),
        "backupFormat" => {
            let value = match value {
                Value::Null => return Ok(true),
                _ => string(value)?,
            };
            Ok(matches!(
                value,
                "zip-store" | "zip-best" | "zip-fast" | "default" | ""
            ))
        }
        "useAlcomForVccProtocol" | "unityDiscordSharingEnabled" => {
            if matches!(value, Value::Null) {
                Ok(true)
            } else {
                boolean(value)
            }
        }
        "defaultUnityArguments" => {
            if matches!(value, Value::Null) {
                Ok(true)
            } else {
                list_of_strings(value)
            }
        }
        "unityDiscordDisplayOptions" => {
            if matches!(value, Value::Null) {
                Ok(true)
            } else {
                discord(value)
            }
        }
        "lastUsedTemplate" => {
            nullable_string(value)?;
            Ok(match value {
                Value::Null => true,
                Value::String(text) => text.is_empty(),
                _ => false,
            })
        }
        "sidebarExtensions" => {
            for item in array(value)? {
                if !sidebar_extension(item)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        "extensions" => extensions(value),
        _ => Ok(false),
    })
}

fn discord(value: &Value) -> Result<bool> {
    fields(
        value,
        &["projectName", "unityVersion", "editorCount", "customText"],
        |key, value| {
            if key == "customText" {
                string(value).map(|_| true)
            } else {
                boolean(value)
            }
        },
    )
}

fn sidebar_extension(value: &Value) -> Result<bool> {
    let fields = object(value)?;
    let id = string(
        fields
            .get("id")
            .context("sidebar extension is missing its ID")?,
    )?;
    if !matches!(id, "discord" | "mcp" | "unity-discord-status") {
        return Ok(false);
    }
    self::fields(value, &["id", "enabled", "visible"], |key, value| {
        if key == "id" {
            string(value).map(|_| true)
        } else if matches!(value, Value::Null) {
            Ok(true)
        } else {
            boolean(value)
        }
    })
}

fn extensions(value: &Value) -> Result<bool> {
    for (id, extension) in object(value)? {
        if !matches!(id.as_str(), "discord" | "mcp" | "unity-discord-status") {
            return Ok(false);
        }
        if !fields(extension, &["enabled"], |_, value| {
            if matches!(value, Value::Null) {
                Ok(true)
            } else {
                boolean(value)
            }
        })? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn repositories(value: &Value) -> Result<bool> {
    fields(value, &["displayNames"], |_, value| {
        for value in object(value)?.values() {
            string(value)?;
        }
        // The profile may discard display names with no matching repository ID.
        Ok(object(value)?.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::fully_understood_json;

    #[test]
    fn checks_known_and_unknown_nested_fields() -> anyhow::Result<()> {
        assert!(fully_understood_json(
            "settings.json",
            br#"{"userRepos":[{"localPath":"C:\\repo","headers":{}}]}"#
        )?);
        assert!(!fully_understood_json(
            "settings.json",
            br#"{"userRepos":[{"localPath":"C:\\repo","extra":1}]}"#
        )?);
        assert!(!fully_understood_json(
            "settings.json",
            br#"{"userRepos":[{"localPath":"C:\\repo","headers":{"Authorization":"secret"}}]}"#
        )?);
        assert!(!fully_understood_json(
            "config/gui-config.json",
            br#"{"sidebarExtensions":[{"id":"other","enabled":true}]}"#
        )?);
        assert!(!fully_understood_json(
            "config/gui-config.json",
            br#"{"unityDiscordDisplayOptions":{"customText":"x","future":true}}"#
        )?);
        assert!(fully_understood_json("config/gui-config.json", br#"{"sidebarExtensions":[{"id":"discord","enabled":false}],"unityDiscordDisplayOptions":{"customText":"x"}}"#)?);
        assert!(fully_understood_json(
            "config/gui-config.json",
            br#"{"backupFormat":"default"}"#
        )?);
        assert!(!fully_understood_json(
            "config/repositories.json",
            br#"{"displayNames":{"orphan":"name"}}"#
        )?);
        assert!(fully_understood_json(
            "config/theme-config.json",
            br#"{"theme":"dark"}"#
        )?);
        assert!(!fully_understood_json(
            "config/theme-config.json",
            br#"{"theme":"dark","future":true}"#
        )?);
        assert!(!fully_understood_json("other.json", br#"{}"#)?);
        Ok(())
    }

    #[test]
    fn rejects_malformed_or_duplicate_json() {
        assert!(fully_understood_json("settings.json", b"{").is_err());
        assert!(
            fully_understood_json("settings.json", br#"{"userRepos":[],"userRepos":[]}"#).is_err()
        );
        assert!(
            fully_understood_json(
                "settings.json",
                br#"{"userRepos":[{"localPath":"x","localPath":"y"}]}"#
            )
            .is_err()
        );
    }
}

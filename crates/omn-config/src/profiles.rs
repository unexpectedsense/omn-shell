//! Named effect profiles: a small JSONC library of effect snapshots plus the active profile and
//! the base snapshot used to unapply it. Pure parse/render and in-memory mutations; callers own
//! file IO and the settings worker transaction.

use std::fmt;

use serde_json::{Map, Value, json};

use crate::effects::{Effects, parse_effects};

/// One named snapshot of all surface effects.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectProfile {
    pub name: String,
    pub effects: Effects,
}

/// The whole profile library file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileStore {
    pub active: Option<String>,
    pub base: Option<Effects>,
    pub profiles: Vec<EffectProfile>,
}

/// Profile name and action errors shown inline by the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileError {
    EmptyName,
    TooLong,
    Duplicate,
    NotFound,
    Active,
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("profile name cannot be empty"),
            Self::TooLong => f.write_str("profile name must be 40 characters or fewer"),
            Self::Duplicate => f.write_str("a profile with that name already exists"),
            Self::NotFound => f.write_str("profile not found"),
            Self::Active => f.write_str("unapply the active profile before deleting it"),
        }
    }
}

impl std::error::Error for ProfileError {}

fn surface_json(surface: &crate::effects::SurfaceEffects) -> Value {
    json!({
        "mode": surface.mode.as_str(),
        "opacity": surface.opacity,
        "radius": surface.radius,
        "border": surface.border,
        "blur_sigma": surface.blur_sigma,
        "frost": surface.frost,
    })
}

fn effects_json(effects: &Effects) -> Value {
    json!({
        "bar": surface_json(&effects.bar),
        "popups": surface_json(&effects.popups),
        "dock": surface_json(&effects.dock),
    })
}

fn parse_effects_value(value: &Value, path: &str) -> Result<Effects, String> {
    if !value.is_object() {
        return Err(format!("`{path}` is not an object"));
    }
    let mut wrapper = Map::new();
    wrapper.insert("effects".to_owned(), value.clone());
    let mut warnings = Vec::new();
    let effects = parse_effects(&wrapper, Effects::default(), &mut warnings);
    if !warnings.is_empty() {
        return Err(format!("{path}: {}", warnings.join("; ")));
    }
    Ok(effects)
}

impl ProfileStore {
    /// Parses the JSONC profile library; version 1 is required and entries must be consistent.
    pub fn parse(text: &str) -> Result<Self, String> {
        let normalized = omn_theme::jsonc::normalize(text);
        let value: Value =
            serde_json::from_str(&normalized).map_err(|err| format!("not valid JSON ({err})"))?;
        let Some(object) = value.as_object() else {
            return Err("the profile file top level is not an object".to_owned());
        };
        let version = object.get("version").and_then(Value::as_u64);
        if version != Some(1) {
            return Err("unsupported effect profile version (expected 1)".to_owned());
        }
        let mut store = Self::default();
        let profiles = match object.get("profiles") {
            Some(value) => value
                .as_array()
                .ok_or_else(|| "`profiles` is not an array".to_owned())?,
            None => return Ok(store),
        };
        for entry in profiles {
            let entry = entry
                .as_object()
                .ok_or_else(|| "a profile entry is not an object".to_owned())?;
            let raw_name = entry
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "a profile entry has no name".to_owned())?;
            let name = Self::validate_name(raw_name).map_err(|err| err.to_string())?;
            if store.profiles.iter().any(|p| p.name == name) {
                return Err(format!("duplicate profile `{name}`"));
            }
            let effects_value = entry
                .get("effects")
                .ok_or_else(|| format!("profile `{name}` has no effects"))?;
            let effects = parse_effects_value(effects_value, &format!("profile `{name}`"))?;
            store.profiles.push(EffectProfile { name, effects });
        }
        match object.get("active") {
            None | Some(Value::Null) => {}
            Some(Value::String(raw)) => {
                let name = Self::validate_name(raw).map_err(|err| err.to_string())?;
                if !store.profiles.iter().any(|p| p.name == name) {
                    return Err(format!("active profile `{name}` does not exist"));
                }
                let base_value = object
                    .get("base")
                    .ok_or_else(|| "an active profile requires a base snapshot".to_owned())?;
                let base = parse_effects_value(base_value, "base")?;
                store.active = Some(name);
                store.base = Some(base);
            }
            Some(_) => return Err("`active` is not a string or null".to_owned()),
        }
        Ok(store)
    }

    /// Renders the profile library as pretty JSON with a trailing newline.
    pub fn render(&self) -> String {
        let mut root = Map::new();
        root.insert("version".to_owned(), json!(1));
        root.insert(
            "active".to_owned(),
            match &self.active {
                Some(name) => json!(name),
                None => Value::Null,
            },
        );
        if let Some(base) = &self.base {
            root.insert("base".to_owned(), effects_json(base));
        }
        let profiles: Vec<Value> = self
            .profiles
            .iter()
            .map(|profile| {
                json!({
                    "name": profile.name,
                    "effects": effects_json(&profile.effects),
                })
            })
            .collect();
        root.insert("profiles".to_owned(), Value::Array(profiles));
        let mut text = serde_json::to_string_pretty(&Value::Object(root))
            .expect("profile store serializes");
        text.push('\n');
        text
    }

    /// Trims `raw` and checks it is 1..=40 Unicode scalar values.
    pub fn validate_name(raw: &str) -> Result<String, ProfileError> {
        let name = raw.trim();
        if name.is_empty() {
            return Err(ProfileError::EmptyName);
        }
        if name.chars().count() > 40 {
            return Err(ProfileError::TooLong);
        }
        Ok(name.to_owned())
    }

    pub fn profile(&self, name: &str) -> Option<&Effects> {
        self.profiles
            .iter()
            .find(|profile| profile.name == name)
            .map(|profile| &profile.effects)
    }

    /// Adds a new profile; names are trimmed and duplicates are rejected.
    pub fn add_profile(&mut self, raw_name: &str, effects: Effects) -> Result<String, ProfileError> {
        let name = Self::validate_name(raw_name)?;
        if self.profiles.iter().any(|profile| profile.name == name) {
            return Err(ProfileError::Duplicate);
        }
        self.profiles.push(EffectProfile {
            name: name.clone(),
            effects,
        });
        Ok(name)
    }

    pub fn update_profile(&mut self, name: &str, effects: Effects) -> Result<(), ProfileError> {
        let Some(profile) = self.profiles.iter_mut().find(|profile| profile.name == name) else {
            return Err(ProfileError::NotFound);
        };
        profile.effects = effects;
        Ok(())
    }

    /// Deletes an inactive profile; deleting the active one is rejected.
    pub fn delete_profile(&mut self, name: &str) -> Result<(), ProfileError> {
        if self.active.as_deref() == Some(name) {
            return Err(ProfileError::Active);
        }
        let Some(position) = self.profiles.iter().position(|profile| profile.name == name) else {
            return Err(ProfileError::NotFound);
        };
        self.profiles.remove(position);
        Ok(())
    }

    /// Applies `name`, capturing the pre-profile state in `base` only on the first apply.
    pub fn apply(&mut self, name: &str, current: Effects) -> Result<Effects, ProfileError> {
        let Some(effects) = self.profile(name).copied() else {
            return Err(ProfileError::NotFound);
        };
        if self.active.is_none() {
            self.base = Some(current);
        }
        self.active = Some(name.to_owned());
        Ok(effects)
    }

    /// Restores the captured base and clears the active profile, if there is one.
    pub fn unapply(&mut self) -> Option<Effects> {
        let base = self.base.take();
        self.active = None;
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{EffectMode, Effects};

    fn effects_with_bar_opacity(opacity: f32) -> Effects {
        let mut effects = Effects::default();
        effects.bar.opacity = opacity;
        effects
    }

    #[test]
    fn names_are_trimmed_and_bounded_by_unicode_scalars() {
        assert_eq!(ProfileStore::validate_name("  Night  "), Ok("Night".into()));
        assert_eq!(
            ProfileStore::validate_name("   "),
            Err(ProfileError::EmptyName)
        );
        assert!(ProfileStore::validate_name(&"é".repeat(40)).is_ok());
        assert_eq!(
            ProfileStore::validate_name(&"é".repeat(41)),
            Err(ProfileError::TooLong)
        );
        assert!(ProfileStore::validate_name(&"a".repeat(40)).is_ok());
        assert_eq!(
            ProfileStore::validate_name(&"a".repeat(41)),
            Err(ProfileError::TooLong)
        );
    }

    #[test]
    fn add_profile_trims_and_rejects_duplicates() {
        let mut store = ProfileStore::default();
        let name = store
            .add_profile("  Night  ", effects_with_bar_opacity(0.6))
            .expect("new profile");
        assert_eq!(name, "Night");
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(
            store.add_profile("Night", Effects::default()),
            Err(ProfileError::Duplicate)
        );
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(store.profile("Night").unwrap().bar.opacity, 0.6);
    }

    #[test]
    fn update_profile_replaces_effects_and_checks_existence() {
        let mut store = ProfileStore::default();
        store
            .add_profile("Night", effects_with_bar_opacity(0.6))
            .unwrap();
        let mut changed = Effects::default();
        changed.bar.mode = EffectMode::Simulated;
        store.update_profile("Night", changed).unwrap();
        assert_eq!(store.profile("Night"), Some(&changed));
        assert_eq!(
            store.update_profile("Missing", changed),
            Err(ProfileError::NotFound)
        );
    }

    #[test]
    fn delete_profile_rejects_active_and_removes_inactive() {
        let mut store = ProfileStore::default();
        store.add_profile("Night", Effects::default()).unwrap();
        store.add_profile("Day", Effects::default()).unwrap();
        let applied = store.apply("Night", Effects::default()).unwrap();
        assert_eq!(applied, Effects::default());
        assert_eq!(
            store.delete_profile("Night"),
            Err(ProfileError::Active)
        );
        store.delete_profile("Day").unwrap();
        assert_eq!(store.profile("Day"), None);
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(
            store.delete_profile("Missing"),
            Err(ProfileError::NotFound)
        );
    }

    #[test]
    fn apply_captures_base_once_and_unapply_restores_it() {
        let mut store = ProfileStore::default();
        let current = effects_with_bar_opacity(0.33);
        let first = effects_with_bar_opacity(0.61);
        let second = effects_with_bar_opacity(0.77);
        store.add_profile("First", first).unwrap();
        store.add_profile("Second", second).unwrap();

        assert_eq!(store.apply("First", current), Ok(first));
        assert_eq!(store.active.as_deref(), Some("First"));
        assert_eq!(store.base, Some(current));

        assert_eq!(store.apply("Second", effects_with_bar_opacity(0.99)), Ok(second));
        assert_eq!(store.active.as_deref(), Some("Second"));
        assert_eq!(store.base, Some(current), "second apply keeps the original base");

        assert_eq!(store.unapply(), Some(current));
        assert_eq!(store.active, None);
        assert_eq!(store.base, None);
        assert_eq!(store.unapply(), None);
    }

    #[test]
    fn apply_unapply_without_active_is_a_noop() {
        let mut store = ProfileStore::default();
        store.add_profile("Night", Effects::default()).unwrap();
        assert_eq!(store.unapply(), None);
        assert_eq!(store.active, None);
        assert_eq!(
            store.apply("Missing", Effects::default()),
            Err(ProfileError::NotFound)
        );
    }

    #[test]
    fn render_and_parse_round_trip_with_jsonc() {
        let mut store = ProfileStore::default();
        let effects = effects_with_bar_opacity(0.61);
        store.add_profile("Night", effects).unwrap();
        store.apply("Night", Effects::default()).unwrap();
        let rendered = store.render();
        assert!(rendered.contains("\"version\": 1"), "{rendered}");
        let parsed = ProfileStore::parse(&rendered).expect("roundtrip");
        assert_eq!(parsed, store);

        let with_comments = format!(
            "// comment\n{{\n  \"version\": 1,\n  \"active\": null,\n  \"profiles\": [\n    {{ \"name\": \"Night\", \"effects\": {{}}, }},\n  ],\n}}"
        );
        let parsed = ProfileStore::parse(&with_comments).expect("JSONC profile store");
        assert_eq!(parsed.active, None);
        assert_eq!(parsed.profiles.len(), 1);
        assert_eq!(parsed.profiles[0].name, "Night");
    }

    #[test]
    fn malformed_stores_are_rejected() {
        assert!(ProfileStore::parse("not json").is_err());
        assert!(ProfileStore::parse(r#"{"version": 2, "profiles": []}"#).is_err());
        assert!(
            ProfileStore::parse(
                r#"{"version": 1, "profiles": [{"name": "A", "effects": {}}, {"name": "A", "effects": {}}]}"#
            )
            .is_err()
        );
        assert!(
            ProfileStore::parse(
                r#"{"version": 1, "active": "Missing", "profiles": []}"#
            )
            .is_err()
        );
        assert!(
            ProfileStore::parse(
                r#"{"version": 1, "active": "A", "profiles": [{"name": "A", "effects": {}}]}"#
            )
            .is_err(),
            "an active profile requires a base snapshot"
        );
    }
}

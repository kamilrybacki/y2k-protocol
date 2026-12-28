//! Public settings for named assistants sharing one GG account.
use std::collections::BTreeSet;
use y2k_protocol_core::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub model: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profiles(Vec<Profile>);

impl Profiles {
    pub fn parse(value: &Value) -> Result<Self, String> {
        let rows = value
            .as_array()
            .filter(|v| (1..=12).contains(&v.len()))
            .ok_or("Ustaw od 1 do 12 botów.")?;
        let mut names = BTreeSet::new();
        let mut profiles = Vec::new();
        for row in rows {
            if !row.as_object().is_some_and(|o| o.len() == 2) {
                return Err("Dozwolone pola to imię i model.".into());
            }
            let name = row["name"].as_str().unwrap_or("").trim();
            let model = row["model"].as_str().unwrap_or("").trim();
            let key = name.to_lowercase();
            check_name(name)?;
            if !names.insert(key) {
                return Err("Każdy bot musi mieć inne imię.".into());
            }
            if !model.starts_with("grok-")
                || !(6..=100).contains(&model.len())
                || !model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
            {
                return Err("Podaj identyfikator modelu z API Groka, np. grok-4.7.".into());
            }
            profiles.push(Profile {
                name: name.into(),
                model: model.into(),
            });
        }
        Ok(Self(profiles))
    }
    pub fn value(&self) -> Value {
        Value::Array(
            self.0
                .iter()
                .map(|p| json!({"name":p.name,"model":p.model}))
                .collect(),
        )
    }
    pub fn list(&self) -> String {
        self.0
            .iter()
            .map(|p| format!("@{}", p.name))
            .collect::<Vec<_>>()
            .join(", ")
    }
    pub fn lookup(&self, name: &str) -> Option<&Profile> {
        let key = name.to_lowercase();
        if key == "grok" {
            return self.0.first();
        }
        self.0.iter().find(|p| p.name.to_lowercase() == key)
    }
}

pub fn check_name(name: &str) -> Result<(), String> {
    let key = name.to_lowercase();
    if !(1..=32).contains(&name.chars().count())
        || !name
            .split('-')
            .all(|part| !part.is_empty() && part.chars().all(char::is_alphabetic))
        || matches!(key.as_str(), "ping" | "grok" | "boty")
    {
        return Err("Podaj imię do 32 liter. Możesz użyć łącznika. Nazwy ping, grok i boty są zarezerwowane.".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_selection_is_per_name() {
        let bots = Profiles::parse(
            &json!([{"name":"Ania","model":"grok-a"},{"name":"Łukasz","model":"grok-b"}]),
        )
        .unwrap();
        assert_eq!(bots.lookup("łUKASZ").unwrap().model, "grok-b");
        assert_eq!(bots.lookup("grok"), bots.lookup("ANIA"));
        assert!(bots.lookup("Anna").is_none());
        assert_eq!(bots.list(), "@Ania, @Łukasz");
        assert_eq!(Profiles::parse(&bots.value()).unwrap(), bots);
    }
    #[test]
    fn reject_ambiguous_names_and_secrets() {
        for v in [
            json!([]),
            json!([{"name":"Ping","model":"grok-a"}]),
            json!([{"name":"@Jan","model":"grok-a"}]),
            json!([{"name":"Jan","model":"https://host"}]),
            json!([{"name":"Jan","model":"grok-a","key":"secret"}]),
            json!([{"name":"Łucja","model":"grok-a"},{"name":"łucja","model":"grok-b"}]),
        ] {
            assert!(Profiles::parse(&v).is_err());
        }
    }
}

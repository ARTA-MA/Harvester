use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttackType {
    #[default]
    SingleEdge,
    AroundTheBase,
}

impl AttackType {
    pub const ALL: [Self; 2] = [Self::SingleEdge, Self::AroundTheBase];

    pub fn label(self) -> &'static str {
        match self {
            Self::SingleEdge => "Single Edge",
            Self::AroundTheBase => "Around the Base",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientAnchor {
    pub point: [i32; 2],
    pub size: [i32; 2],
}

impl ClientAnchor {
    pub fn at_size(self, size: [i32; 2]) -> Option<[i32; 2]> {
        let mut result = [0; 2];
        for i in 0..2 {
            if size[i] <= 0 || !(0..self.size[i]).contains(&self.point[i]) {
                return None;
            }
            // Map pixel centers across a resized client, including a DPI change.
            let center = 2 * i64::from(self.point[i]) + 1;
            result[i] = (center * i64::from(size[i]) / (2 * i64::from(self.size[i]))) as i32;
        }
        Some(result)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub min_gold: i64,
    pub min_elixir: i64,
    pub max_skips: i64,
    pub settle_delay: f64,
    pub stable_span: f64,
    pub stable_timeout: f64,
    pub panel_timeout: f64,
    pub min_skip_interval: f64,
    pub require: String,
    pub auto_attack: bool,
    #[serde(default)]
    pub attack_type: AttackType,
    #[serde(default)]
    pub attack_click_delay_ms: u32,
    pub auto_wall_upgrades: bool,
    pub wall_storage_percent: u8,
    pub stop_on_progress_base: bool,
    pub stay_visible: bool,
    #[serde(default)]
    pub instant_replay: bool,
    pub ocr_backend: String,
    pub window_title: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            min_gold: 1_500_000,
            min_elixir: 1_500_000,
            max_skips: 200,
            settle_delay: 0.0,
            stable_span: 0.0,
            stable_timeout: 2.0,
            panel_timeout: 20.0,
            min_skip_interval: 0.0,
            require: "either".into(),
            auto_attack: false,
            attack_type: AttackType::default(),
            attack_click_delay_ms: 0,
            auto_wall_upgrades: false,
            wall_storage_percent: 90,
            stop_on_progress_base: true,
            stay_visible: false,
            instant_replay: false,
            ocr_backend: "auto".into(),
            window_title: String::new(),
            extra: BTreeMap::new(),
        }
    }
}
impl Config {
    pub const MAX_ATTACK_DELAY_MS: u32 = 5000;
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let mut defaults = serde_json::to_value(Self::default())?;
        {
            let value: Value = serde_json::from_slice(&fs::read(path).context("Read settings")?)
                .context("Malformed config JSON; file left unchanged")?;
            let object = value.as_object().context("Config must be a JSON object")?;
            for (key, value) in object {
                if key != "wall_upgrade_limit" {
                    defaults[key] = value.clone();
                }
            }
            if let Some(regions) = defaults.get_mut("regions").and_then(Value::as_object_mut) {
                regions.remove("next");
                regions.remove("next_client");
                if regions.is_empty() {
                    defaults.as_object_mut().unwrap().remove("regions");
                }
            }
            serde_json::from_value(defaults).context("Invalid setting type")
        }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        fs::write(path, serde_json::to_string_pretty(&self.as_json())?).context("Save config")
    }
    pub fn validate_runtime(&self) -> Result<()> {
        if self.attack_click_delay_ms > Self::MAX_ATTACK_DELAY_MS {
            bail!(
                "Attack delay must be 0 to {} milliseconds",
                Self::MAX_ATTACK_DELAY_MS
            );
        }
        if !(1..=100).contains(&self.wall_storage_percent) {
            bail!("Wall storage threshold must be between 1 and 100 percent");
        }
        for (name, value) in [
            ("settle_delay", self.settle_delay),
            ("stable_span", self.stable_span),
            ("stable_timeout", self.stable_timeout),
            ("min_skip_interval", self.min_skip_interval),
        ] {
            if !value.is_finite() || value < 0.0 {
                bail!("{name} must be finite and nonnegative");
            }
        }
        if !self.panel_timeout.is_finite() || self.panel_timeout <= 0.0 {
            bail!("Loot detection timeout must be a positive number of seconds");
        }
        if !["auto", "cpu", "gpu"].contains(&self.ocr_backend.as_str()) {
            bail!("ocr_backend must be auto, cpu or gpu");
        }
        Ok(())
    }
    pub fn matches(&self, pair: [i64; 2]) -> bool {
        let (g, e) = (pair[0] >= self.min_gold, pair[1] >= self.min_elixir);
        if self.require == "either" {
            g || e
        } else {
            g && e
        }
    }
    pub fn as_json(&self) -> Value {
        serde_json::to_value(self).expect("Serializable config")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_shallow_merge() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p = dir.path().join("config.json");
        let fresh = Config::load(&p)?;
        assert_eq!(fresh.min_gold, 1_500_000);
        assert!(fresh.window_title.is_empty());
        assert_eq!(fresh.panel_timeout, 20.0);
        fs::write(
            &p,
            r#"{"min_gold":2000000,"custom":42,"regions":{"next":[-12,20],"x":3}}"#,
        )?;
        let mut c = Config::load(&p)?;
        assert!(!c.auto_attack && !c.auto_wall_upgrades);
        assert_eq!(c.attack_type, AttackType::SingleEdge);
        assert_eq!(c.wall_storage_percent, 90);
        assert_eq!(c.attack_click_delay_ms, 0);
        assert_eq!(c.panel_timeout, 20.0);
        c.panel_timeout = 4.5;
        assert_eq!(c.min_elixir, 1_500_000);
        assert_eq!(c.extra["regions"], serde_json::json!({"x":3}));
        assert_eq!(c.extra["custom"], 42);
        c.save(&p)?;
        assert_eq!(Config::load(&p)?.panel_timeout, 4.5);
        assert_eq!(Config::load(&p)?.extra["custom"], 42);
        fs::write(&p, "{")?;
        assert!(Config::load(&p).is_err());
        Ok(())
    }
    #[test]
    fn wall_only_runs_without_next_and_both_opt_ins_survive_saving() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.json");
        let mut cfg = Config {
            auto_attack: true,
            auto_wall_upgrades: true,
            wall_storage_percent: 4,
            attack_click_delay_ms: 250,
            attack_type: AttackType::AroundTheBase,
            ..Config::default()
        };
        cfg.save(&path)?;
        let saved = Config::load(&path)?;
        assert!(saved.auto_attack && saved.auto_wall_upgrades);
        assert_eq!(saved.attack_type, AttackType::AroundTheBase);
        assert_eq!(saved.as_json()["attack_type"], "around_the_base");
        assert_eq!(saved.wall_storage_percent, 4);
        assert_eq!(saved.attack_click_delay_ms, 250);
        cfg.wall_storage_percent = 0;
        assert!(cfg.validate_runtime().is_err());
        Ok(())
    }
    #[test]
    fn detection_timeout_requires_positive_finite_seconds() {
        for panel_timeout in [0.0, -1.0, f64::INFINITY, f64::NAN] {
            let cfg = Config {
                panel_timeout,
                ..Config::default()
            };
            assert!(cfg.validate_runtime().is_err());
        }
    }
    #[test]
    fn threshold_semantics() {
        let mut c = Config::default();
        assert!(c.matches([1_500_000, 0]));
        c.require = "both".into();
        assert!(!c.matches([1_500_000, 0]));
        assert!(c.matches([1_500_000, 1_500_000]));
    }
}

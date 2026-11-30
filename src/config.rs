use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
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

#[derive(Clone, Copy, Debug)]
pub struct Calibration {
    pub screen: [i32; 2],
    pub client: ClientAnchor,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Regions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<[i32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_client: Option<ClientAnchor>,
    #[serde(skip)]
    pub next_present: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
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
    pub ocr_backend: String,
    pub window_title: String,
    pub regions: Regions,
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
            ocr_backend: "auto".into(),
            window_title: String::new(),
            regions: Regions {
                next: None,
                next_client: None,
                next_present: true,
                extra: BTreeMap::new(),
            },
            extra: BTreeMap::new(),
        }
    }
}
impl Config {
    pub const MAX_ATTACK_DELAY_MS: u32 = 5000;
    pub fn needs_next(&self) -> bool {
        self.auto_attack || !self.auto_wall_upgrades
    }
    pub fn needs_calibration(&self) -> bool {
        self.needs_next() && self.regions.next.is_none() && self.regions.next_client.is_none()
    }
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let mut defaults = serde_json::to_value(Self::default())?;
        {
            let value: Value = serde_json::from_slice(&fs::read(path).context("Read settings")?)
                .context("Malformed config JSON; file left unchanged")?;
            let object = value.as_object().context("Config must be a JSON object")?;
            let regions_next_present = object
                .get("regions")
                .map(|r| r.as_object().is_some_and(|v| v.contains_key("next")))
                .unwrap_or(true);
            for (key, value) in object {
                if key != "wall_upgrade_limit" {
                    defaults[key] = value.clone();
                }
            }
            let mut cfg: Self = serde_json::from_value(defaults)
                .context("Invalid setting type or incomplete regions object")?;
            cfg.regions.next_present = regions_next_present;
            Ok(cfg)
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
    pub fn record_next(&mut self, point: [i32; 2]) {
        self.regions = Regions {
            next: Some(point),
            next_client: None,
            next_present: true,
            extra: BTreeMap::new(),
        };
    }
    pub fn record_calibration(&mut self, calibration: Calibration) {
        self.regions.next = Some(calibration.screen);
        self.regions.next_present = true;
        self.regions.next_client = Some(calibration.client);
    }
    pub fn as_json(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or(json!(null));
        if self.regions.next_present && self.regions.next.is_none() {
            value["regions"]["next"] = Value::Null;
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibration_roundtrip_and_dpi_scaling() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.json");
        let mut cfg = Config::default();
        cfg.regions.extra.insert("other".into(), json!(7));
        let client = ClientAnchor {
            point: [1798, 830],
            size: [1920, 1080],
        };
        cfg.record_calibration(Calibration {
            screen: [-122, 830],
            client,
        });
        cfg.save(&path)?;
        let saved = Config::load(&path)?;
        assert_eq!(saved.regions.next, Some([-122, 830]));
        assert_eq!(saved.regions.next_client, Some(client));
        assert_eq!(saved.regions.extra["other"], 7);
        assert_eq!(client.at_size([1920, 1080]), Some([1798, 830]));
        assert_eq!(client.at_size([2880, 1620]), Some([2697, 1245]));
        assert!(client.at_size([0, 1080]).is_none());
        assert!(
            ClientAnchor {
                point: [1920, 0],
                size: [1920, 1080]
            }
            .at_size([1920, 1080])
            .is_none()
        );
        Ok(())
    }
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
        assert!(!c.auto_attack && !c.auto_wall_upgrades && c.needs_next());
        assert_eq!(c.attack_type, AttackType::SingleEdge);
        assert_eq!(c.wall_storage_percent, 90);
        assert_eq!(c.attack_click_delay_ms, 0);
        assert_eq!(c.panel_timeout, 20.0);
        c.panel_timeout = 4.5;
        assert_eq!(c.min_elixir, 1_500_000);
        assert_eq!(c.regions.next, Some([-12, 20]));
        assert_eq!(c.extra["custom"], 42);
        c.save(&p)?;
        assert_eq!(Config::load(&p)?.panel_timeout, 4.5);
        assert_eq!(Config::load(&p)?.extra["custom"], 42);
        c.record_next([5, 7]);
        assert!(c.regions.extra.is_empty());
        fs::write(&p, "{")?;
        assert!(Config::load(&p).is_err());
        Ok(())
    }
    #[test]
    fn wall_only_runs_without_next_and_both_opt_ins_survive_saving() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.json");
        let mut cfg = Config::default();
        for (attack, walls, needs_next) in [
            (false, false, true),
            (false, true, false),
            (true, false, true),
            (true, true, true),
        ] {
            cfg.auto_attack = attack;
            cfg.auto_wall_upgrades = walls;
            assert_eq!(cfg.needs_calibration(), needs_next);
        }
        cfg.wall_storage_percent = 4;
        cfg.attack_click_delay_ms = 250;
        cfg.attack_type = AttackType::AroundTheBase;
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

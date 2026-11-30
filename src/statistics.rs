use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statistics {
    pub gold: i64,
    pub elixir: i64,
    pub dark_elixir: i64,
    pub attacks: i64,
    pub active_ms: u64,
    #[serde(default)]
    pub unreadable_attacks: i64,
}

#[derive(Clone, Debug)]
pub struct StatsStore(PathBuf);

impl StatsStore {
    pub fn beside(config: &Path) -> Self {
        Self(config.with_file_name("statistics.json"))
    }
    pub fn load(&self) -> Result<Statistics> {
        match fs::read(&self.0) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("Could not read saved statistics"),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Statistics::default()),
            Err(e) => Err(e).context("Read statistics file"),
        }
    }
    pub(crate) fn add_runtime(&self, ms: u64) -> Result<Statistics> {
        self.update(|s| {
            s.active_ms = s.active_ms.checked_add(ms).context("Runtime overflow")?;
            Ok(())
        })
    }
    pub(crate) fn record_battle(&self, reward: Option<[i64; 3]>) -> Result<Statistics> {
        self.update(|totals| {
            totals.attacks = totals
                .attacks
                .checked_add(1)
                .context("Attack count overflow")?;
            if let Some([g, e, d]) = reward {
                ensure!(g >= 0 && e >= 0 && d >= 0, "Invalid battle reward");
                totals.gold = totals.gold.checked_add(g).context("Gold total overflow")?;
                totals.elixir = totals
                    .elixir
                    .checked_add(e)
                    .context("Elixir total overflow")?;
                totals.dark_elixir = totals
                    .dark_elixir
                    .checked_add(d)
                    .context("Dark elixir total overflow")?;
            } else {
                totals.unreadable_attacks += 1;
            }
            Ok(())
        })
    }
    fn update(&self, change: impl FnOnce(&mut Statistics) -> Result<()>) -> Result<Statistics> {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.with_extension("lock"))
            .context("Open statistics lock")?;
        lock.lock().context("Lock statistics")?;
        let mut totals = self.load()?;
        change(&mut totals)?;
        let tmp = self.0.with_extension("tmp");
        let mut file = File::create(&tmp).context("Create statistics update")?;
        file.write_all(&serde_json::to_vec_pretty(&totals)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, &self.0).context("Save lifetime statistics")?;
        Ok(totals)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_updates_survive_reopening_and_preserve_unreadable_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = StatsStore::beside(&dir.path().join("config.json"));
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    store.record_battle(Some([3, 5, 7])).unwrap();
                    store.add_runtime(100).unwrap();
                });
            }
        });
        assert_eq!(
            store.load()?,
            Statistics {
                gold: 12,
                elixir: 20,
                dark_elixir: 28,
                attacks: 4,
                active_ms: 400,
                unreadable_attacks: 0
            }
        );
        let skipped = store.record_battle(None)?;
        assert_eq!(
            (skipped.attacks, skipped.unreadable_attacks, skipped.gold),
            (5, 1, 12)
        );
        fs::write(&store.0, b"broken")?;
        assert!(store.add_runtime(5).is_err());
        assert_eq!(fs::read(&store.0)?, b"broken");
        Ok(())
    }
}

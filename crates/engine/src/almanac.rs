//! What is known about models beside what their servers say: WackCore's list as this build has it, or
//! the newer copy somebody fetched since.
//!
//! models.dev, where the list comes from, only ever hears from this app when a person asks for it,
//! as in WackCode.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use wackcore::catalog::{Catalog, Limits, Listing, SOURCE, bundled_all, download, import_all};

use crate::model::identity;

pub(crate) struct Almanac {
    /// Where the newer copy is kept.
    file: Option<PathBuf>,
    /// Where it is fetched from.
    source: String,
    catalog: Mutex<Option<Arc<Catalog>>>,
}

impl Almanac {
    pub fn new(cache: Option<&Path>, source: Option<String>) -> Self {
        Self {
            file: cache.map(|cache| cache.join("models.json")),
            source: source.unwrap_or_else(|| SOURCE.into()),
            catalog: Mutex::default(),
        }
    }

    /// The first call reads it, which takes longer than anybody should wait for.
    pub fn get(&self) -> Arc<Catalog> {
        let mut catalog = self.catalog.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(catalog.get_or_insert_with(|| {
            let ours = bundled_all();
            let fetched = self.file.as_ref().and_then(|file| std::fs::read_to_string(file).ok());
            match fetched.and_then(|text| Catalog::parse(&text)) {
                // A newer build knows more than what was fetched for an older one.
                Some(fetched) if fetched.captured > ours.captured => Arc::new(fetched),
                _ => ours,
            }
        }))
    }

    /// What is known about a model at an address.
    pub fn lookup(&self, id: &str, address: &str) -> Option<Listing> {
        self.get().lookup(id, address).map(|found| found.listing)
    }

    /// Fetches the newest there is. The error is a sentence, and leaves everything as it was.
    pub async fn renew(self: Arc<Self>) -> Result<(), String> {
        let body = download(&identity(), &self.source, Limits::default()).await?;
        let read = move || {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let catalog = import_all(&identity(), &body, u64::try_from(now.as_millis()).unwrap_or_default())?.catalog;
            // It is only here to be read sooner the next time.
            if let Some(file) = &self.file {
                keep(file, &catalog.to_json());
            }
            *self.catalog.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(catalog));
            Ok(())
        };
        tokio::task::spawn_blocking(read).await.map_err(|_| "The list from models.dev couldn't be read.".to_owned())?
    }
}

/// Writes something down that can be worked out again, so that nothing is lost if it can't be.
pub(crate) fn keep(file: &Path, text: &str) {
    let beside = file.with_extension("writing");
    let _ = file.parent().map(std::fs::create_dir_all);
    if std::fs::write(&beside, text).and_then(|()| std::fs::rename(&beside, file)).is_err() {
        let _ = std::fs::remove_file(&beside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newer_list_is_read() {
        let cache = tempfile::tempdir().unwrap();
        let almanac = || Almanac::new(Some(cache.path()), None);
        let ours = bundled_all();
        assert_eq!(almanac().get().captured, ours.captured);
        let kept = |captured| {
            keep(&cache.path().join("models.json"), &Catalog { captured, ..(*ours).clone() }.to_json());
            almanac().get().captured
        };
        assert_eq!(kept(ours.captured + 1), ours.captured + 1);
        assert_eq!(kept(ours.captured - 1), ours.captured, "one from an older build");
        std::fs::write(cache.path().join("models.json"), "{ torn").unwrap();
        assert_eq!(almanac().get().captured, ours.captured);
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 1, "nothing is left beside it");
    }
}

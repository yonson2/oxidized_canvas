use std::{
    collections::HashSet,
    sync::{Mutex, OnceLock},
};

use uuid::Uuid;

static RUNNING: OnceLock<Mutex<HashSet<Uuid>>> = OnceLock::new();

fn running() -> &'static Mutex<HashSet<Uuid>> {
    RUNNING.get_or_init(|| Mutex::new(HashSet::new()))
}

/// `RegenJob` marks an Art or a Mix as regenerating for as long as it lives.
/// Jobs run inside this process, so the set of running jobs does too.
#[derive(Debug)]
pub struct RegenJob(Uuid);

impl Drop for RegenJob {
    fn drop(&mut self) {
        running()
            .lock()
            .expect("regen jobs poisoned")
            .remove(&self.0);
    }
}

/// marks the item as regenerating, or returns `None` when a job already runs
/// for it
///
/// # Panics
///
/// If the underlying lock is poisoned.
#[must_use]
pub fn start(uuid: Uuid) -> Option<RegenJob> {
    let started = running().lock().expect("regen jobs poisoned").insert(uuid);
    started.then(|| RegenJob(uuid))
}

/// # Panics
///
/// If the underlying lock is poisoned.
#[must_use]
pub fn is_running(uuid: &Uuid) -> bool {
    running()
        .lock()
        .expect("regen jobs poisoned")
        .contains(uuid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_blocks_a_second_one_until_it_is_dropped() {
        let uuid = Uuid::new_v4();

        let job = start(uuid).expect("first job starts");
        assert!(is_running(&uuid));
        assert!(start(uuid).is_none());

        drop(job);
        assert!(!is_running(&uuid));
        assert!(start(uuid).is_some());
    }
}

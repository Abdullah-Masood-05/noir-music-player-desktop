//! The Discover song being loaded or downloaded, and which late results to
//! believe.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::api::Track;

/// A running Play or Download. Dropping it cancels the background work.
pub struct DiscoverAudioJob {
    request: u64,
    /// The row it was started from.
    key: (String, Option<String>, Option<String>),
    pub cancel: Arc<AtomicBool>,
    pub progress: Arc<Mutex<String>>,
    /// Loading to play, as opposed to downloading.
    pub preparing: bool,
}

impl Drop for DiscoverAudioJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn row_key(track: &Track) -> (String, Option<String>, Option<String>) {
    (
        crate::api::art_key(track),
        track.video_id.clone(),
        track.url.clone(),
    )
}

/// At most one job runs at a time. Each gets its own number and cancel flag,
/// so a job that was cancelled or replaced can never change a newer one.
#[derive(Default)]
pub struct DiscoverJobs {
    request: u64,
    job: Option<DiscoverAudioJob>,
}

impl DiscoverJobs {
    /// Cancels whatever is running and starts a job for `track`. Returns the
    /// number to finish it with, its cancel flag and its progress text.
    pub fn start(
        &mut self,
        track: &Track,
        preparing: bool,
    ) -> (u64, Arc<AtomicBool>, Arc<Mutex<String>>) {
        self.request = self.request.wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new("Starting...".to_owned()));
        self.job = Some(DiscoverAudioJob {
            request: self.request,
            key: row_key(track),
            cancel: cancel.clone(),
            progress: progress.clone(),
            preparing,
        });
        (self.request, cancel, progress)
    }

    /// Cancels the running job without waiting for it; false if there is none.
    pub fn cancel(&mut self) -> bool {
        self.job.take().is_some()
    }

    /// Whether the result of job `request` is still wanted. It is wanted once.
    pub fn finish(&mut self, request: u64) -> bool {
        let wanted = self.job.as_ref().is_some_and(|job| job.request == request);
        if wanted {
            self.job = None;
        }
        wanted
    }

    pub fn current(&self) -> Option<&DiscoverAudioJob> {
        self.job.as_ref()
    }

    /// Whether the running job was started from `track`'s row.
    pub fn is_for(&self, track: &Track) -> bool {
        self.job
            .as_ref()
            .is_some_and(|job| job.key == row_key(track))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str) -> Track {
        Track {
            name: name.into(),
            artist: "Artist".into(),
            ..Default::default()
        }
    }

    #[test]
    fn cancelling_flags_the_job_and_drops_its_late_result() {
        let mut jobs = DiscoverJobs::default();
        assert!(!jobs.cancel());
        let (request, cancel, _) = jobs.start(&song("One"), true);
        assert!(jobs.is_for(&song("One")));
        assert!(!jobs.is_for(&song("Two")));
        assert!(jobs.cancel());
        assert!(cancel.load(Ordering::Relaxed));
        assert!(jobs.current().is_none());
        assert!(!jobs.finish(request));
    }

    #[test]
    fn a_cancelled_job_cannot_touch_a_newer_one_for_the_same_song() {
        let mut jobs = DiscoverJobs::default();
        let (old, old_cancel, old_progress) = jobs.start(&song("One"), true);
        jobs.cancel();
        let (new, new_cancel, new_progress) = jobs.start(&song("One"), true);
        assert!(old_cancel.load(Ordering::Relaxed));
        assert!(!new_cancel.load(Ordering::Relaxed));
        assert!(!Arc::ptr_eq(&old_progress, &new_progress));
        assert!(!jobs.finish(old));
        assert!(jobs.is_for(&song("One")));
        assert!(jobs.finish(new));
        assert!(!jobs.finish(new));
    }

    #[test]
    fn starting_another_song_cancels_the_one_before() {
        let mut jobs = DiscoverJobs::default();
        let (old, old_cancel, _) = jobs.start(&song("One"), false);
        jobs.start(&song("Two"), false);
        assert!(old_cancel.load(Ordering::Relaxed));
        assert!(!jobs.finish(old));
        assert!(jobs.is_for(&song("Two")));
    }
}

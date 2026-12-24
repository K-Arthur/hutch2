//! Bounded worker dispatch for the media render queue.

use std::sync::Arc;
use std::thread;
use std::time::Instant;

use crate::json::Json;
use crate::media::MediaService;
use crate::media::jobs::lock;
use crate::media::runner;
use crate::media::sweep;

impl MediaService {
    pub(crate) fn dispatch_next(self: &Arc<Self>) {
        let max_jobs = match self.config() {
            Ok(config) => config.max_jobs,
            Err(_) => return,
        };
        loop {
            let Some((job_id, spec)) = self.next_job_to_launch(max_jobs) else {
                return;
            };
            self.spawn_worker(job_id, spec);
        }
    }

    fn next_job_to_launch(&self, max_jobs: usize) -> Option<(String, Json)> {
        let mut inner = lock(&self.inner);
        if inner.shutting_down || inner.running >= max_jobs {
            return None;
        }
        while let Some(job_id) = inner.queue.pop_front() {
            let ready = inner
                .jobs
                .get(&job_id)
                .is_some_and(|job| job.state == "queued");
            if !ready {
                continue;
            }
            let crate::media::Inner { jobs, running, .. } = &mut *inner;
            let job = jobs.get_mut(&job_id)?;
            *running += 1;
            job.started_at = Some(crate::time::now_rfc3339());
            job.started_instant = Some(Instant::now());
            return Some((job_id, job.spec.clone()));
        }
        None
    }

    fn spawn_worker(self: &Arc<Self>, job_id: String, spec: Json) {
        let config = match self.config() {
            Ok(config) => config.clone(),
            Err(error) => {
                self.fail_worker_start(&job_id, &error.1, &error.2);
                return;
            }
        };
        let Some(host_bin) = config.resolve_host_bin(&self.app_data) else {
            self.fail_worker_start(
                &job_id,
                "media_host_missing",
                "the hutch-media host binary was not found",
            );
            return;
        };
        let timeout_ms = config.timeout_ms;
        let no_progress_ms = config.no_progress_timeout_ms;
        self.claim_scratch(&job_id, &spec);
        let service = Arc::clone(self);
        let id = job_id.clone();
        let handle = thread::spawn(move || {
            let terminal = runner::run_render_job(
                Arc::clone(&service),
                id.clone(),
                spec,
                host_bin,
                config,
                timeout_ms,
                no_progress_ms,
            );
            service.finish_job(&id, &terminal);
        });
        let mut handles = lock(&self.handles);
        handles.retain(|(_, handle)| !handle.is_finished());
        handles.push((job_id, handle));
    }

    /// Journal the scratch dir and temp output before the host can write them,
    /// so a crash leaves enough for the next start to clean up.
    fn claim_scratch(&self, job_id: &str, spec: &Json) {
        let field = |name: &str| {
            spec.get(name)
                .and_then(Json::as_str)
                .map(std::path::Path::new)
        };
        let (Some(temp_dir), Some(temp_output)) = (field("temp_dir"), field("output_path")) else {
            return;
        };
        if let Err(error) = sweep::claim(temp_dir, temp_output) {
            self.log_media(&format!(
                "media {job_id}: scratch journal not written: {error}"
            ));
        }
    }

    fn fail_worker_start(self: &Arc<Self>, job_id: &str, code: &str, message: &str) {
        let terminal = Json::object(vec![
            ("ev", Json::string("terminal")),
            ("state", Json::string("failed")),
            (
                "error",
                Json::object(vec![
                    ("code", Json::string(code)),
                    ("message", Json::string(message)),
                    ("retryable", Json::from(false)),
                ]),
            ),
            ("verification", Json::Null),
            ("artifacts", Json::Array(Vec::new())),
            ("fallbacks", Json::Array(Vec::new())),
            ("elapsed_ms", Json::from(0)),
            ("summary", Json::Null),
        ]);
        let service = Arc::clone(self);
        let id = job_id.to_string();
        thread::spawn(move || service.finish_job(&id, &terminal));
    }
}

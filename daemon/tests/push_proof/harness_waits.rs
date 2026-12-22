use std::time::{Duration, Instant};

use hutch_daemon::json::Json;

use crate::harness::Harness;

impl Harness {
    pub fn wait_for_pending(&self, run_id: Option<&str>) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let approvals = self.get_ok("/v1/approvals?state=pending");
            let found = approvals.as_array().and_then(|items| {
                items.iter().find(|item| {
                    run_id.is_none_or(|wanted| {
                        item.get("run_id").and_then(Json::as_str) == Some(wanted)
                    })
                })
            });
            if let Some(approval) = found {
                return approval.clone();
            }
            if Instant::now() >= deadline {
                panic!("no pending approval appeared");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn wait_for_fcm_sends(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.transport.fcm_count() < count {
            if Instant::now() >= deadline {
                panic!(
                    "expected {count} FCM sends, saw {}",
                    self.transport.fcm_count()
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

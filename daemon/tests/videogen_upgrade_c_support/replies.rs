#![allow(dead_code)]

use hutch_daemon::json::Json;

use super::MockReply;

pub fn xai_submitted(id: &str, seed: Option<u64>) -> MockReply {
    let mut fields = vec![("request_id", Json::string(id))];
    if let Some(s) = seed {
        fields.push(("seed", Json::from(s)));
    }
    MockReply::json(202, Json::object(fields))
}

pub fn xai_running(progress: Option<f64>) -> MockReply {
    let mut fields = vec![("status", Json::string("running"))];
    if let Some(p) = progress {
        fields.push(("progress", Json::from(p)));
    }
    MockReply::json(200, Json::object(fields))
}

pub fn xai_completed(url: &str, w: u64, h: u64, sha: Option<&str>, seed: Option<u64>) -> MockReply {
    let mut vid = vec![
        ("url", Json::string(url)),
        ("width", Json::from(w)),
        ("height", Json::from(h)),
        ("duration", Json::from(5.0)),
    ];
    if let Some(digest) = sha {
        vid.push(("sha256", Json::string(digest)));
    }
    let mut body = vec![
        ("status", Json::string("completed")),
        ("video", Json::object(vid)),
    ];
    if let Some(s) = seed {
        body.push(("seed", Json::from(s)));
    }
    MockReply::json(200, Json::object(body))
}

pub fn cancelled_ok() -> MockReply {
    MockReply::json(200, Json::object(vec![("cancelled", Json::from(true))]))
}

pub fn meta_completed(url: &str, sha: &str) -> MockReply {
    let output = Json::object(vec![
        ("video_url", Json::string(url)),
        ("sha256", Json::string(sha)),
    ]);
    let body = Json::object(vec![
        ("status", Json::string("succeeded")),
        ("output", output),
    ]);
    MockReply::json(200, body)
}

pub fn tiktok_creator_info() -> MockReply {
    let data = Json::object(vec![("creator_username", Json::string("hutch"))]);
    MockReply::json(200, Json::object(vec![("data", data)]))
}

pub fn tiktok_init(publish_id: &str, upload_url: &str) -> MockReply {
    let data = Json::object(vec![
        ("publish_id", Json::string(publish_id)),
        ("upload_url", Json::string(upload_url)),
    ]);
    MockReply::json(200, Json::object(vec![("data", data)]))
}

pub fn tiktok_done() -> MockReply {
    let data = Json::object(vec![("status", Json::string("PUBLISH_COMPLETE"))]);
    MockReply::json(200, Json::object(vec![("data", data)]))
}

pub fn xai_req(prompt: &str, resolution: Option<&str>, run_id: Option<&str>) -> Json {
    let mut fields = vec![
        ("adapter", Json::string("xai")),
        ("mode", Json::string("text_to_video")),
        ("prompt", Json::string(prompt)),
    ];
    if let Some(res) = resolution {
        fields.push(("resolution", Json::string(res)));
    }
    if let Some(rid) = run_id {
        fields.push(("run_id", Json::string(rid)));
    }
    Json::object(fields)
}

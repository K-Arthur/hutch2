//! OTIO export/import route and tool handling.

use crate::json::Json;
use crate::media::util::{as_object, bad_request, optional_string, reject_unknown, set};
use crate::media::{MediaService, RouteError, project, validate};

impl MediaService {
    pub fn otio_export(&self, project_id: &str) -> Result<Json, RouteError> {
        let doc = project::load_project(&self.app_data, project_id)?;
        self.host_call(
            "otio",
            vec![
                ("direction".to_string(), Json::string("export")),
                ("project".to_string(), doc),
            ],
            60_000,
        )
    }

    pub fn import_otio(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, &["otio", "project_id"], "otio import request")?;
        let otio = body
            .get("otio")
            .ok_or_else(|| bad_request("invalid_otio", "otio document is required"))?
            .clone();
        as_object(&otio, "otio")?;
        let project_id = match optional_string(body, "project_id", "otio import request")? {
            Some(id) => {
                if !validate::valid_id(&id) {
                    return Err(bad_request("invalid_project_id", "project_id is malformed"));
                }
                id
            }
            None => project::generate_project_id(),
        };
        let mut doc = self.host_call(
            "otio",
            vec![
                ("direction".to_string(), Json::string("import")),
                ("otio".to_string(), otio),
                ("project_id".to_string(), Json::string(&project_id)),
            ],
            60_000,
        )?;
        validate::validate_project(&doc, "project")?;
        set(&mut doc, "project_id", Json::string(&project_id));
        project::create_project(&self.app_data, &doc)
    }
}

//! Device enumeration and selection routes.

use crate::json::Json;
use crate::voice::RouteError;

use super::super::devices::{self, DeviceSelection};
use super::super::host;
use super::{VoiceService, lock, synthetic_env};

impl VoiceService {
    pub(super) fn current_selection(&self) -> DeviceSelection {
        let mut inner = lock(&self.inner);
        if inner.selection.is_none() {
            inner.selection = Some(devices::load_selection(&self.app_data));
        }
        inner.selection.clone().unwrap_or_default()
    }

    pub fn list_devices(&self) -> Result<Json, RouteError> {
        let binary = host::resolve_binary(&self.app_data).ok_or_else(|| {
            (
                503,
                "voice_engine_missing".to_string(),
                "the hutch-voice host binary was not found".to_string(),
            )
        })?;
        let selection = self.current_selection();
        let list = devices::list_devices(&binary, &self.app_data, synthetic_env())?;
        let Json::Object(mut entries) = list else {
            return Ok(list);
        };
        entries.push(("selected".to_string(), selection.to_json()));
        Ok(Json::Object(entries))
    }

    pub fn select_devices(&self, selection: DeviceSelection) -> Result<Json, RouteError> {
        devices::save_selection(&self.app_data, &selection)
            .map_err(|error| (500, "voice_preferences_failed".to_string(), error))?;
        let mut inner = lock(&self.inner);
        inner.selection = Some(selection.clone());
        Ok(selection.to_json())
    }
}

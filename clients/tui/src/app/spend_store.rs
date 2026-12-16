use crate::app::App;
use crate::model::SpendSummary;
use crate::work::routines::load_store_records;
use crate::work::spend::compute_spend_with_store;

impl App {
    pub fn refresh_spend_store_records(&mut self) {
        match load_store_records(&self.app_data) {
            Ok(records) => self.work.spend_store_records = records,
            Err(_) => self.work.spend_store_records.clear(),
        }
    }

    pub fn spend_view_from_store(&self) -> crate::work::spend::SpendView {
        compute_spend_with_store(
            &self.runs,
            &self.work.details,
            self.caps.as_ref(),
            &crate::api::today_utc(),
            &self.work.spend_store_records,
        )
    }

    pub fn spend_summary_from_store(&self) -> SpendSummary {
        let view = self.spend_view_from_store();
        SpendSummary {
            today_usd: if view.today.known {
                view.today.amount_usd
            } else {
                None
            },
            today_unknown: !view.today.known,
            day_cap_usd: view.day_cap_usd,
            cost_records: view.today.records,
            unpriced_records: view.today.unpriced_records,
        }
    }
}

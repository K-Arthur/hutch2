mod keys;
mod private;
mod public;
mod support;

use crate::app::App;
use crate::transcript::Item;

pub(crate) use private::PrivateTimelineCache;
pub(crate) use public::PublicTimelineCache;

impl App {
    pub fn with_timeline<R>(&self, f: impl FnOnce(&[Item]) -> R) -> R {
        self.with_timeline_meta(|items, _, _| f(items))
    }

    pub fn with_timeline_meta<R>(
        &self,
        f: impl FnOnce(&[Item], Option<usize>, Option<f64>) -> R,
    ) -> R {
        {
            let mut cache = self.timeline_cache.borrow_mut();
            cache.ensure(self);
        }
        let cache = self.timeline_cache.borrow();
        f(cache.items(), cache.last_tool(), cache.cost_value())
    }

    pub(crate) fn transcribed_run_cost(&self, private: bool) -> Option<f64> {
        if private {
            if let Ok(cache) = self.private_timeline_cache.try_borrow()
                && cache.is_current(self)
            {
                return cache.cost_value();
            }
            let mut cache = self.private_timeline_cache.borrow_mut();
            cache.ensure(self);
            return cache.cost_value();
        }
        if let Ok(cache) = self.timeline_cache.try_borrow()
            && cache.is_current(self)
        {
            return cache.cost_value();
        }
        let mut cache = self.timeline_cache.borrow_mut();
        cache.ensure(self);
        cache.cost_value()
    }

    pub fn pending_questions(&self) -> Vec<crate::work::question::QuestionCard> {
        if let Ok(cache) = self.timeline_cache.try_borrow()
            && cache.is_current(self)
        {
            return cache.pending_questions().to_vec();
        }
        {
            let mut cache = self.timeline_cache.borrow_mut();
            cache.ensure(self);
        }
        self.timeline_cache.borrow().pending_questions().to_vec()
    }

    pub fn with_private_timeline<R>(&self, f: impl FnOnce(&[Item]) -> R) -> R {
        self.with_private_timeline_meta(|items, _, _| f(items))
    }

    pub fn with_private_timeline_meta<R>(
        &self,
        f: impl FnOnce(&[Item], Option<usize>, Option<f64>) -> R,
    ) -> R {
        {
            let mut cache = self.private_timeline_cache.borrow_mut();
            cache.ensure(self);
        }
        let cache = self.private_timeline_cache.borrow();
        f(cache.items(), cache.last_tool(), cache.cost_value())
    }
}

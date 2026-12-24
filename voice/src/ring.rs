//! Bounded FIFO buffers used for pre-roll audio, audio queues and playback.
//! Pushing past capacity drops the oldest item so memory is always bounded.

use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct RingBuffer<T> {
    items: VecDeque<T>,
    capacity: usize,
}

impl<T> RingBuffer<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            items: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn push(&mut self, item: T) {
        if self.capacity == 0 {
            return;
        }
        if self.items.len() == self.capacity {
            self.items.pop_front();
        }
        self.items.push_back(item);
    }

    pub fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        for item in items {
            self.push(item);
        }
    }

    pub fn pop(&mut self) -> Option<T> {
        self.items.pop_front()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }

    pub fn to_vec(&self) -> Vec<T>
    where
        T: Clone,
    {
        self.items.iter().cloned().collect()
    }

    pub fn drain_all(&mut self) -> Vec<T> {
        self.items.drain(..).collect()
    }
}

/// A ring of `f32` samples with a fixed sample capacity.
pub type SampleRing = RingBuffer<f32>;

pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples
        .iter()
        .filter(|sample| sample.is_finite())
        .map(|sample| sample * sample)
        .sum();
    (sum / samples.len() as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_ring_drops_oldest_items() {
        let mut ring = RingBuffer::new(3);
        ring.extend([1, 2, 3, 4, 5]);
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.to_vec(), vec![3, 4, 5]);
        assert_eq!(ring.pop(), Some(3));
        assert_eq!(ring.drain_all(), vec![4, 5]);
        assert!(ring.is_empty());
    }

    #[test]
    fn zero_capacity_ring_never_grows() {
        let mut ring = RingBuffer::<f32>::new(0);
        ring.extend([0.1, 0.2]);
        assert!(ring.is_empty());
    }

    #[test]
    fn rms_ignores_non_finite_samples() {
        assert_eq!(rms(&[]), 0.0);
        assert!((rms(&[3.0, 4.0, f32::NAN]) - (25.0_f32 / 3.0).sqrt()).abs() < 1e-5);
    }
}

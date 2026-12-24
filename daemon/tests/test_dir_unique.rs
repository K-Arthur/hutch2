//! `TestDir` is how every integration test gets a private folder. Tests run on
//! parallel threads, so two folders asked for with the same name at the same
//! instant must still be two folders: if they were one, two tests would write
//! into one transcript and each would see the other's records.

#[path = "support/mod.rs"]
mod support;

use std::collections::HashSet;
use std::sync::{Arc, Barrier};

use support::TestDir;

#[test]
fn folders_asked_for_with_the_same_name_at_the_same_instant_are_different_folders() {
    const THREADS: usize = 16;
    for round in 0..500 {
        let barrier = Arc::new(Barrier::new(THREADS));
        let handles: Vec<_> = (0..THREADS)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    TestDir::new("same-name")
                })
            })
            .collect();
        let dirs: Vec<TestDir> = handles
            .into_iter()
            .map(|handle| handle.join().expect("a test thread panicked"))
            .collect();
        let distinct: HashSet<_> = dirs.iter().map(|dir| dir.path().to_path_buf()).collect();
        assert_eq!(
            distinct.len(),
            THREADS,
            "round {round}: two tests were given the same folder"
        );
    }
}

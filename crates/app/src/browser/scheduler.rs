//! Execution permits, independent of tabs' visibility and provider processes.
//! Only the UI thread changes these sets. A waiting turn can either be brand
//! new (no resources yet) or a parked turn ready to receive an answer.
use std::collections::{HashSet, VecDeque};
use webmcp_protocol::TabId;

/// A blocked provider still consumes memory. Bound the total number of extra
/// parked connections even when the user has disabled approval timeouts.
const MAX_PARKED: usize = 8;

#[derive(Default)]
pub(super) struct Scheduler {
    queue: VecDeque<TabId>,
    running: HashSet<TabId>,
    parked: HashSet<TabId>,
}

impl Scheduler {
    pub fn enqueue(&mut self, id: TabId) {
        if !self.running.contains(&id) && !self.queued(id) {
            self.queue.push_back(id);
        }
    }

    pub fn position(&self, id: TabId) -> Option<usize> {
        self.queue.iter().position(|&queued| queued == id)
    }

    pub fn queued(&self, id: TabId) -> bool {
        self.position(id).is_some()
    }

    pub fn executing(&self, id: TabId) -> bool {
        self.running.contains(&id)
    }

    pub fn parked(&self, id: TabId) -> bool {
        self.parked.contains(&id)
    }

    pub fn park(&mut self, id: TabId) -> bool {
        // At the cap a further blocked turn keeps its permit. Never launch
        // unbounded providers just because none of them has an answer yet.
        if self.parked.len() >= MAX_PARKED || !self.running.remove(&id) {
            return false;
        }
        self.parked.insert(id);
        true
    }

    pub fn acquire(&mut self, limit: usize) -> Option<TabId> {
        // Lowering the limit never interrupts existing turns. Let them drain.
        if self.running.len() >= limit {
            return None;
        }
        let id = self.queue.pop_front()?;
        self.parked.remove(&id);
        self.running.insert(id);
        Some(id)
    }

    /// Invalidate a request to resume without losing the parked accounting.
    pub fn unqueue(&mut self, id: TabId) {
        self.queue.retain(|&other| other != id);
    }

    pub fn remove(&mut self, id: TabId) {
        self.running.remove(&id);
        self.parked.remove(&id);
        self.unqueue(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_preserves_arrival_order_across_resumes_and_changed_limits() {
        let mut pool = Scheduler::default();
        for n in 1..=5 {
            pool.enqueue(TabId(n));
        }
        for n in 1..=3 {
            assert_eq!(pool.acquire(3), Some(TabId(n)));
        }
        assert_eq!(pool.acquire(3), None);
        assert_eq!(pool.position(TabId(4)), Some(0));
        assert_eq!(pool.position(TabId(5)), Some(1));
        assert!(pool.park(TabId(1)));
        assert_eq!(pool.acquire(3), Some(TabId(4)));
        pool.enqueue(TabId(1));
        pool.enqueue(TabId(1));
        assert!(pool.parked(TabId(1)));
        pool.remove(TabId(2));
        assert_eq!(pool.acquire(1), None);
        assert_eq!(pool.acquire(3), Some(TabId(5)));
        assert_eq!(pool.acquire(3), None);
        assert_eq!(pool.acquire(4), Some(TabId(1)));
        assert!(pool.executing(TabId(1)));
        assert!(!pool.parked(TabId(1)));
        assert_eq!(pool.acquire(5), None);
    }

    #[test]
    fn new_document_can_pause_a_permit_waiter_twice() {
        let mut pool = Scheduler::default();
        pool.enqueue(TabId(1));
        assert_eq!(pool.acquire(1), Some(TabId(1)));
        assert!(pool.park(TabId(1)));
        pool.enqueue(TabId(1));
        pool.unqueue(TabId(1));
        assert!(pool.parked(TabId(1)));
        assert_eq!(pool.acquire(1), None);
        pool.enqueue(TabId(1));
        assert_eq!(pool.acquire(1), Some(TabId(1)));
        assert!(!pool.parked(TabId(1)));
    }

    #[test]
    fn stop_one_and_stop_all_with_queued_and_parked_work() {
        let mut pool = Scheduler::default();
        for n in 1..=5 {
            pool.enqueue(TabId(n));
        }
        pool.remove(TabId(2));
        assert_eq!(pool.acquire(1), Some(TabId(1)));
        assert!(pool.park(TabId(1)));
        assert_eq!(pool.acquire(1), Some(TabId(3)));
        pool.enqueue(TabId(1));
        for n in 1..=5 {
            pool.remove(TabId(n));
        }
        assert!(pool.running.is_empty() && pool.parked.is_empty());
        assert_eq!(pool.acquire(3), None);
    }

    #[test]
    fn waiting_for_approvals_cannot_spawn_unbounded_processes() {
        let mut pool = Scheduler::default();
        for n in 0..MAX_PARKED + 2 {
            let id = TabId(n as u64);
            pool.enqueue(id);
            if n <= MAX_PARKED {
                assert_eq!(pool.acquire(1), Some(id));
                assert_eq!(pool.park(id), n < MAX_PARKED);
            }
        }
        assert_eq!(pool.acquire(1), None);
        assert_eq!(pool.parked.len(), MAX_PARKED);
        assert_eq!(pool.running.len(), 1);
    }
}

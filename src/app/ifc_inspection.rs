//! At most one running and one latest desired inspection.
#[derive(Clone, Debug)]
pub(crate) struct InspectionTicket<K> {
    pub id: u64,
    pub key: K,
}
#[derive(Clone, Debug)]
pub(crate) struct InspectionQueue<K> {
    next_id: u64,
    active: Option<InspectionTicket<K>>,
    pending: Option<InspectionTicket<K>>,
}
impl<K> Default for InspectionQueue<K> {
    fn default() -> Self {
        Self {
            next_id: 0,
            active: None,
            pending: None,
        }
    }
}
impl<K: Clone + PartialEq> InspectionQueue<K> {
    pub fn active(&self) -> Option<&InspectionTicket<K>> {
        self.active.as_ref()
    }
    pub fn clear_pending(&mut self) {
        self.pending = None;
    }
    /// The boolean authorizes starting work, never merely keeping a desired row.
    pub fn request(&mut self, key: K) -> (InspectionTicket<K>, bool) {
        if let Some(active) = self.active.as_ref().filter(|a| a.key == key) {
            self.pending = None;
            return (active.clone(), false);
        }
        if let Some(pending) = self.pending.as_ref().filter(|p| p.key == key) {
            return (pending.clone(), false);
        }
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("IFC inspection generation exhausted");
        let ticket = InspectionTicket {
            id: self.next_id,
            key,
        };
        if self.active.is_some() {
            self.pending = Some(ticket.clone());
            (ticket, false)
        } else {
            self.active = Some(ticket.clone());
            (ticket, true)
        }
    }
    /// Only completion of the exact running work can release the latest waiter.
    pub fn finish(&mut self, id: u64) -> Option<InspectionTicket<K>> {
        if self.active.as_ref().is_none_or(|a| a.id != id) {
            return None;
        }
        self.active = self.pending.take();
        self.active.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_selection_joins_running_inspection_and_replaces_only_latest_waiter() {
        let mut queue = InspectionQueue::default();
        let (a, start) = queue.request("a");
        assert!(start);
        let (again, start) = queue.request("a");
        assert!(!start);
        assert_eq!(a.id, again.id);
        let (_, start) = queue.request("b");
        assert!(!start);
        let (c, start) = queue.request("c");
        assert!(!start);
        assert_eq!(queue.active().unwrap().key, "a");
        let next = queue.finish(a.id).unwrap();
        assert_eq!(next.id, c.id);
        assert_eq!(next.key, "c");
        assert!(queue.finish(a.id).is_none());
        assert_eq!(queue.active().unwrap().key, "c");
        assert!(queue.finish(c.id).is_none());
        assert!(queue.active().is_none());
    }
    #[test]
    fn returning_to_the_running_row_discards_an_unstarted_other_row() {
        let mut queue = InspectionQueue::default();
        let (a, _) = queue.request("a");
        queue.request("b");
        let (same, start) = queue.request("a");
        assert!(!start);
        assert_eq!(same.id, a.id);
        assert!(queue.finish(a.id).is_none());
        assert!(queue.active().is_none());
    }
    #[test]
    fn deselection_can_discard_pending_work_without_claiming_running_work_stopped() {
        let mut queue = InspectionQueue::default();
        let (a, _) = queue.request("a");
        queue.request("b");
        queue.clear_pending();
        assert_eq!(queue.active().unwrap().id, a.id);
        assert!(queue.finish(a.id).is_none());
    }
}

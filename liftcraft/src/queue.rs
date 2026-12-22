//! Cola de solicitudes de un ascensor: por orden de llegada, sin duplicados y con límite.
use std::collections::VecDeque;

/// Solicitudes pendientes como máximo.
pub const QUEUE_LIMIT: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    /// Niveles de plataforma (Y) pedidos, el primero es el siguiente.
    items: VecDeque<i32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Push {
    Added,
    /// Ya estaba pedida: no se duplica.
    Duplicate,
    /// La cola está llena.
    Full,
}

impl Queue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, y: i32) -> Push {
        if self.items.contains(&y) {
            return Push::Duplicate;
        }
        if self.items.len() >= QUEUE_LIMIT {
            return Push::Full;
        }
        self.items.push_back(y);
        Push::Added
    }

    pub fn pop(&mut self) -> Option<i32> {
        self.items.pop_front()
    }

    pub fn peek(&self) -> Option<i32> {
        self.items.front().copied()
    }

    pub fn contains(&self, y: i32) -> bool {
        self.items.contains(&y)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Quita una planta pedida (por ejemplo, si se desvincula su panel).
    pub fn remove(&mut self, y: i32) {
        self.items.retain(|v| *v != y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_in_first_out() {
        let mut q = Queue::new();
        assert_eq!(q.push(70), Push::Added);
        assert_eq!(q.push(64), Push::Added);
        assert_eq!(q.push(80), Push::Added);
        assert_eq!(q.pop(), Some(70));
        assert_eq!(q.pop(), Some(64));
        assert_eq!(q.peek(), Some(80));
    }

    #[test]
    fn duplicates_are_ignored() {
        let mut q = Queue::new();
        assert_eq!(q.push(5), Push::Added);
        assert_eq!(q.push(5), Push::Duplicate);
        assert_eq!(q.len(), 1);
        q.pop();
        assert_eq!(q.push(5), Push::Added);
    }

    #[test]
    fn limit_is_enforced() {
        let mut q = Queue::new();
        for i in 0..QUEUE_LIMIT as i32 {
            assert_eq!(q.push(i), Push::Added);
        }
        assert_eq!(q.push(99), Push::Full);
        assert_eq!(q.len(), QUEUE_LIMIT);
        q.remove(3);
        assert_eq!(q.push(99), Push::Added);
    }

    #[test]
    fn empty_queue_pops_nothing() {
        let mut q = Queue::new();
        assert!(q.is_empty());
        assert_eq!(q.pop(), None);
        assert_eq!(q.peek(), None);
    }
}

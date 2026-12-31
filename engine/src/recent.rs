//! The last few things made, by what they were made from, so a slider step only makes what
//! that slider changes.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

pub struct Recent<K, T> {
    held: Mutex<VecDeque<(K, Arc<T>)>>,
    most: usize,
}

impl<K: PartialEq, T> Recent<K, T> {
    pub const fn new(most: usize) -> Self {
        Recent {
            held: Mutex::new(VecDeque::new()),
            most,
        }
    }

    /// What `make` makes of `key`, or made of it lately. `make` runs outside the lock (it may
    /// go parallel: docs/agents/concurrency.md), so two callers at once can both run it.
    pub fn get_or<E>(&self, key: K, make: impl FnOnce(&K) -> Result<T, E>) -> Result<Arc<T>, E> {
        let to_front = |held: &mut VecDeque<(K, Arc<T>)>| {
            let hit = held.iter().position(|(k, _)| *k == key)?;
            let hit = held.remove(hit)?;
            held.push_front(hit);
            Some(held[0].1.clone())
        };
        if let Some(hit) = to_front(&mut self.held.lock().unwrap_or_else(PoisonError::into_inner)) {
            return Ok(hit);
        }
        let made = Arc::new(make(&key)?);
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(hit) = to_front(&mut held) {
            return Ok(hit);
        }
        held.push_front((key, made.clone()));
        held.truncate(self.most);
        Ok(made)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn makes_each_thing_once_until_it_is_pushed_out() {
        let recent = Recent::new(2);
        let made = Cell::new(0);
        let get = |k: i32| {
            let make = |k: &i32| {
                made.set(made.get() + 1);
                Ok::<_, ()>(k * 10)
            };
            *recent.get_or(k, make).unwrap()
        };
        assert_eq!((get(1), get(1), get(2), get(1)), (10, 10, 20, 10));
        assert_eq!(made.get(), 2);
        get(3); // 2 was used longest ago
        get(1);
        assert_eq!(made.get(), 3);
        get(2);
        assert_eq!(made.get(), 4);
        assert_eq!(recent.get_or(9, |_| Err("no")).unwrap_err(), "no");
        assert_eq!(get(9), 90);
    }
}

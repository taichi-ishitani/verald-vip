//! The IDs a master gives its requests, as tue's `tue_id_manager`.

use verald::tb::runtime::Fifo;

/// IDs to take and to give back: [`get`](IdPool::get) takes a free one,
/// waiting while none is, and [`put`](IdPool::put) gives one back. When an
/// ID is given back (at its request's end, its response's, ..) is the
/// user's to decide. The IDs are taken in the order they were given back.
/// Clones share the pool.
#[derive(Clone)]
pub struct IdPool<T = u32> {
    free: Fifo<T>,
}

impl<T> IdPool<T> {
    /// A pool of `ids`, all free: `IdPool::new(0..16)`.
    pub fn new(ids: impl IntoIterator<Item = T>) -> Self {
        let free = Fifo::new();
        for id in ids {
            free.push(id);
        }
        IdPool { free }
    }

    /// Takes a free ID, waiting while none is.
    pub async fn get(&self) -> T {
        self.free.get().await
    }

    /// Takes a free ID, if any.
    pub fn try_get(&self) -> Option<T> {
        self.free.try_get()
    }

    /// Gives `id` back.
    pub fn put(&self, id: T) {
        self.free.push(id);
    }

    /// The free IDs' number.
    pub fn free(&self) -> usize {
        self.free.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    #[test]
    fn ids_are_taken_and_given_back_in_order() {
        let pool = IdPool::new(0..3u32);
        assert_eq!(pool.free(), 3);
        assert_eq!(pool.try_get(), Some(0));
        assert_eq!(pool.try_get(), Some(1));
        pool.put(0);
        assert_eq!(pool.try_get(), Some(2));
        assert_eq!(pool.try_get(), Some(0));
        assert_eq!(pool.try_get(), None);
    }

    #[test]
    fn get_waits_while_none_is_free() {
        let pool = IdPool::new([7u32]);
        let other = pool.clone();
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(pin!(pool.get()).as_mut().poll(&mut cx), Poll::Ready(7));
        let mut waiting = pin!(pool.get());
        assert_eq!(waiting.as_mut().poll(&mut cx), Poll::Pending);
        other.put(7);
        assert_eq!(waiting.as_mut().poll(&mut cx), Poll::Ready(7));
    }
}

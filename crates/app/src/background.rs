//! Hearing back from work done on another thread.
//!
//! A worker hands its result over a channel. If the worker dies before it
//! does (a bug that panics, say), the channel is closed with nothing in it.
//! That has to be told apart from "not finished yet", or the screen would
//! wait for ever.

use std::sync::mpsc::{Receiver, TryRecvError};

/// What a worker has to say so far.
#[derive(Debug, PartialEq, Eq)]
pub enum Polled<T> {
    /// Nothing yet: it is still working, or nothing was started.
    Waiting,
    /// It finished with this.
    Ready(T),
    /// It stopped without a word and never will say anything.
    Lost,
}

/// Checks `pending`, without waiting, for a worker's result.
pub fn poll<T>(pending: Option<&Receiver<T>>) -> Polled<T> {
    let Some(pending) = pending else {
        return Polled::Waiting;
    };
    match pending.try_recv() {
        Ok(result) => Polled::Ready(result),
        Err(TryRecvError::Empty) => Polled::Waiting,
        Err(TryRecvError::Disconnected) => Polled::Lost,
    }
}

/// A channel whose worker has already gone, for tests.
#[cfg(test)]
pub fn lost<T>() -> Receiver<T> {
    let (_, receiver) = std::sync::mpsc::channel();
    receiver
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn a_result_is_ready_even_after_the_worker_has_gone() {
        let (sender, receiver) = mpsc::channel();
        assert_eq!(poll(Some(&receiver)), Polled::<i32>::Waiting);
        sender.send(7).unwrap();
        drop(sender);
        assert_eq!(poll(Some(&receiver)), Polled::Ready(7));
        assert_eq!(poll(Some(&receiver)), Polled::Lost);
    }

    #[test]
    fn nothing_started_is_waiting_and_a_dead_worker_is_lost() {
        assert_eq!(poll::<i32>(None), Polled::Waiting);
        assert_eq!(poll(Some(&lost::<i32>())), Polled::Lost);
    }
}

//! Who has which of the decoder's pictures: the decoder, the player or the display. DJI's libraries tell of them by their
//! address and from threads of their own; here an address is only a number. Without a wait: edge/ keeps it behind a lock.

use crate::out::{INPUTS, PICTURES_MAX};

/// Enlarged ones: on the screen, next, being made, one to spare
pub const LARGE: usize = 4;
const ALL: usize = PICTURES_MAX + LARGE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// The decoder has it. Of an enlarged one: nobody has it
    #[default]
    Free,
    Ready,
    /// The player has it
    Taken,
    OnScreen,
    /// To be given to the decoder again
    Back,
}

#[derive(Clone, Copy, Debug)]
struct Frame {
    address: usize,
    state: State,
    /// Which was ready first, which was shown first
    order: u32,
}

#[derive(Clone, Copy, Debug)]
struct Input {
    address: usize,
    busy: bool,
}

/// The decoder's pictures, and after them the enlarged ones
#[derive(Debug)]
pub struct Pool {
    frames: Vec<Frame>,
    decoders: usize,
    inputs: Vec<Input>,
    next_order: u32,
    pub errors: u32,
}

impl Pool {
    pub const fn new() -> Self {
        Self { frames: Vec::new(), decoders: 0, inputs: Vec::new(), next_order: 0, errors: 0 }
    }

    /// Before the decoder starts
    pub fn fill(&mut self, decoders: &[usize], large: &[usize], inputs: &[usize]) {
        let frame = |address: &usize| Frame { address: *address, state: State::Free, order: 0 };
        self.frames = decoders.iter().chain(large).take(ALL).map(frame).collect();
        self.decoders = decoders.len();
        self.inputs = inputs.iter().take(INPUTS).map(|address| Input { address: *address, busy: false }).collect();
    }

    pub fn find(&self, address: usize) -> Option<usize> {
        self.frames.iter().position(|f| f.address == address)
    }

    fn unused(&self, i: usize) -> State {
        if i < self.decoders {
            State::Back
        } else {
            State::Free
        }
    }

    /// The decoder has read this input
    pub fn emptied(&mut self, address: usize) {
        for input in self.inputs.iter_mut().filter(|i| i.address == address) {
            input.busy = false;
        }
    }

    pub fn has_room(&self) -> bool {
        self.inputs.iter().any(|i| !i.busy)
    }

    pub fn take_input(&mut self) -> Option<usize> {
        let i = self.inputs.iter().position(|i| !i.busy)?;
        self.inputs[i].busy = true;
        Some(i)
    }

    fn new_order(&mut self) -> u32 {
        let order = self.next_order;
        self.next_order = order.wrapping_add(1);
        order
    }

    /// The decoder is done with it. Not `good`: it is empty
    pub fn decoded(&mut self, i: usize, good: bool) {
        let order = self.new_order();
        self.frames[i] = Frame { state: if good { State::Ready } else { State::Back }, order, ..self.frames[i] };
    }

    pub fn set(&mut self, i: usize, state: State) {
        self.frames[i].state = state;
        if state == State::OnScreen {
            self.frames[i].order = self.new_order();
        }
    }

    /// Nobody needs it any more
    pub fn leave(&mut self, i: usize) {
        self.set(i, self.unused(i));
    }

    /// The display is done with this one, and with all it was given before: it does not tell of those it left out
    pub fn shown(&mut self, address: usize) {
        let Some(me) = self.find(address).filter(|me| self.frames[*me].state == State::OnScreen) else { return };
        let order = self.frames[me].order;
        for i in 0..self.frames.len() {
            let f = self.frames[i];
            if f.state == State::OnScreen && (f.order.wrapping_sub(order) as i32) <= 0 {
                self.frames[i].state = self.unused(i);
            }
        }
    }

    /// Of the decoder's
    pub fn first(&self, state: State) -> Option<usize> {
        let there = (0..self.decoders).filter(|i| self.frames[*i].state == state);
        there.reduce(|a, b| if (self.frames[b].order.wrapping_sub(self.frames[a].order) as i32) < 0 { b } else { a })
    }

    pub fn free_large(&self) -> Option<usize> {
        (self.decoders..self.frames.len()).find(|i| self.frames[*i].state == State::Free)
    }
}

impl Default for Pool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> Pool {
        let mut p = Pool::new();
        p.fill(&[10, 11, 12], &[20, 21], &[30, 31]);
        p
    }

    #[test]
    fn inputs_come_back() {
        let mut p = pool();
        assert_eq!((p.take_input(), p.take_input(), p.take_input(), p.has_room()), (Some(0), Some(1), None, false));
        p.emptied(99);
        assert!(!p.has_room());
        p.emptied(31);
        assert_eq!(p.take_input(), Some(1));
    }

    #[test]
    fn the_first_that_was_ready_also_when_the_numbers_begin_again() {
        let mut p = pool();
        p.next_order = u32::MAX;
        for i in [2, 0, 1] {
            p.decoded(i, i != 1);
        }
        assert_eq!((p.first(State::Ready), p.first(State::Back)), (Some(2), Some(1)));
        p.set(2, State::Taken);
        assert_eq!(p.first(State::Ready), Some(0));
    }

    #[test]
    fn what_the_display_left_out_comes_back_too() {
        let mut p = pool();
        for i in [1, 3, 0] {
            p.set(i, State::OnScreen);
        }
        p.shown(20);
        assert_eq!((p.first(State::Back), p.first(State::OnScreen), p.free_large()), (Some(1), Some(0), Some(3)));
        // one that is not on the screen, and none at all
        p.shown(20);
        p.shown(0);
        assert_eq!(p.first(State::OnScreen), Some(0));
    }
}

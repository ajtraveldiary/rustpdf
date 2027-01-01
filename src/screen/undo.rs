//! Something the user changes step by step, and can step back from.

const MAX_STEPS: usize = 50;

#[derive(Default)]
pub struct Undo<T> {
    now: T,
    earlier: Vec<T>,
}

impl<T: PartialEq> Undo<T> {
    pub fn new(now: T) -> Self {
        Self { now, earlier: Vec::new() }
    }

    pub fn now(&self) -> &T {
        &self.now
    }

    /// Makes `new` current. Setting what is there already is not a step.
    pub fn set(&mut self, new: T) {
        if new == self.now {
            return;
        }
        self.earlier.push(std::mem::replace(&mut self.now, new));
        if self.earlier.len() > MAX_STEPS {
            self.earlier.remove(0);
        }
    }

    /// Makes `new` current in place of what is there now, so that undo goes back to what was before that.
    pub fn replace(&mut self, new: T) {
        self.now = new;
    }

    /// Changes what is there now and at every earlier step, so that undo doesn't take it back.
    pub fn change_all(&mut self, change: impl Fn(&T) -> T) {
        self.now = change(&self.now);
        self.earlier = self.earlier.iter().map(change).collect();
    }

    pub fn can_undo(&self) -> bool {
        !self.earlier.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(earlier) = self.earlier.pop() {
            self.now = earlier;
        }
    }
}

/// `items` with the one at `from` moved so that it ends up at `to`.
pub fn moved<T: Clone>(items: &[T], from: usize, to: usize) -> Vec<T> {
    let mut items = items.to_vec();
    if from < items.len() {
        let item = items.remove(from);
        items.insert(to.min(items.len()), item);
    }
    items
}

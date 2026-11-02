//! One inactive sound version; the engine (or explicit desktop demo) owns
//! the active version. No samples, files, globals or timing are owned here.
pub type Context = (usize, usize, usize, String);

pub struct Comparison<T> {
    pub context: Context,
    pub side: char,
    pub other: T,
}
impl<T> Comparison<T> {
    pub fn start(context: Context, current: T) -> Self {
        Self {
            context,
            side: 'B',
            other: current,
        }
    }
    /// Commit only after the existing sound controller accepts the swap.
    pub fn swap(&mut self, current: T) -> T {
        self.side = if self.side == 'A' { 'B' } else { 'A' };
        std::mem::replace(&mut self.other, current)
    }
}

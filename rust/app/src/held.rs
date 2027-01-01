//! The air unit's power and bandwidth, which fpvOS's session has: what it says goes into the rows, and what is chosen there goes to it.

use home_pages::fpvos::held::What;
use home_pages::fpvos::power;

use crate::App;

const FPVOS: &str = "fpvos";

impl App {
    pub(crate) fn held_tick(&mut self) {
        if self.vtx.step(self.now) {
            self.show_held();
        }
    }

    fn show_held(&mut self) {
        let shown = self.vtx.shown();
        self.parts.list.iter_mut().filter(|p| p.id == FPVOS).for_each(|p| p.holds(shown.clone()));
        self.dirty = true;
    }

    /// Which of the two it is. `None`: a setting of Home's or of the part's own
    pub(crate) fn held_by_fpvos(&self, part: usize, key: &str) -> Option<What> {
        self.parts.list.get(part).filter(|p| p.id == FPVOS).and_then(|_| power::what(key))
    }

    /// Over what the rows show. Whether there was something to choose: the row says by itself what became of it
    pub(crate) fn choose_held(&mut self, what: What, value: &str) -> bool {
        let shown = self.parts.find(FPVOS).and_then(|p| p.held.choice(what, value));
        let Some(choice) = shown else { return false };
        self.vtx.choose(choice, self.now);
        self.show_held();
        true
    }
}

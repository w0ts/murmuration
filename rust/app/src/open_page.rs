//! Which service's page the User looks at, for the service itself: `run/home/page` has its name, written again every 2 s.
//! "Screen mirroring to Mac or TV" looks for devices more thoroughly then (os/plugins/airplay/src/tv/near.rs).

use home_pages::home::Place;
use home_pages::notes;
use home_ui::tg;

use crate::App;

const EVERY_MS: i64 = 2000;
const AFTER_TROUBLE_MS: i64 = 30_000;

#[derive(Default)]
pub(crate) struct OpenPage {
    next: i64,
    said: String,
}

impl OpenPage {
    /// Whether it is to be written now
    fn is_due(&mut self, id: &str, now: i64) -> bool {
        let is_due = !id.is_empty() && (id != self.said || now >= self.next);
        if is_due {
            self.next = now + EVERY_MS;
        }
        id.clone_into(&mut self.said);
        is_due
    }
}

impl App {
    /// Every round
    pub(crate) fn open_page_step(&mut self) {
        let is_open = self.place == Place::Service && self.screen.is_some();
        let service = self.core.now.list.get(self.at).filter(|_| is_open);
        let id = service.map_or("", |s| s.id.as_str());
        if !self.open_page.is_due(id, self.now) {
            return;
        }
        if let Err(why) = notes::store(&self.places.root.join("run/home/page"), &format!("{id}\n")) {
            tg::log('W', &format!("run/home/page: {why}"));
            self.open_page.next = self.now + AFTER_TROUBLE_MS;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_said_again_and_again_while_the_page_is_open() {
        let mut page = OpenPage::default();
        assert!(!page.is_due("", 5000));
        assert!(page.is_due("airplaytv", 5000) && !page.is_due("airplaytv", 6000));
        assert!(page.is_due("airplaytv", 7000));
        // another one at once, and the same one after it was closed
        assert!(page.is_due("airplay", 7100) && !page.is_due("", 7200) && page.is_due("airplay", 7300));
    }
}

use angel_plug::feed::{Feed, FeedRules, FeedWorld, Health, LoopFacts, Serving};

impl FeedWorld for super::Shelf {
    fn feed(&mut self, event: Feed<'_>) {
        self.stage.on_feed(event);
    }

    fn health(&mut self, read: &dyn Fn() -> Health) {
        self.stage.note_health(read());
    }

    fn serving(&mut self, read: &dyn Fn() -> Serving) {
        self.stage.note_serving(read());
    }

    fn adventure(&mut self, read: &dyn Fn() -> LoopFacts, _party: u8) {
        self.stage.note_loop_facts(read());
    }

    fn loop_snapshot(&mut self, read: &dyn Fn() -> LoopFacts) {
        self.stage.note_loop_facts(read());
    }
}

impl FeedRules for super::Shelf {}

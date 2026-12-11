use super::Shelf;
use angel_plug::screen::Screen;
use angel_plug::stage::{StageArt, StageFacts, StagePlaces, StageRules, StageWorld};
use ratatui::Frame;
use ratatui::layout::Rect;

impl StageWorld for Shelf {
    fn no_active_work(&self) -> bool {
        self.stage.is_idle_before_first_work()
    }

    fn memory_degraded(&self) -> bool {
        self.stage.memory_degraded()
    }

    fn has_world(&self) -> bool {
        true
    }

    fn camera_label(&self) -> Option<String> {
        self.stage.camera_label()
    }

    fn latest_work(&self) -> Option<(String, String)> {
        self.stage.latest_work()
    }

    fn world_semantics(&self, _selected_building: Option<String>) -> serde_json::Value {
        self.stage.semantics()
    }
}

impl StagePlaces for Shelf {
    type Place = crate::ui::scryglass::Building;
}

impl StageArt for Shelf {
    fn draw_world_map(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        facts: &StageFacts,
        _screen: &mut dyn Screen<Self::Pixels>,
    ) -> bool {
        self.stage.draw(frame, area, facts)
    }
}

impl StageRules for Shelf {}

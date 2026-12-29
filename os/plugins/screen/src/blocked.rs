//! Why there may be no picture now, as the plugin's page says it, and the user's answer.

use tg_plugin::{Row, Tone};

use crate::guard::{Guard, Question};

const VOUCH: &str = "vouch";
const LANDED: &str = "landed";

#[derive(Default, PartialEq)]
pub struct Blocked {
    pub why: Option<String>,
    asks: Option<Question>,
}

impl Blocked {
    /// `ours`: the plugin has the screen already.
    pub fn look(guard: &Guard, ours: bool) -> Self {
        let may = if ours {
            guard.may_go_on()
        } else {
            guard.may_start()
        };
        Blocked {
            why: may.err(),
            asks: guard.asks(),
        }
    }

    pub fn note(&self) -> String {
        let mut note = self.why.clone().unwrap_or_default();
        if matches!(self.asks, Some(Question::Lost(_))) {
            note += ". Drone on the ground?";
        }
        note
    }

    /// A receiver that runs is nothing to warn of, and Home announces every warning. A question is.
    pub fn tone(&self) -> Tone {
        if self.asks.is_some() {
            Tone::Warning
        } else {
            Tone::Quiet
        }
    }

    /// Where the user can answer.
    pub fn row(&self) -> Option<Row> {
        self.asks.map(ground_row)
    }

    /// `None`: another row was pressed. The answer counts only for the question that the page has.
    pub fn pressed(&self, guard: &Guard, row: &str) -> Option<bool> {
        if row != VOUCH && row != LANDED {
            return None;
        }
        let asked = self.asks.filter(|q| ground_row(*q).id == row);
        Some(asked.is_some_and(|q| guard.vouch(q)))
    }
}

fn ground_row(question: Question) -> Row {
    let (id, label, state) = match question {
        Question::Unknown => (
            VOUCH,
            "Drone on the ground, disarmed",
            "Arm state unknown. Confirm to show video",
        ),
        Question::Lost(_) => (
            LANDED,
            "On the ground, disarmed",
            "Check the drone first: this would cover the flight video",
        ),
    };
    Row {
        id: id.into(),
        label: label.into(),
        state: state.into(),
        ..Row::default()
    }
}

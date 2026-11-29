//! Chaos: SMTP errors an inbox answers on purpose, so apps can test their retries.

use std::sync::Mutex;

/// The chaos triggers of one inbox. `None` is off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Chaos {
    pub mail_from: Option<Trigger>,
    pub rcpt_to: Option<Trigger>,
    pub auth: Option<Trigger>,
}

/// One trigger: the reply code and how often it fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trigger {
    /// An SMTP error code, 400 to 599.
    pub code: u16,
    /// Percent of the commands that fail, 0 to 100.
    pub probability: u8,
}

impl Trigger {
    /// The reply of a trigger that fired. The enhanced status only carries the class.
    pub(crate) fn reply(self) -> String {
        format!(
            "{} {}.0.0 Chaos: this inbox fails this command on purpose",
            self.code,
            self.code / 100
        )
    }
}

/// Decides whether a trigger fires. One per listener, shared by its sessions, so a seeded
/// one gives the same answers for the same order of commands.
#[derive(Debug)]
pub struct Dice(Mutex<fastrand::Rng>);

impl Default for Dice {
    fn default() -> Self {
        Self(Mutex::new(fastrand::Rng::new()))
    }
}

impl Dice {
    /// Dice that roll the same sequence every time, for tests.
    pub fn seeded(seed: u64) -> Self {
        Self(Mutex::new(fastrand::Rng::with_seed(seed)))
    }

    /// Whether a trigger with this probability fires now. 0 never rolls and never fires.
    pub fn fires(&self, probability: u8) -> bool {
        if probability == 0 {
            return false;
        }
        let mut rng = self.0.lock().unwrap_or_else(|e| e.into_inner());
        rng.u8(0..100) < probability
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_dice_fire_at_their_probability_and_repeat() {
        let fired = |probability| {
            let dice = Dice::seeded(7);
            (0..1000).filter(|_| dice.fires(probability)).count()
        };
        assert_eq!(fired(0), 0);
        assert_eq!(fired(100), 1000);
        let third = fired(30);
        assert!((250..350).contains(&third), "{third}");
        assert_eq!(fired(30), third);
    }
}

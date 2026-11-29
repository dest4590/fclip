//! Decides whether the player is away from the game (alt-tabbed) in Games only mode.

/// How long the game must be back before its picture is shown again: Windows animates
/// windows away for a moment after the game already has the focus.
const BACK_MS: u64 = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Foreground {
    /// No foreground window, or one whose program can't be read.
    Unknown,
    Game,
    Other {
        same_monitor: bool,
    },
}

/// Fails open: whenever it isn't sure, the real picture stays.
#[derive(Debug, Default)]
pub struct FocusState {
    away: bool,
    /// A game has had the focus, so it is known what "away" means.
    armed: bool,
    back_since: Option<u64>,
}

impl FocusState {
    pub fn update(&mut self, fg: Foreground, game_minimized: bool, now_ms: u64) -> bool {
        match fg {
            Foreground::Unknown => {}
            Foreground::Game => {
                self.armed = true;
                let since = *self.back_since.get_or_insert(now_ms);
                if now_ms.saturating_sub(since) >= BACK_MS {
                    self.away = false;
                }
            }
            Foreground::Other { same_monitor } => {
                self.back_since = None;
                // Focus on another monitor leaves the game visible, unless it minimized itself.
                if self.armed && (same_monitor || game_minimized) {
                    self.away = true;
                }
            }
        }
        self.away
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAME: Foreground = Foreground::Other { same_monitor: true };
    const ELSEWHERE: Foreground = Foreground::Other {
        same_monitor: false,
    };

    #[test]
    fn test_never_away_before_a_game_had_focus() {
        let mut s = FocusState::default();
        assert!(!s.update(SAME, false, 0));
        assert!(!s.update(ELSEWHERE, true, 10));
    }

    #[test]
    fn test_away_at_once_and_back_after_a_moment() {
        let mut s = FocusState::default();
        s.update(Foreground::Game, false, 0);
        assert!(s.update(SAME, false, 100));
        assert!(s.update(Foreground::Game, false, 200));
        // Interrupted: the wait starts over.
        assert!(s.update(SAME, false, 500));
        assert!(s.update(Foreground::Game, false, 700));
        assert!(s.update(Foreground::Game, false, 1099));
        assert!(!s.update(Foreground::Game, false, 1100));
    }

    #[test]
    fn test_unknown_keeps_the_state() {
        let mut s = FocusState::default();
        s.update(Foreground::Game, false, 0);
        assert!(!s.update(Foreground::Unknown, false, 10));
        s.update(SAME, false, 20);
        assert!(s.update(Foreground::Unknown, false, 30));
    }

    #[test]
    fn test_other_monitor_only_counts_when_the_game_minimized() {
        let mut s = FocusState::default();
        s.update(Foreground::Game, false, 0);
        assert!(!s.update(ELSEWHERE, false, 10));
        assert!(s.update(ELSEWHERE, true, 20));
        // Whatever covered the game's monitor is still there.
        assert!(s.update(ELSEWHERE, false, 30));
    }
}

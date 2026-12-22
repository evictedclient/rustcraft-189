/// Protocol 47 connection states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Handshaking,
    Status,
    Login,
    Play,
}

impl State {
    /// Next-state numeric value used by Handshake Set Protocol.
    pub fn next_state_id(self) -> i32 {
        match self {
            State::Status => 1,
            State::Login => 2,
            _ => 0,
        }
    }

    pub fn from_next_state_id(id: i32) -> Option<Self> {
        match id {
            1 => Some(State::Status),
            2 => Some(State::Login),
            _ => None,
        }
    }
}

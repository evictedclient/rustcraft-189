//! Menu screens, keyboard state transitions and clickable button layout.
//!
//! Screens are a small state machine with no window dependency, so every
//! transition can be unit-tested. The UI and the window event loop both use
//! [`button_layout`] so mouse hit-testing and drawing stay in sync.

use crate::config::parse_server_addr;

/// Which screen is visible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Main menu: Singleplayer, Multiplayer, Quit.
    Title { selected: usize },
    /// Direct-connect address entry.
    Multiplayer { address: String },
    /// Waiting for a server (with a short status message).
    Connecting { message: String },
    /// Playing in the world.
    InGame,
    /// Pause overlay: Resume, Quit to Title.
    Paused { selected: usize },
    /// Chat line being typed.
    Chat { input: String },
    /// Connection ended or failed.
    Disconnected { message: String },
}

/// High-level keyboard input for menus (mapped from winit in the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuInput {
    Up,
    Down,
    Confirm,
    Cancel,
    Backspace,
    Char(char),
    None,
}

/// What the application should do after a menu action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    None,
    StartSingleplayer,
    OpenMultiplayer,
    Quit,
    Connect { host: String, port: u16 },
    CancelConnect,
    SendChat(String),
    QuitToTitle,
}

/// A clickable button rectangle in virtual screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// One laid-out button.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuButton {
    pub label: String,
    pub rect: Rect,
    pub action: MenuAction,
}

pub const TITLE_BUTTONS: [&str; 3] = ["Singleplayer", "Multiplayer", "Quit"];
pub const PAUSE_BUTTONS: [&str; 2] = ["Resume", "Quit to Title"];

/// Stateful menu holder.
#[derive(Clone, Debug)]
pub struct MenuState {
    pub screen: Screen,
    pub debug: bool,
    /// Persistent multiplayer address, reused when reopening the screen.
    pub last_address: String,
    pub error: Option<String>,
}

impl Default for MenuState {
    fn default() -> Self {
        Self::new()
    }
}

impl MenuState {
    pub fn new() -> Self {
        Self {
            screen: Screen::Title { selected: 0 },
            debug: false,
            last_address: String::new(),
            error: None,
        }
    }

    /// True when keyboard/mouse gameplay input should be captured.
    pub fn in_game(&self) -> bool {
        self.screen == Screen::InGame
    }

    /// The chat input is focused.
    pub fn chat_open(&self) -> bool {
        matches!(self.screen, Screen::Chat { .. })
    }

    /// Reset to the title screen after leaving a world.
    pub fn to_title(&mut self) {
        self.screen = Screen::Title { selected: 0 };
        self.error = None;
    }

    /// Show the connecting screen.
    pub fn show_connecting(&mut self, message: impl Into<String>) {
        self.error = None;
        self.screen = Screen::Connecting {
            message: message.into(),
        };
    }

    /// Enter the game once the spawn chunk is ready.
    pub fn enter_game(&mut self) {
        self.screen = Screen::InGame;
        self.error = None;
    }

    /// Show a disconnect/failure message.
    pub fn disconnect(&mut self, message: impl Into<String>) {
        self.screen = Screen::Disconnected {
            message: message.into(),
        };
    }

    /// Open chat with an optional pre-filled prefix (for example `/`).
    pub fn open_chat(&mut self, prefix: &str) {
        if self.screen == Screen::InGame {
            self.screen = Screen::Chat {
                input: prefix.to_string(),
            };
        }
    }

    /// Apply a keyboard input to the current screen.
    pub fn handle_input(&mut self, input: MenuInput) -> MenuAction {
        match &mut self.screen {
            Screen::Title { selected } => match input {
                MenuInput::Up => {
                    *selected = (*selected + TITLE_BUTTONS.len() - 1) % TITLE_BUTTONS.len();
                    MenuAction::None
                }
                MenuInput::Down => {
                    *selected = (*selected + 1) % TITLE_BUTTONS.len();
                    MenuAction::None
                }
                MenuInput::Confirm => match *selected {
                    0 => {
                        self.show_connecting("Starting single-player world...");
                        MenuAction::StartSingleplayer
                    }
                    1 => {
                        let address = self.last_address.clone();
                        self.error = None;
                        self.screen = Screen::Multiplayer { address };
                        MenuAction::OpenMultiplayer
                    }
                    _ => MenuAction::Quit,
                },
                _ => MenuAction::None,
            },
            Screen::Multiplayer { address } => match input {
                MenuInput::Char(c) if !c.is_control() && address.len() < 64 => {
                    address.push(c);
                    self.error = None;
                    MenuAction::None
                }
                MenuInput::Backspace => {
                    address.pop();
                    self.error = None;
                    MenuAction::None
                }
                MenuInput::Confirm => match parse_server_addr(address) {
                    Ok((host, port)) => {
                        self.last_address = address.clone();
                        self.show_connecting(format!("Connecting to {host}:{port}..."));
                        MenuAction::Connect { host, port }
                    }
                    Err(err) => {
                        self.error = Some(err);
                        MenuAction::None
                    }
                },
                MenuInput::Cancel => {
                    self.to_title();
                    MenuAction::None
                }
                _ => MenuAction::None,
            },
            Screen::Connecting { .. } => match input {
                MenuInput::Cancel => {
                    self.to_title();
                    MenuAction::CancelConnect
                }
                _ => MenuAction::None,
            },
            Screen::InGame => match input {
                MenuInput::Cancel => {
                    self.screen = Screen::Paused { selected: 0 };
                    MenuAction::None
                }
                _ => MenuAction::None,
            },
            Screen::Paused { selected } => match input {
                MenuInput::Up => {
                    *selected = (*selected + PAUSE_BUTTONS.len() - 1) % PAUSE_BUTTONS.len();
                    MenuAction::None
                }
                MenuInput::Down => {
                    *selected = (*selected + 1) % PAUSE_BUTTONS.len();
                    MenuAction::None
                }
                MenuInput::Confirm => {
                    let choice = *selected;
                    if choice == 0 {
                        self.screen = Screen::InGame;
                        MenuAction::None
                    } else {
                        self.error = None;
                        self.to_title();
                        MenuAction::QuitToTitle
                    }
                }
                MenuInput::Cancel => {
                    self.screen = Screen::InGame;
                    MenuAction::None
                }
                _ => MenuAction::None,
            },
            Screen::Chat { input: text } => match input {
                MenuInput::Char(c) if !c.is_control() && text.chars().count() < 100 => {
                    text.push(c);
                    MenuAction::None
                }
                MenuInput::Backspace => {
                    text.pop();
                    let keep = !text.is_empty();
                    let value = std::mem::take(text);
                    if keep {
                        *text = value;
                        MenuAction::None
                    } else {
                        self.screen = Screen::InGame;
                        MenuAction::None
                    }
                }
                MenuInput::Confirm => {
                    let message = std::mem::take(text);
                    self.screen = Screen::InGame;
                    if message.trim().is_empty() {
                        MenuAction::None
                    } else {
                        MenuAction::SendChat(message)
                    }
                }
                MenuInput::Cancel => {
                    self.screen = Screen::InGame;
                    MenuAction::None
                }
                _ => MenuAction::None,
            },
            Screen::Disconnected { .. } => match input {
                MenuInput::Confirm | MenuInput::Cancel => {
                    self.to_title();
                    MenuAction::QuitToTitle
                }
                _ => MenuAction::None,
            },
        }
    }

    /// Handle a mouse click in virtual screen pixels. Returns the triggered
    /// action, if any.
    pub fn click(&mut self, x: f32, y: f32, view_w: f32, view_h: f32) -> MenuAction {
        let buttons = button_layout(&self.screen, view_w, view_h);
        // Chat has no buttons; a click outside buttons just resumes look/move.
        for (index, button) in buttons.iter().enumerate() {
            if button.rect.contains(x, y) {
                match &mut self.screen {
                    Screen::Title { selected } | Screen::Paused { selected } => {
                        *selected = index;
                    }
                    _ => {}
                }
                return self.activate_button(index);
            }
        }
        MenuAction::None
    }

    /// Activate a button by index on the current screen.
    pub fn activate_button(&mut self, index: usize) -> MenuAction {
        match &self.screen {
            Screen::Title { .. } => match index {
                0 => {
                    self.show_connecting("Starting single-player world...");
                    MenuAction::StartSingleplayer
                }
                1 => {
                    let address = self.last_address.clone();
                    self.error = None;
                    self.screen = Screen::Multiplayer { address };
                    MenuAction::OpenMultiplayer
                }
                2 => MenuAction::Quit,
                _ => MenuAction::None,
            },
            Screen::Paused { .. } => match index {
                0 => {
                    self.screen = Screen::InGame;
                    MenuAction::None
                }
                1 => {
                    self.to_title();
                    MenuAction::QuitToTitle
                }
                _ => MenuAction::None,
            },
            Screen::Multiplayer { address } => match index {
                0 => match parse_server_addr(address) {
                    Ok((host, port)) => {
                        self.last_address = address.clone();
                        self.show_connecting(format!("Connecting to {host}:{port}..."));
                        MenuAction::Connect { host, port }
                    }
                    Err(err) => {
                        self.error = Some(err);
                        MenuAction::None
                    }
                },
                1 => {
                    self.to_title();
                    MenuAction::CancelConnect
                }
                _ => MenuAction::None,
            },
            Screen::Connecting { .. } if index == 0 => {
                self.to_title();
                MenuAction::CancelConnect
            }
            Screen::Disconnected { .. } if index == 0 => {
                self.to_title();
                MenuAction::QuitToTitle
            }
            _ => MenuAction::None,
        }
    }
}

/// Compute buttons for a screen. Coordinates are virtual pixels.
pub fn button_layout(screen: &Screen, view_w: f32, view_h: f32) -> Vec<MenuButton> {
    let button_w = (view_w * 0.5).clamp(140.0, 420.0);
    let button_h = (view_h * 0.09).clamp(20.0, 48.0);
    let gap = (button_h * 0.3).max(4.0);
    let x = (view_w - button_w) * 0.5;
    let mut out = Vec::new();
    match screen {
        Screen::Title { .. } => {
            let start_y = view_h * 0.46;
            for (i, label) in TITLE_BUTTONS.iter().enumerate() {
                let action = match i {
                    0 => MenuAction::StartSingleplayer,
                    1 => MenuAction::OpenMultiplayer,
                    _ => MenuAction::Quit,
                };
                out.push(MenuButton {
                    label: (*label).to_string(),
                    rect: Rect {
                        x,
                        y: start_y + i as f32 * (button_h + gap),
                        w: button_w,
                        h: button_h,
                    },
                    action,
                });
            }
        }
        Screen::Paused { .. } => {
            let start_y = view_h * 0.44;
            for (i, label) in PAUSE_BUTTONS.iter().enumerate() {
                out.push(MenuButton {
                    label: (*label).to_string(),
                    rect: Rect {
                        x,
                        y: start_y + i as f32 * (button_h + gap),
                        w: button_w,
                        h: button_h,
                    },
                    action: if i == 0 {
                        MenuAction::None
                    } else {
                        MenuAction::QuitToTitle
                    },
                });
            }
            // Keep two buttons in the layout; Resume is index 0, Quit index 1.
        }
        Screen::Multiplayer { .. } => {
            let y = view_h * 0.58;
            out.push(MenuButton {
                label: String::from("Connect"),
                rect: Rect {
                    x,
                    y,
                    w: button_w,
                    h: button_h,
                },
                action: MenuAction::Connect {
                    host: String::new(),
                    port: 0,
                },
            });
            out.push(MenuButton {
                label: String::from("Back"),
                rect: Rect {
                    x,
                    y: y + button_h + gap,
                    w: button_w,
                    h: button_h,
                },
                action: MenuAction::CancelConnect,
            });
        }
        Screen::Disconnected { .. } => {
            out.push(MenuButton {
                label: String::from("Back to Title"),
                rect: Rect {
                    x,
                    y: view_h * 0.58,
                    w: button_w,
                    h: button_h,
                },
                action: MenuAction::QuitToTitle,
            });
        }
        Screen::Connecting { .. } => {
            out.push(MenuButton {
                label: String::from("Cancel"),
                rect: Rect {
                    x,
                    y: view_h * 0.62,
                    w: button_w,
                    h: button_h,
                },
                action: MenuAction::CancelConnect,
            });
        }
        Screen::InGame | Screen::Chat { .. } => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(menu: &mut MenuState, input: MenuInput) -> MenuAction {
        menu.handle_input(input)
    }

    #[test]
    fn title_navigation_and_start_singleplayer() {
        let mut m = MenuState::new();
        assert_eq!(m.screen, Screen::Title { selected: 0 });
        assert_eq!(press(&mut m, MenuInput::Up), MenuAction::None);
        assert_eq!(m.screen, Screen::Title { selected: 2 });
        assert_eq!(press(&mut m, MenuInput::Down), MenuAction::None);
        assert_eq!(m.screen, Screen::Title { selected: 0 });
        assert_eq!(press(&mut m, MenuInput::Down), MenuAction::None);
        assert_eq!(m.screen, Screen::Title { selected: 1 });
        assert_eq!(press(&mut m, MenuInput::Down), MenuAction::None);
        assert_eq!(press(&mut m, MenuInput::Confirm), MenuAction::Quit);

        m.to_title();
        assert_eq!(
            press(&mut m, MenuInput::Confirm),
            MenuAction::StartSingleplayer
        );
        assert!(matches!(m.screen, Screen::Connecting { .. }));
        assert_eq!(press(&mut m, MenuInput::Cancel), MenuAction::CancelConnect);
        assert_eq!(m.screen, Screen::Title { selected: 0 });
    }

    #[test]
    fn multiplayer_address_entry_and_validation() {
        let mut m = MenuState::new();
        press(&mut m, MenuInput::Down);
        assert_eq!(
            press(&mut m, MenuInput::Confirm),
            MenuAction::OpenMultiplayer
        );
        assert_eq!(
            m.screen,
            Screen::Multiplayer {
                address: String::from("")
            }
        );
        // Empty address is rejected with a message and stays on the screen.
        assert_eq!(press(&mut m, MenuInput::Confirm), MenuAction::None);
        assert!(m.error.is_some());
        for c in "example.org:25566".chars() {
            press(&mut m, MenuInput::Char(c));
        }
        press(&mut m, MenuInput::Backspace);
        press(&mut m, MenuInput::Char('6'));
        assert_eq!(m.error, None);
        assert_eq!(
            press(&mut m, MenuInput::Confirm),
            MenuAction::Connect {
                host: String::from("example.org"),
                port: 25566
            }
        );
        assert!(matches!(m.screen, Screen::Connecting { .. }));
        press(&mut m, MenuInput::Cancel);
        // The last address is remembered when reopening the screen.
        press(&mut m, MenuInput::Cancel); // now on title
        press(&mut m, MenuInput::Down);
        press(&mut m, MenuInput::Confirm);
        assert_eq!(
            m.screen,
            Screen::Multiplayer {
                address: String::from("example.org:25566")
            }
        );
        // Invalid port stays and reports an error.
        press(&mut m, MenuInput::Backspace);
        press(&mut m, MenuInput::Char('x'));
        assert_eq!(press(&mut m, MenuInput::Confirm), MenuAction::None);
        assert!(m.error.is_some());
    }

    #[test]
    fn in_game_pause_and_quit_to_title() {
        let mut m = MenuState::new();
        m.enter_game();
        assert!(m.in_game());
        assert_eq!(press(&mut m, MenuInput::Cancel), MenuAction::None);
        assert_eq!(m.screen, Screen::Paused { selected: 0 });
        assert!(!m.in_game());
        // Resume via Confirm.
        assert_eq!(press(&mut m, MenuInput::Confirm), MenuAction::None);
        assert_eq!(m.screen, Screen::InGame);
        // Pause, move to Quit to Title, confirm.
        press(&mut m, MenuInput::Cancel);
        press(&mut m, MenuInput::Down);
        assert_eq!(m.screen, Screen::Paused { selected: 1 });
        assert_eq!(press(&mut m, MenuInput::Confirm), MenuAction::QuitToTitle);
        assert_eq!(m.screen, Screen::Title { selected: 0 });
        // Escape in pause resumes.
        m.enter_game();
        press(&mut m, MenuInput::Cancel);
        assert_eq!(press(&mut m, MenuInput::Cancel), MenuAction::None);
        assert_eq!(m.screen, Screen::InGame);
    }

    #[test]
    fn chat_entry_sends_and_cancels() {
        let mut m = MenuState::new();
        m.enter_game();
        m.open_chat("");
        assert!(m.chat_open());
        // Typing /help and Enter.
        for c in "/help".chars() {
            assert_eq!(press(&mut m, MenuInput::Char(c)), MenuAction::None);
        }
        assert_eq!(
            press(&mut m, MenuInput::Confirm),
            MenuAction::SendChat(String::from("/help"))
        );
        assert_eq!(m.screen, Screen::InGame);
        // Empty message sends nothing.
        m.open_chat("");
        press(&mut m, MenuInput::Char(' '));
        assert_eq!(press(&mut m, MenuInput::Confirm), MenuAction::None);
        assert_eq!(m.screen, Screen::InGame);
        // Escape cancels.
        m.open_chat("");
        press(&mut m, MenuInput::Char('x'));
        assert_eq!(press(&mut m, MenuInput::Cancel), MenuAction::None);
        assert_eq!(m.screen, Screen::InGame);
        // Backspace on the last character also closes chat.
        m.open_chat("");
        press(&mut m, MenuInput::Char('a'));
        press(&mut m, MenuInput::Backspace);
        assert_eq!(m.screen, Screen::InGame);
        // Slash prefix opens chat with a command.
        m.open_chat("/");
        assert_eq!(
            m.screen,
            Screen::Chat {
                input: String::from("/")
            }
        );
        // Escape from chat returns to the game, and a second Escape pauses.
        press(&mut m, MenuInput::Cancel);
        assert_eq!(m.screen, Screen::InGame);
        press(&mut m, MenuInput::Cancel);
        assert_eq!(m.screen, Screen::Paused { selected: 0 });
    }

    #[test]
    fn disconnect_screen_returns_to_title() {
        let mut m = MenuState::new();
        m.disconnect("Connection refused");
        assert_eq!(
            m.screen,
            Screen::Disconnected {
                message: String::from("Connection refused")
            }
        );
        assert_eq!(press(&mut m, MenuInput::Confirm), MenuAction::QuitToTitle);
        assert_eq!(m.screen, Screen::Title { selected: 0 });
        m.disconnect("timeout");
        assert_eq!(press(&mut m, MenuInput::Cancel), MenuAction::QuitToTitle);
    }

    #[test]
    fn button_layouts_and_mouse_clicks() {
        let (w, h) = (1280.0, 720.0);
        let mut m = MenuState::new();
        let buttons = button_layout(&m.screen, w, h);
        assert_eq!(buttons.len(), 3);
        assert_eq!(buttons[0].label, "Singleplayer");
        assert_eq!(buttons[1].action, MenuAction::OpenMultiplayer);
        let r = buttons[0].rect;
        assert_eq!(
            m.click(r.x + 1.0, r.y + 1.0, w, h),
            MenuAction::StartSingleplayer
        );
        assert!(matches!(m.screen, Screen::Connecting { .. }));

        let mut m = MenuState::new();
        m.enter_game();
        m.handle_input(MenuInput::Cancel);
        let buttons = button_layout(&m.screen, w, h);
        assert_eq!(buttons.len(), 2);
        let r = buttons[1].rect;
        assert_eq!(m.click(r.x + 2.0, r.y + 2.0, w, h), MenuAction::QuitToTitle);
        assert_eq!(m.screen, Screen::Title { selected: 0 });

        // Clicking outside any button does nothing.
        let mut m = MenuState::new();
        assert_eq!(m.click(1.0, 1.0, w, h), MenuAction::None);
        // Multiplayer Connect button activates with the typed address.
        m.handle_input(MenuInput::Down);
        m.handle_input(MenuInput::Confirm);
        for c in "localhost:25565".chars() {
            m.handle_input(MenuInput::Char(c));
        }
        let buttons = button_layout(&m.screen, w, h);
        assert_eq!(buttons[0].label, "Connect");
        let r = buttons[0].rect;
        assert_eq!(
            m.click(r.x + 5.0, r.y + 5.0, w, h),
            MenuAction::Connect {
                host: String::from("localhost"),
                port: 25565
            }
        );
    }

    #[test]
    fn pause_buttons_activate_resume_and_quit() {
        let mut m = MenuState::new();
        m.enter_game();
        m.handle_input(MenuInput::Cancel);
        // Button 0 is Resume: it returns to the game.
        let action = m.activate_button(0);
        assert_eq!(action, MenuAction::None);
        assert_eq!(m.screen, Screen::InGame);
        m.handle_input(MenuInput::Cancel);
        assert_eq!(m.screen, Screen::Paused { selected: 0 });
        m.enter_game();
        m.handle_input(MenuInput::Cancel);
        assert_eq!(m.activate_button(1), MenuAction::QuitToTitle);
        assert_eq!(m.screen, Screen::Title { selected: 0 });
        assert_eq!(m.activate_button(99), MenuAction::None);
    }
}

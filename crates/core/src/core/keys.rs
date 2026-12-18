//! The physical controls BitMotor knows. Keys are positions on the keyboard (a French AZERTY player
//! pressing the key in the place of W gets Key::W), so WASD works on every layout.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Key {
    Unknown,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Space,
    Enter,
    Escape,
    Backspace,
    Tab,
    Left,
    Right,
    Up,
    Down,
    LeftShift,
    RightShift,
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Minus,
    Equals,
    LeftBracket,
    RightBracket,
    Backslash,
    Semicolon,
    Apostrophe,
    Grave,
    Comma,
    Period,
    Slash,
    CapsLock,
    Keypad0,
    Keypad1,
    Keypad2,
    Keypad3,
    Keypad4,
    Keypad5,
    Keypad6,
    Keypad7,
    Keypad8,
    Keypad9,
    KeypadEnter,
    KeypadPlus,
    KeypadMinus,
    KeypadMultiply,
    KeypadDivide,
    KeypadPeriod,
}

impl Key {
    pub const COUNT: usize = 98;
    pub const ALL: [Key; 98] = [Key::Unknown, Key::A, Key::B, Key::C, Key::D, Key::E, Key::F, Key::G, Key::H, Key::I, Key::J, Key::K, Key::L, Key::M, Key::N, Key::O, Key::P, Key::Q, Key::R, Key::S, Key::T, Key::U, Key::V, Key::W, Key::X, Key::Y, Key::Z, Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12, Key::Space, Key::Enter, Key::Escape, Key::Backspace, Key::Tab, Key::Left, Key::Right, Key::Up, Key::Down, Key::LeftShift, Key::RightShift, Key::LeftCtrl, Key::RightCtrl, Key::LeftAlt, Key::RightAlt, Key::Insert, Key::Delete, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Minus, Key::Equals, Key::LeftBracket, Key::RightBracket, Key::Backslash, Key::Semicolon, Key::Apostrophe, Key::Grave, Key::Comma, Key::Period, Key::Slash, Key::CapsLock, Key::Keypad0, Key::Keypad1, Key::Keypad2, Key::Keypad3, Key::Keypad4, Key::Keypad5, Key::Keypad6, Key::Keypad7, Key::Keypad8, Key::Keypad9, Key::KeypadEnter, Key::KeypadPlus, Key::KeypadMinus, Key::KeypadMultiply, Key::KeypadDivide, Key::KeypadPeriod];
    pub fn name(self) -> &'static str {
        KEY_NAMES[self as usize]
    }
}

const KEY_NAMES: [&str; 98] = ["Unknown", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "Space", "Enter", "Escape", "Backspace", "Tab", "Left", "Right", "Up", "Down", "Left Shift", "Right Shift", "Left Ctrl", "Right Ctrl", "Left Alt", "Right Alt", "Insert", "Delete", "Home", "End", "Page Up", "Page Down", "-", "=", "[", "]", "\\", ";", "'", "`", ",", ".", "/", "Caps Lock", "Keypad 0", "Keypad 1", "Keypad 2", "Keypad 3", "Keypad 4", "Keypad 5", "Keypad 6", "Keypad 7", "Keypad 8", "Keypad 9", "Keypad Enter", "Keypad +", "Keypad -", "Keypad *", "Keypad /", "Keypad ."];

/// Gamepad controls by position (South is A on Xbox, Cross on PlayStation, B on Nintendo).
/// Triggers and stick directions also work as buttons, with an analog strength for input::axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Button {
    South,
    East,
    West,
    North,
    Back,
    Guide,
    Start,
    LeftStick,
    RightStick,
    LeftShoulder,
    RightShoulder,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    LeftTrigger,
    RightTrigger,
    LeftStickUp,
    LeftStickDown,
    LeftStickLeft,
    LeftStickRight,
    RightStickUp,
    RightStickDown,
    RightStickLeft,
    RightStickRight,
}

impl Button {
    pub const COUNT: usize = 25;
    pub const ALL: [Button; 25] = [Button::South, Button::East, Button::West, Button::North, Button::Back, Button::Guide, Button::Start, Button::LeftStick, Button::RightStick, Button::LeftShoulder, Button::RightShoulder, Button::DpadUp, Button::DpadDown, Button::DpadLeft, Button::DpadRight, Button::LeftTrigger, Button::RightTrigger, Button::LeftStickUp, Button::LeftStickDown, Button::LeftStickLeft, Button::LeftStickRight, Button::RightStickUp, Button::RightStickDown, Button::RightStickLeft, Button::RightStickRight];
    pub fn name(self) -> &'static str {
        BUTTON_NAMES[self as usize]
    }
}

const BUTTON_NAMES: [&str; 25] = ["Pad South", "Pad East", "Pad West", "Pad North", "Pad Back", "Pad Guide", "Pad Start", "Pad Left Stick", "Pad Right Stick", "Pad Left Shoulder", "Pad Right Shoulder", "Pad Dpad Up", "Pad Dpad Down", "Pad Dpad Left", "Pad Dpad Right", "Pad Left Trigger", "Pad Right Trigger", "Pad Left Stick Up", "Pad Left Stick Down", "Pad Left Stick Left", "Pad Left Stick Right", "Pad Right Stick Up", "Pad Right Stick Down", "Pad Right Stick Left", "Pad Right Stick Right"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    X1,
    X2,
}

impl MouseButton {
    pub const COUNT: usize = 5;
    pub const ALL: [MouseButton; 5] = [MouseButton::Left, MouseButton::Right, MouseButton::Middle, MouseButton::X1, MouseButton::X2];
    pub fn name(self) -> &'static str {
        ["Mouse Left", "Mouse Right", "Mouse Middle", "Mouse X1", "Mouse X2"][self as usize]
    }
}

/// Any of the three, so a binding can mix them: [Key::Space.into(), Button::South.into(), MouseButton::Left.into()].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Key(Key),
    Button(Button),
    Mouse(MouseButton),
}

impl From<Key> for Control {
    fn from(k: Key) -> Self {
        Control::Key(k)
    }
}
impl From<Button> for Control {
    fn from(b: Button) -> Self {
        Control::Button(b)
    }
}
impl From<MouseButton> for Control {
    fn from(m: MouseButton) -> Self {
        Control::Mouse(m)
    }
}

impl Control {
    pub fn is_gamepad(self) -> bool {
        matches!(self, Control::Button(_))
    }
    /// Readable names, also used in the saved controls file: "Space", "Left Shift", "Pad South", "Mouse Left".
    pub fn name(self) -> &'static str {
        match self {
            Control::Key(k) => k.name(),
            Control::Button(b) => b.name(),
            Control::Mouse(m) => m.name(),
        }
    }
    /// The control with that name.
    pub fn from_name(name: &str) -> Option<Control> {
        Key::ALL[1..].iter().find(|k| k.name() == name).map(|&k| Control::Key(k))
            .or_else(|| Button::ALL.iter().find(|b| b.name() == name).map(|&b| Control::Button(b)))
            .or_else(|| MouseButton::ALL.iter().find(|m| m.name() == name).map(|&m| Control::Mouse(m)))
    }
}

use super::{Arc, Drawing, Handle, Interactive, Serialize, Vec2, panes::ViewHold};

/// An interactive command in progress.
pub struct Running {
    pub id: String,
    pub machine: Box<dyn Interactive>,
    pub before: Arc<Drawing>,
    pub selection_before: Vec<Handle>,
    /// Whether another tile's view may still take the command (LAMB fork patch 9).
    pub view: ViewHold,
}

/// A pending window/crossing selection started by a click on empty space.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PendingWindow {
    pub corner: Vec2,
    pub during_command: bool,
}

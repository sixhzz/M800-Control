pub mod actions;
pub mod art;
pub mod device;
pub mod engine;
pub mod input;
pub mod link;
pub mod store;
pub mod tray;
pub mod ui;
pub mod widgets;

/// Tudo o que chega ao nucleo do programa vindo de outras threads.
pub enum Msg {
    Link(link::Ev),
    NextProfile,
    /// Tecla durante a gravacao de macro: codigo, soltou.
    Key(i32, bool),
    Shortcut(String),
    Switch(usize),
    Shown,
    Exit,
}

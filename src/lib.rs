pub mod app;
mod closing;
mod drop_hint;
mod folders;
mod home;
pub mod package;
pub mod pdf;
pub mod recent;
pub mod scanner;
mod screen;
mod store;
pub mod theme;
pub mod tools;
pub mod update;

/// What the app is called on the screen. The Microsoft Store knows it by the same name.
pub const NAME: &str = "Rustic PDF";

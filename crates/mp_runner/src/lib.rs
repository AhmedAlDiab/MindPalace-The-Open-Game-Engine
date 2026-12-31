//! Static runner support for games with compiled Rust gameplay.
//!
//! A game binary calls [`host::run::<Game>`] from `src/main.rs`. Declarative
//! projects can continue using the CLI's embedded runner. No dynamic Rust ABI
//! or plugin unloading is involved, so `hecs` component layouts stay within a
//! single compiled program.
//!
//! Primary module: [`host`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

#[cfg(not(target_os = "android"))]
mod filmstrip;
#[cfg(not(target_os = "android"))]
mod fuzz;
#[cfg(not(target_os = "android"))]
pub mod host;
#[cfg(not(target_os = "android"))]
pub mod levels;
#[cfg(not(target_os = "android"))]
mod matrix;
#[cfg(not(target_os = "android"))]
mod perception;
#[cfg(not(target_os = "android"))]
mod playtest;
#[cfg(not(target_os = "android"))]
mod query;
#[cfg(not(target_os = "android"))]
mod shots;
#[cfg(not(target_os = "android"))]
mod sim_storage;
#[cfg(not(target_os = "android"))]
mod snap_app;

pub use mp_runtime::{FixedStage, GameApp, GamePlugin};
#[cfg(not(target_os = "android"))]
pub use snap_app::snap_app;

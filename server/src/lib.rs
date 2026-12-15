//! TaskReminder 云端单体服务库入口。

pub mod audit;
pub mod auth;
pub mod bootstrap;
pub mod calls;
pub mod cli;
pub mod config;
pub mod error;
pub mod events;
pub mod limiter;
pub mod qr_login;
pub mod routes;
pub mod state;

pub use routes::build_router;

//! Workbench tool dispatch. The old in-process turn loop stays crate-private.

mod execute;
mod fs_observe;
mod managed_agents;
mod session_goal;
mod session_todo;

/// 旧回合与供应商留档只在测试里编译，主路径不再带上这些入口。
#[cfg(test)]
mod providers;
#[cfg(test)]
mod turn;
#[cfg(test)]
mod turn_executor;

pub use execute::*;
pub use fs_observe::*;
pub use managed_agents::*;
pub use session_goal::*;
pub use session_todo::*;

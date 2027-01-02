#![forbid(unsafe_code)]

//! hook 机码验证（阶段 1 骨架）。
//!
//! 对应原 `patch/a64sim.py`（AArch64 解释器）、`patch/run_hook_ac4.py` /
//! `patch/run_hook_dms.py`（成品机码逐条执行验证）、`patch/verify.sh`
//! （重定位/段表/节表对比）。
//!
//! 阶段 1 仅建立 crate 骨架与模块占位，不迁移业务逻辑。

pub mod a64sim;
pub mod load;
pub mod runner;
pub mod slice;
pub mod verify;

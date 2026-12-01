//! daemon 请求级护栏（ADR 阶段 1 起）
//!
//! 子模块：
//! - [`test_client_guard`]：测试客户端写生产数据根的拒绝（tasks.md 3.4 / Req 11.2）

pub mod test_client_guard;

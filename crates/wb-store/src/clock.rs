//! 墙钟。领域规则不读系统时间，由这里或更上层把 `now` 传进去。

pub fn now_ms() -> i64 {
    chrono::Local::now().timestamp_millis()
}

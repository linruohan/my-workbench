#![allow(dead_code)]

//! 专属「模型回合」线程：长回合不再占 GPUI 后台线程池。
//!
//! GPUI 的 `background_executor` 是按核数配的固定池，同一批里还有知识库搜索、
//! 预览解析、`WorkspaceScan`。一个模型回合（含 `wait=true` 的子智能体、慢的
//! `web_fetch`）可能持续几十秒，几个定时任务同时到期就能把池占满，表现为
//! 「搜索不返回 / 预览不刷新」。回合统一提交到这里的专属线程执行，调用方
//! 拿 oneshot 在原 executor 上 await——等待本身不占池线程。
//!
//! 工具执行（`execute` 的 `block_on`）发生在回合的调用线程上；回合挪过来
//! 之后它们也自然落到这条线程，无需各自修改。

use std::sync::{OnceLock, mpsc};

use crate::turn::{ModelReply, PendingTurn, drive_pending_turn, resolve_turn_reply};
use wb_store::MemoryWorkbenchRepository;

/// 线程级 runtime：一个进程一个，回合与工具的 `block_on` 都在这里。
struct TurnJob(Box<dyn FnOnce(&tokio::runtime::Runtime) + Send>);

fn turn_queue() -> Option<&'static mpsc::Sender<TurnJob>> {
    static TX: OnceLock<Option<mpsc::Sender<TurnJob>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<TurnJob>();
        let spawned = std::thread::Builder::new()
            .name("wb-model-turn".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Runtime::new() else {
                    // runtime 建不出来：直接退出，队列里的 job 随接收端 drop，
                    // 调用方的 oneshot 会收到 RecvError 走各自的兜底文案。
                    return;
                };
                for job in rx {
                    job.0(&rt);
                }
            })
            .is_ok();
        spawned.then_some(tx)
    })
    .as_ref()
}

/// 在专属回合线程上跑一个模型回合；返回 oneshot 接收端，可在任意 executor 上
/// await。回合线程不可用时接收端立即报错，调用方用 `unwrap_or_else` 给兜底文案。
pub fn run_model_turn(
    pending: PendingTurn,
    proxy: Option<String>,
) -> tokio::sync::oneshot::Receiver<ModelReply> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let Some(queue) = turn_queue() else {
        return rx; // tx 已 drop：调用方收到 RecvError
    };
    let job = TurnJob(Box::new(move |rt: &tokio::runtime::Runtime| {
        let reply = rt.block_on(resolve_turn_reply(&pending, proxy.as_deref()));
        let _ = tx.send(reply);
    }));
    // 接收端（线程）已退出时 send 失败，job 连同 tx 一起 drop，同样走 RecvError。
    let _ = queue.send(job);
    rx
}

/// 在专属回合线程上跑完整回合：模型调用、工具执行与后续轮次都在这条线程上，
/// 不占 GPUI 后台池，也不占用 UI 线程上的仓库锁。
pub fn run_full_turn(
    mut repo: MemoryWorkbenchRepository,
    pending: PendingTurn,
    proxy: Option<String>,
) -> tokio::sync::oneshot::Receiver<(MemoryWorkbenchRepository, Result<String, String>)> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let Some(queue) = turn_queue() else {
        return rx;
    };
    let job = TurnJob(Box::new(move |rt: &tokio::runtime::Runtime| {
        let outcome = rt
            .block_on(drive_pending_turn(&mut repo, pending, proxy.as_deref()))
            .map(|out| out.assistant.content)
            .map_err(|err| err.to_string());
        let _ = tx.send((repo, outcome));
    }));
    let _ = queue.send(job);
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 回合执行器只负责「提交 → 等待」的壳，用一个轻 job 验证线程与回传通路。
    #[test]
    fn run_model_turn_returns_via_executor() {
        let (tx, rx) = tokio::sync::oneshot::channel::<&'static str>();
        let Some(queue) = turn_queue() else {
            panic!("回合线程应能启动");
        };
        queue
            .send(TurnJob(Box::new(move |rt: &tokio::runtime::Runtime| {
                let _ = tx.send(rt.block_on(async { "ok" }));
            })))
            .unwrap();
        assert_eq!(
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(rx),
            Ok("ok")
        );
    }
}

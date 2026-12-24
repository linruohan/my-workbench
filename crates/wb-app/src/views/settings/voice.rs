//! 语音输入设置：模型、设备与页渲染。

use super::SettingsPane;
use gpui_kit::*;

impl SettingsPane {
    /// Re-check speech models and input devices off the UI thread.
    ///
    /// `speech_status` hashes model files, so it must never run inline in a
    /// click handler or on the first paint.
    pub(super) fn refresh_speech(&mut self, cx: &mut Context<Self>) {
        if self.speech_scanning {
            return;
        }
        self.speech_scanning = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (statuses, devices) = cx
                .background_executor()
                .spawn(async { (wb_host::speech_status_all(), wb_host::voice_input_devices()) })
                .await;
            this.update(cx, |this, cx| {
                this.speech_scanning = false;
                if this.speech_msg.is_empty() {
                    this.speech_msg = statuses
                        .iter()
                        .find(|st| st.ready)
                        .and_then(|st| st.message.clone())
                        .unwrap_or_else(|| "尚无可用语音模型，选择引擎后下载即可离线识别".into());
                }
                this.speech_statuses = statuses;
                this.speech_devices = devices;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Create the engine directory without downloading anything.
    pub(super) fn prepare_speech(&mut self, engine: String, cx: &mut Context<Self>) {
        self.speech_msg = format!("正在准备 {} 的目录…", wb_host::speech_engine_label(&engine));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { wb_host::speech_ensure_models(&engine) })
                .await;
            this.update(cx, |this, cx| {
                this.speech_msg = match result {
                    Ok(st) => st
                        .message
                        .unwrap_or_else(|| format!("目录已准备：{}", st.model_dir)),
                    Err(e) => format!("准备目录失败：{e}"),
                };
                this.refresh_speech(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Download (or repair) every file the engine needs, in the background.
    pub(super) fn download_speech(&mut self, engine: String, cx: &mut Context<Self>) {
        if self.speech_busy.is_some() {
            return;
        }
        self.speech_busy = Some(engine.clone());
        self.speech_progress = None;
        self.speech_msg = format!("正在准备 {}…", wb_host::speech_engine_label(&engine));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let label = wb_host::speech_engine_label(&engine);
            let (tx, rx) = std::sync::mpsc::channel();
            let worker = cx.background_executor().spawn(async move {
                let result = wb_host::speech_ensure_models_with(&engine, true, |progress| {
                    // Dropping the receiver just means nobody is listening.
                    let _ = tx.send(WorkerEvent::Progress(progress));
                });
                let _ = tx.send(WorkerEvent::Finished(result));
            });
            loop {
                match rx.try_recv() {
                    Ok(WorkerEvent::Progress(progress)) => {
                        this.update(cx, |this, cx| {
                            this.speech_progress = Some(progress);
                            this.speech_msg = format!(
                                "{label}：正在下载 {}（{}%）",
                                this.speech_progress
                                    .as_ref()
                                    .map(|p| p.file.clone())
                                    .unwrap_or_default(),
                                this.speech_progress
                                    .as_ref()
                                    .map(|p| p.percent())
                                    .unwrap_or(0)
                            );
                            cx.notify();
                        })
                        .ok();
                    }
                    Ok(WorkerEvent::Finished(result)) => {
                        let message = match result {
                            Ok(st) if st.ready => format!("{label} 下载完成，已通过完整性校验"),
                            Ok(st) => format!(
                                "{label} 部分完成：{}",
                                st.message.unwrap_or_else(|| st.missing.join("、"))
                            ),
                            Err(e) => format!("{label} 下载失败：{e:#}"),
                        };
                        this.update(cx, |this, cx| {
                            this.speech_busy = None;
                            this.speech_progress = None;
                            this.speech_msg = message;
                            this.refresh_speech(cx);
                            cx.notify();
                        })
                        .ok();
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(200))
                            .await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        this.update(cx, |this, cx| {
                            this.speech_busy = None;
                            this.speech_progress = None;
                            cx.notify();
                        })
                        .ok();
                        break;
                    }
                }
            }
            worker.await;
        })
        .detach();
    }

    /// Delete an engine's files so it can be fetched again.
    pub(super) fn remove_speech(&mut self, engine: String, cx: &mut Context<Self>) {
        if self.speech_busy.is_some() {
            return;
        }
        let label = wb_host::speech_engine_label(&engine);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { wb_host::speech_remove_models(&engine) })
                .await;
            this.update(cx, |this, cx| {
                this.speech_msg = match result {
                    Ok(_) => format!("已删除 {label} 的本地模型文件"),
                    Err(e) => format!("删除 {label} 失败：{e}"),
                };
                this.refresh_speech(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Load the active engine so the first dictation is not slowed down by it.
    ///
    /// 引擎从已经扫好的状态里取，避免点击时在界面线程哈希模型文件。
    pub(super) fn warm_speech(&mut self, cx: &mut Context<Self>) {
        let engine = self.active_speech_engine();
        self.speech_msg = format!("正在预热 {}…", wb_host::speech_engine_label(&engine));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let engine_for_worker = engine.clone();
            let result = cx
                .background_executor()
                .spawn(async move { wb_host::speech_warm(&engine_for_worker) })
                .await;
            this.update(cx, |this, cx| {
                this.speech_msg = match result {
                    Ok(st) if st.ready => {
                        this.speech_warm = true;
                        format!(
                            "{} 已热备，可以按 CapsLock 说话",
                            wb_host::speech_engine_label(&engine)
                        )
                    }
                    Ok(st) => st.message.unwrap_or_else(|| "模型尚未就绪".into()),
                    Err(e) => format!("预热失败：{e:#}"),
                };
                this.refresh_speech(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Record briefly and report the loudest level, so the device can be verified.
    ///
    /// 枚举输入设备和录音都放到后台，避免点「测试麦克风」时卡住设置页。
    pub(super) fn probe_speech_device(&mut self, cx: &mut Context<Self>) {
        let device = self.state.with(|s| s.prefs.voice.input_device.clone());
        self.speech_msg = "正在测试麦克风，请对着麦克风说话（2.5 秒）…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (devices, result) = cx
                .background_executor()
                .spawn(async move {
                    let devices = wb_host::voice_input_devices();
                    let result = wb_host::voice_probe_level(
                        device.as_deref(),
                        std::time::Duration::from_millis(2_500),
                    );
                    (devices, result)
                })
                .await;
            this.update(cx, |this, cx| {
                this.speech_devices = devices;
                this.speech_msg = match result {
                    // A quiet room is a valid outcome, not a broken device.
                    Ok(level) if level < 0.01 => {
                        "输入设备正常，但没有收到声音；请确认未静音后重试".to_string()
                    }
                    Ok(level) => format!("输入设备正常，峰值音量 {:.0}%", level * 100.0),
                    Err(e) => format!("输入设备不可用：{e:#}"),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

use super::voice_ui::*;
pub(super) use super::voice_ui::{VoiceForm, voice_page};

impl SettingsPane {
    pub(super) fn active_speech_engine(&self) -> String {
        self.speech_statuses
            .iter()
            .find(|st| st.ready)
            .map(|st| st.engine.clone())
            .unwrap_or_else(|| active_engine_id(&self.state.with(|s| s.prefs.voice.engine.clone())))
    }
}

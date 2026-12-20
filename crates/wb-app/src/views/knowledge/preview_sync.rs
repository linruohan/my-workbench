//! 知识库预览重建、滚动同步与源码编辑器。

use super::*;

impl KnowledgePane {
    /// 立即按当前编辑器内容重建预览。切模式、打开文件时用，保证同一个版本。
    pub(super) fn sync_preview(&mut self, cx: &mut Context<Self>) {
        let source = self.editor.read(cx).value();
        let rendered = self.preview_source(source.as_str());
        self.preview.update(cx, |state, cx| {
            state.set_text(&rendered, cx);
        });
        self.preview_dirty = false;
        self.outline_dirty = true;
    }

    /// 在后台重建预览，只保留最新一版。
    ///
    /// 参考 winc：解析与排版不在界面线程，输入快于解析时旧任务的结果直接丢掉。
    /// 以前这个转换（frontmatter、`[[链接]]`、图片路径）跑在 UI 线程，长笔记
    /// 连续输入会占满一帧的预算。
    pub(super) fn rebuild_preview_async(&mut self, cx: &mut Context<Self>) {
        use std::sync::atomic::Ordering;
        let text = self.editor.read(cx).value().to_string();
        let files = self.files.clone();
        let generation = self.preview_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let watch = self.preview_gen.clone();
        cx.spawn(async move |this, cx| {
            let rendered = cx
                .background_executor()
                .spawn(async move { preview_markdown_in(&text, &files) })
                .await;
            // 已经有更新的版本在跑，这一版作废，不覆盖用户刚写的内容。
            if watch.load(Ordering::SeqCst) != generation {
                return;
            }
            this.update(cx, |this, cx| {
                this.preview
                    .update(cx, |state, cx| state.set_text(&rendered, cx));
                this.preview_dirty = false;
                this.outline_dirty = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 三态统一切换入口：先落盘，再复用同一份预览，最后记住选择。
    ///
    /// 对应 winc 的 `choose_preview_mode`：切换显示方式不重新解析，并把
    /// 选择记到下次启动。
    pub(super) fn set_mode(&mut self, mode: KbMode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        if self.dirty {
            self.commit_text(&text, cx);
        }
        // 进分栏或预览前先刷新一次，避免看到上一版内容；切回源码则不必。
        if mode != KbMode::Source {
            self.sync_preview(cx);
        }
        self.mode = mode;
        self.state.with_mut(|s| {
            s.prefs.general.kb_mode = mode.as_str().to_string();
        });
        self.state.persist_prefs();
        if mode == KbMode::Preview {
            // 等预览排版完成再对准光标（winc 的 `align`）。
            self.align_to_cursor = true;
            self.request_align_preview(cx);
            // 块高要等第一帧量完才准，再补一次落到同一位置。
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                this.update(cx, |this, cx| {
                    if this.mode == KbMode::Preview {
                        this.align_preview_to_cursor(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// 切到预览后等列表排完，再把滚动对到光标行。
    pub(super) fn request_align_preview(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for _ in 0..40 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let Ok(done) = this.update(cx, |this, cx| {
                    if !this.align_to_cursor {
                        return true;
                    }
                    if this.preview.read(cx).list_state().item_count() == 0 {
                        return false;
                    }
                    this.align_preview_to_cursor(cx);
                    this.align_to_cursor = false;
                    true
                }) else {
                    return;
                };
                if done {
                    return;
                }
            }
            // 一直没排完（例如超长文档）：放弃对齐，不再轮询。
            this.update(cx, |this, _| this.align_to_cursor = false).ok();
        })
        .detach();
    }

    /// 把预览滚到编辑器光标所在的块。
    pub(super) fn align_preview_to_cursor(&mut self, cx: &mut Context<Self>) {
        let line = self.editor.read(cx).cursor_position().line as f32;
        let source = self.editor.read(cx).value().to_string();
        if self.outline_dirty {
            self.outline = markdown_scroll_outline(&source);
            self.outline_dirty = false;
        }
        let item = self.outline.item_for_line(line);
        self.scroll_preview_to_item(item, cx);
    }

    /// 预览里选中一段文字后，把源码光标移到它对应的地方（winc 的
    /// source one click away）。
    ///
    /// 预览源与原文只做了同行的改写（`[[链接]]`、行内高亮），行号一一对应，
    /// 所以按字节偏移换算行号是可靠的。
    pub(super) fn locate_source_from_preview(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.preview.read(cx).selected_source_range() else {
            self.save_status = "先在预览里选中一段文字".into();
            cx.notify();
            return;
        };
        let text = self.editor.read(cx).value().to_string();
        if range.start > text.len() {
            self.save_status.clear();
            cx.notify();
            return;
        }
        let line = text[..range.start].bytes().filter(|b| *b == b'\n').count();
        // 只看预览时切回分栏，否则用户看不见光标落在哪里。
        if self.mode == KbMode::Preview {
            self.mode = KbMode::Live;
            self.state.with_mut(|s| {
                s.prefs.general.kb_mode = KbMode::Live.as_str().to_string();
            });
            self.state.persist_prefs();
        }
        self.editor.update(cx, |editor, cx| {
            editor.set_selected_range(range.start..range.start, cx);
        });
        self.save_status = format!("已定位到第 {} 行", line + 1);
        cx.notify();
    }

    /// 编辑后标记脏数据：预览与磁盘都等静默一段再动手。
    ///
    /// 以前这两个动作都挂在 `render()` 里，滚动、光标闪烁、动画都会让整篇
    /// Markdown 重新转换 + 重新排版一次。
    pub(super) fn mark_edited(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.preview_dirty = true;
        self.save_status = "未保存".into();
        if !self.preview_pending {
            self.preview_pending = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PREVIEW_DEBOUNCE).await;
                this.update(cx, |this, cx| {
                    this.preview_pending = false;
                    if this.preview_dirty {
                        this.rebuild_preview_async(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        if !self.save_pending {
            self.save_pending = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(AUTOSAVE_DELAY).await;
                this.update(cx, |this, cx| {
                    this.save_pending = false;
                    if this.dirty {
                        let text = this.editor.read(cx).value().to_string();
                        this.commit_text(&text, cx);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// 把编辑器内容写入当前笔记。磁盘内容被外部改过时不覆盖，而是把手上的
    /// 这版另存为 `*.conflict-<时间戳>.md` 并切过去继续编辑。
    ///
    /// 返回是否真的发生了写入。
    pub(super) fn commit_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(path) = self.current.clone() else {
            self.dirty = false;
            return false;
        };
        if text == self.saved_text {
            self.dirty = false;
            self.save_status = "已保存".into();
            return false;
        }
        if let Ok(on_disk) = read_text(std::path::Path::new(&path))
            && on_disk != self.saved_text
            && on_disk != text
        {
            let conflict = conflict_path(std::path::Path::new(&path));
            if let Err(e) = write_text(&conflict, text) {
                log::warn!("写冲突副本失败: {e}");
                self.save_status = format!("保存失败：{e}");
                return false;
            }
            let name = conflict
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "冲突副本".into());
            let target = conflict.to_string_lossy().to_string();
            self.current = Some(target.clone());
            self.saved_text = text.to_string();
            self.dirty = false;
            self.save_status = format!("文件被外部修改，本版已另存为 {name}");
            self.state.with_mut(|s| s.kb_current_file = Some(target));
            self.reload_files(cx);
            cx.notify();
            return true;
        }
        match write_text(std::path::Path::new(&path), text) {
            Ok(()) => {
                self.saved_text = text.to_string();
                self.dirty = false;
                self.save_status = "已保存".into();
                true
            }
            Err(e) => {
                log::warn!("保存失败: {e}");
                self.save_status = format!("保存失败：{e}");
                false
            }
        }
    }

    /// 关闭窗口 / 切页前把所有未落盘的编辑写掉。
    pub fn flush_pending(&mut self, cx: &mut Context<Self>) {
        if self.current.is_none() {
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        if self.dirty || text != self.saved_text {
            self.commit_text(&text, cx);
        }
    }
}

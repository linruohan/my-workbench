//! 知识库预览滚动同步、缩放与源码编辑器。

use super::preview::{kb_preview_image_source, kb_preview_style};
use super::*;

impl KnowledgePane {
    pub(super) fn spawn_live_scroll_sync(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            // 实时联动只在知识库页面的「实时」模式里有用。看不到时放慢到
            // 400ms，避免常驻 32ms 轮询白白唤醒 UI 线程。
            let mut wait_ms = 32u64;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(wait_ms))
                    .await;
                match this.update(cx, |pane, cx| pane.live_scroll_step(cx)) {
                    Ok(wanted) => wait_ms = if wanted { 32 } else { 400 },
                    Err(_) => break,
                }
            }
        })
        .detach();
    }

    /// 当前是否真需要做编辑区 ↔ 预览的实时联动。
    pub(super) fn live_scroll_wanted(&self) -> bool {
        if self.mode != KbMode::Live || self.current.is_none() {
            return false;
        }
        self.state.with(|s| {
            s.nav == crate::state::AppNav::Knowledge
                || (s.nav == crate::state::AppNav::Settings
                    && s.nav_before_settings == crate::state::AppNav::Knowledge)
        })
    }

    /// 返回是否仍需密集轮询。
    pub(super) fn live_scroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.live_scroll_wanted() {
            return false;
        }
        self.tick_live_scroll(cx);
        true
    }

    pub(super) fn tick_live_scroll(&mut self, cx: &mut Context<Self>) {
        if self.mode != KbMode::Live || self.current.is_none() {
            return;
        }
        let Some(line_height) = self.editor.read(cx).line_height() else {
            return;
        };
        let line_h = f32::from(line_height);
        if line_h <= 0.0 {
            return;
        }

        let (editor_y, editor_min) = {
            let editor = self.editor.read(cx);
            let content_h = editor.content_height_f64();
            let view_h = f64::from(f32::from(editor.input_bounds().size.height));
            let min_y = (view_h - content_h).min(0.0);
            let y = editor.scroll_y_f64().clamp(min_y, 0.0);
            (y as f32, min_y as f32)
        };
        let (preview_px, preview_max) = {
            let list = self.preview.read(cx).list_state();
            let max = f32::from(list.max_offset_for_scrollbar().y).max(0.0);
            let y = (-f32::from(list.scroll_px_offset_for_scrollbar().y)).clamp(0.0, max);
            (y, max)
        };

        let de = (editor_y - self.last_editor_scroll_y).abs();
        let dp = (preview_px - self.last_preview_px).abs();
        if de < 1.0 && dp < 1.0 {
            return;
        }
        // 大纲只在文档变化后重建一次；滚动时直接查缓存。
        //
        // 这里不能无条件 `value().to_string()`：这个 tick 32ms 一拍，5000 字的笔记
        // 等于每秒克隆 31 次整篇正文（含一次大 String 分配与释放），纯滚动时全浪费。
        if self.outline_dirty {
            let source = self.editor.read(cx).value().to_string();
            if source.is_empty() {
                return;
            }
            self.outline = markdown_scroll_outline(&source);
            self.outline_dirty = false;
        }

        const END_PX: f32 = 4.0;
        let editor_at_end = editor_min < -1.0 && editor_y <= editor_min + END_PX;
        let preview_at_end = preview_max > 1.0 && preview_px >= preview_max - END_PX;

        if de >= dp {
            if editor_at_end {
                self.scroll_preview_to_px(preview_max, cx);
            } else {
                let editor_line = (-editor_y / line_h).max(0.0);
                let item = self.outline.item_for_line(editor_line);
                self.scroll_preview_to_item(item, cx);
            }
            self.last_editor_scroll_y = editor_y;
            self.last_preview_px = self.preview_scroll_px(cx);
        } else if preview_at_end {
            self.editor.update(cx, |editor, cx| {
                editor.set_scroll_y_f64(editor_min as f64, cx);
            });
            self.last_preview_px = preview_px;
            self.last_editor_scroll_y = editor_min;
        } else {
            let preview_top = self.preview.read(cx).list_state().logical_scroll_top();
            let preview_item = preview_top.item_ix as f32
                + f32::from(preview_top.offset_in_item) / line_h.max(1.0);
            let line = self.outline.line_for_item(preview_item);
            let y = (-(line * line_h)).clamp(editor_min, 0.0);
            self.editor.update(cx, |editor, cx| {
                editor.set_scroll_y_f64(y as f64, cx);
            });
            self.last_preview_px = preview_px;
            self.last_editor_scroll_y = y;
        }
    }

    pub(super) fn preview_scroll_px(&self, cx: &App) -> f32 {
        let list = self.preview.read(cx).list_state();
        let max = f32::from(list.max_offset_for_scrollbar().y).max(0.0);
        (-f32::from(list.scroll_px_offset_for_scrollbar().y)).clamp(0.0, max)
    }

    pub(super) fn scroll_preview_to_px(&self, px_down: f32, cx: &mut Context<Self>) {
        self.preview.update(cx, |state, cx| {
            let list = state.list_state();
            let max = f32::from(list.max_offset_for_scrollbar().y).max(0.0);
            let y = px_down.clamp(0.0, max);
            list.set_offset_from_scrollbar(point(px(0.), px(-y)));
            cx.notify();
        });
    }

    pub(super) fn scroll_preview_to_item(&self, item: f32, cx: &mut Context<Self>) {
        self.preview.update(cx, |state, cx| {
            let list = state.list_state();
            if list.item_count() == 0 {
                return;
            }
            let max_ix = list.item_count() - 1;
            let ix = (item.floor() as usize).min(max_ix);
            let frac = (item - ix as f32).clamp(0.0, 1.0);
            let item_h = list
                .bounds_for_item(ix)
                .map(|b| b.size.height)
                .unwrap_or(px(0.));
            let offset = item_h * frac;
            list.scroll_to(ListOffset {
                item_ix: ix,
                offset_in_item: offset,
            });
            let max = f32::from(list.max_offset_for_scrollbar().y).max(0.0);
            let y = (-f32::from(list.scroll_px_offset_for_scrollbar().y)).clamp(0.0, max);
            list.set_offset_from_scrollbar(point(px(0.), px(-y)));
            cx.notify();
        });
    }

    pub(super) fn preview_style(&self, cx: &App) -> TextViewStyle {
        let mut style = kb_preview_style(cx.theme(), self.preview_zoom);
        if !self.table_wrap {
            let mut table = style.table.clone();
            table.overflow.x = Some(Overflow::Scroll);
            style = style.table(table);
        }
        style
    }

    pub(super) fn cycle_preview_zoom(&mut self, cx: &mut Context<Self>) {
        self.preview_zoom = if self.preview_zoom >= 1.35 {
            0.9
        } else {
            (self.preview_zoom + 0.1).min(1.35)
        };
        self.preview
            .update(cx, |state, cx| state.invalidate_inline_layout(cx));
        cx.notify();
    }

    pub(super) fn kb_preview(&self, entity: &WeakEntity<KnowledgePane>, cx: &App) -> TextView {
        let entity = entity.clone();
        let note_dir = self
            .current
            .as_ref()
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        let lib_root = self.root();
        let files = self.files.clone();
        TextView::new(&self.preview)
            .scrollable(true)
            .selectable(true)
            .style(self.preview_style(cx))
            .text_size(rems(self.preview_zoom))
            .markdown_extensions(kb_markdown_extensions())
            .image_source(move |uri| {
                kb_preview_image_source(
                    uri.as_ref(),
                    note_dir.as_deref(),
                    lib_root.as_deref(),
                    &files,
                )
            })
            .px_5()
            .py_4()
            .code_block_actions(|code_block, _window, _cx| {
                h_flex()
                    .gap_1()
                    .child(Clipboard::new("kb-copy-block").value(code_block.code()))
            })
            .on_task_toggle({
                let entity = entity.clone();
                move |event, window, cx| kb_toggle_task(&entity, event, window, cx)
            })
            .link({
                let entity = entity.clone();
                move |link: &Link, cx| {
                    let mut out = link.clone();
                    if let Some((note, _)) = parse_wiki_href(link.url.as_str()) {
                        if !note.is_empty() {
                            let found = entity.upgrade().is_some_and(|view| {
                                resolve_wikilink(&note, &view.read(cx).files).is_some()
                            });
                            if !found {
                                out = out.unresolved(true);
                            }
                        }
                    }
                    Some(out)
                }
            })
            .link_tooltip({
                let entity = entity.clone();
                move |url, window, cx| {
                    Tooltip::new(wiki_link_tooltip(url.as_str(), &entity, cx)).build(window, cx)
                }
            })
            .on_link_click(move |url, event, window, cx| {
                if event.is_right_click() {
                    return;
                }
                let url = url.as_str();
                if let Some((note, heading)) = parse_wiki_href(url) {
                    if let Some(view) = entity.upgrade() {
                        view.update(cx, |this, cx| {
                            this.open_wiki_target(&note, heading.as_deref(), window, cx);
                        });
                    }
                    return;
                }
                cx.open_url(url);
            })
    }

    pub(super) fn kb_source_editor(&self, cx: &Context<Self>) -> impl IntoElement {
        // 源码模式跟界面字体/字号走（Obsidian 同款）：底色已随主题，字体也和
        // 右边渲染预览对齐；等宽字体只留给预览里的代码块。
        // 上下 padding 与预览的 `py_4` 一致，分栏滚动时两边内容起点对齐。
        div().size_full().py_4().child(
            Editor::new(&self.editor)
                .h(relative(1.))
                .p_0()
                .border_0()
                .font_family(cx.theme().font_family.clone())
                .text_size(cx.theme().font_size),
        )
    }
}

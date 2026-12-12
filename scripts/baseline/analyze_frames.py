#!/usr/bin/env python3
"""分析 `WB_FRAME_LOG` 的帧日志：滚动窗口内的帧间隔分布。

用法：
    python scripts/baseline/analyze_frames.py <frames.log> [--last-seconds 6]

日志每行是 `<相对微秒>\\t<label>`，相邻两行的差值就是一次帧间隔（GPUI 只在
render 时落一行）。`--last-seconds` 取日志尾部这段时间：滚轮脚本在滚动前会
静置一会儿，尾部窗口正对应「滚动 5 秒」。
"""
from __future__ import annotations

import argparse
import statistics
import sys


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("log")
    parser.add_argument("--last-seconds", type=float, default=6.0)
    parser.add_argument("--stall-ms", type=float, default=300.0)
    args = parser.parse_args()

    stamps: list[int] = []
    labels: dict[str, int] = {}
    with open(args.log, encoding="utf-8") as handle:
        for line in handle:
            line = line.strip()
            if not line:
                continue
            us, _, label = line.partition("\t")
            stamps.append(int(us))
            labels[label] = labels.get(label, 0) + 1

    if len(stamps) < 3:
        print(f"帧日志只有 {len(stamps)} 行，不够分析；确认 WB_FRAME_LOG 已设置且窗口在渲染。")
        return 1

    window_start = stamps[-1] - int(args.last_seconds * 1_000_000)
    window = [us for us in stamps if us >= window_start]
    gaps = [(b - a) / 1000.0 for a, b in zip(window, window[1:])]
    if not gaps:
        print("窗口内没有相邻帧。")
        return 1

    gaps_sorted = sorted(gaps)
    p50 = statistics.median(gaps_sorted)
    p95 = gaps_sorted[min(len(gaps_sorted) - 1, int(len(gaps_sorted) * 0.95))]
    p99 = gaps_sorted[min(len(gaps_sorted) - 1, int(len(gaps_sorted) * 0.99))]
    stalls = [g for g in gaps if g >= args.stall_ms]
    span_s = (window[-1] - window[0]) / 1_000_000

    print(f"帧数 {len(window)}（窗口 {span_s:.2f}s，约 {len(window) / span_s:.0f} fps）")
    print(f"帧间隔 ms：p50={p50:.2f}  p95={p95:.2f}  p99={p99:.2f}  max={max(gaps):.2f}")
    print(f">= {args.stall_ms:g}ms 的卡顿：{len(stalls)} 次" + (f"（最长 {max(stalls):.1f}ms）" if stalls else ""))
    print("按视图：" + "，".join(f"{k or '(空)'}={v}" for k, v in sorted(labels.items())))
    print(f"目标（无 >300ms 重绘）：{'达成' if not stalls else '未达成'}；Markdown 解析次数需另行确认（预览只在内容变化时重排）。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
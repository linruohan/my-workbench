#!/usr/bin/env python3
"""分析 `WB_FRAME_LOG` 的帧日志：滚动窗口内的帧间隔分布。

用法：
    python scripts/baseline/analyze_frames.py <frames.log> [--last-seconds 6]

日志每行是 `<相对微秒>\t<label>`，相邻两行的差值就是一次帧间隔（GPUI 只在
render 时落一行）。`--last-seconds` 取日志尾部这段时间：滚轮脚本在滚动前会
静置一会儿，尾部窗口正对应「滚动 5 秒」。

**间隔不是渲染耗时**：GPUI 按需重绘，两次 render 之间还包含「等下一个输入」
与「32ms 滚动联动节拍」。所以下面按档位分开报，别把 32ms 的节拍当成掉帧：
- `< 10ms`：同一批输入触发的连发帧（真正的渲染成本在这里）
- `25–38ms`：32ms 滚动联动节拍，或滚轮节奏本身
- `38–80ms`：一次节拍被错过（偶发）
- `>= 300ms`：肉眼可见的重绘卡顿（§5 的目标就是这一档为 0）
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

    bursts = [g for g in gaps if g < 10]
    ticks = [g for g in gaps if 25 <= g < 38]
    missed = [g for g in gaps if 38 <= g < 80]
    slow = [g for g in gaps if 80 <= g < args.stall_ms]

    def share(count: int) -> str:
        return f"{count} 帧（{count * 100.0 / len(gaps):.0f}%）"

    print(f"帧数 {len(window)}（窗口 {span_s:.2f}s，平均约 {len(window) / span_s:.0f} fps）")
    print(f"帧间隔 ms：p50={p50:.2f}  p95={p95:.2f}  p99={p99:.2f}  max={max(gaps):.2f}")
    print("分档：")
    print(f"  <10ms 渲染连发   {share(len(bursts))}" + (f"  最快 {min(bursts):.2f}ms" if bursts else ""))
    print(f"  25-38ms 节拍/输入 {share(len(ticks))}")
    print(f"  38-80ms 错过节拍  {share(len(missed))}")
    print(f"  80-{args.stall_ms:g}ms 偏慢     {share(len(slow))}" + (f"  最长 {max(slow):.1f}ms" if slow else ""))
    print(
        f"  >= {args.stall_ms:g}ms 卡顿   {share(len(stalls))}"
        + (f"（最长 {max(stalls):.1f}ms）" if stalls else "")
    )
    print("按视图：" + "，".join(f"{k or '(空)'}={v}" for k, v in sorted(labels.items())))
    verdict = "达成" if not stalls else "未达成"
    print(f"目标（无 >{args.stall_ms:g}ms 重绘）：{verdict}。")
    print("注意：间隔包含「等输入」与 32ms 滚动联动节拍，不是单帧渲染耗时；看 <10ms 那档才是渲染成本。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
---
title: Block editor
description: Build a signal from connected blocks and convert it to and from strategy Python.
order: 45
---

# Block editor

Select **Blocks** above the strategy editor to build a signal on a canvas. Blocks and Python are two views of the same `strategy.py`. Each valid change to the blocks rewrites the Python. Saving, drafts and versions work as in the [strategy editor](editor.md).

| Block | Output | What it reads |
| --- | --- | --- |
| Price | Number | A candle field (open, high, low, close), now or N bars ago. |
| Indicator | Number | Highest, lowest or mean of a field over the previous N bars, excluding the current bar, or % change of a field over N bars. |
| Number | Number | A decimal constant such as `0.02`. |
| Compare | Condition | Input `a` against input `b` with `>`, `<`, `>=` or `<=`. |
| All / Any | Condition | Two or more conditions joined with `and` / `or`. |
| Not | Condition | The opposite of one condition. |
| Long / Short | Signal | The target while its trigger is true. |

Drag from a block's right handle to another block's left handle to connect them. An input that takes one connection keeps the newest. Select a block to edit it below the canvas. Press Delete or select **Delete block** to remove it.

Each candle gets `1` when only the long trigger is true, `-1` when only the short trigger is true, and `0` otherwise, including when both are true. A missing Long or Short block never triggers. Every candle stays flat until the longest lookback has history. A 24-bar window starts deciding at the 25th candle.

## Problems

The Python changes only while every block is connected and valid. Until then the editor lists the problems and **Save as new version** and **Create strategy** stay disabled. A block that does not feed a signal is a problem, as is a loop or an input of the wrong type.

## Converting Python to blocks

**Blocks** opens only Python in the exact form the block editor writes. The converter rebuilds that form from what it read and compares it line by line. On any difference, such as an extra statement, a changed warmup or regrouped parentheses, it stays in Python and names the first line that differs. Nothing is dropped silently. **Replace with block starter** swaps the source for a 24-bar breakout written as blocks.

Block positions are not saved. Reopening a strategy lays the blocks out again from the Python.

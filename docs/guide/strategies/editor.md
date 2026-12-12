---
title: Strategy editor
description: Edit Python source, inspect syntax problems and choose the saved version for a trial.
order: 40
---

# Strategy editor

Open a strategy's **Code** tab and select **Open editor**, or press Ctrl/⌘ K and choose **Edit** and the strategy name. The editor opens in a window of its own, filling the screen: Python on the left, [blocks](blocks.md) on the right. Edit either side and the other follows. Autosuggestions cover local Python names and strategy fields such as `batch.candles[0].close`. Open **Problems** to see incomplete or invalid Python syntax. The panel checks syntax. The runner validates the class and signals during a trial.

| Action | Control |
| --- | --- |
| Find text or replace it in editable source | **Find / Replace** |
| Show completions on demand | **Commands** → **Show completions** |
| Search editor commands | Ctrl/⌘ Shift P |
| Save an edited version | Ctrl/⌘ S or **Save as new version** |
| Open the backtest form | Ctrl/⌘ Enter |

Edits are a local draft until you save. **Discard draft** restores the current saved source after confirmation. The template buttons in the editor's top bar replace the source, after confirmation when there is a draft. **Backtest** opens the strategy's backtests in another window. A read-only starter has no editable draft.

**Versions** shows shortened source hashes and marks the current version. Select an older version to configure a backtest using it. The editor displays source only for the current version. When the draft is dirty, backtests still use the selected saved version.

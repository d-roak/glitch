import type { KeyBinding } from "@codemirror/view"

export function saveStrategyKey(onSave: () => (() => void) | undefined): KeyBinding {
  return {
    key: "Mod-s",
    run: view => {
      const save = onSave()
      if (view.state.readOnly || !save) return false
      save()
      return true
    },
  }
}

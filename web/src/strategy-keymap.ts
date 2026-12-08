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

export function strategyActionKey(key: string, getAction: () => (() => void) | undefined): KeyBinding {
  return {
    key,
    run: () => {
      const action = getAction()
      if (!action) return false
      action()
      return true
    },
  }
}

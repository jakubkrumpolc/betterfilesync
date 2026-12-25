import { useRef, useState } from "react";
import type { SettingsResult } from "../../bindings/SettingsResult";
import type { SettingsView } from "../../bindings/SettingsView";
import { settingsErrorText } from "../../lib/text";

/**
 * A setting that shows a pick at once and saves it behind the screen, one
 * pick after another. If the last one can't be saved, what is on disk shows
 * again. `value` is null until the settings are loaded.
 */
export function useSaved<T>(
  send: (value: T) => Promise<SettingsResult>,
  read: (view: SettingsView) => T,
) {
  const [value, setValue] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const saved = useRef<T | null>(null);
  const saves = useRef(Promise.resolve());
  const picks = useRef(0);

  const loaded = (view: SettingsView) => {
    saved.current = read(view);
    setValue(saved.current);
  };
  const pick = (picked: T) => {
    if (picked === value) return;
    const mine = ++picks.current;
    setValue(picked);
    setError(null);
    const save = async () => {
      const result = await send(picked).catch((e): SettingsResult => {
        console.error("FastFileSync: could not change a setting", e);
        return { type: "rejected", error: { type: "couldNotSave", detail: String(e) } };
      });
      if (result.type === "saved") {
        saved.current = read(result.settings);
      } else if (mine === picks.current) {
        setValue(saved.current);
        setError(settingsErrorText(result.error));
      }
    };
    saves.current = saves.current.then(save);
  };
  return { value, error, loaded, pick };
}

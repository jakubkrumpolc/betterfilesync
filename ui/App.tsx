import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";

// Placeholder shell; replaced by the real view router in Task 11.
export default function App() {
  const [version, setVersion] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    invoke<string>("app_version").then(async (v) => {
      if (cancelled) return;
      setVersion(v);
      await getCurrentWindow().show();
    });
    return () => {
      cancelled = true;
    };
  }, []);

  return <main>{version ? `FileSync ${version}` : ""}</main>;
}

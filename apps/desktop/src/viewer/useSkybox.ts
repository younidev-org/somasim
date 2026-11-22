// Keep the viewport preference across scenes and app launches.
import { useState } from "react";

const storageKey = "somasim.skybox";
export const skyboxOptions = { off: "Off", studio: "Studio", light: "Light", midnight: "Midnight" } as const;
export type SkyboxPreset = keyof typeof skyboxOptions;

export function useSkybox() {
  const [skybox, setSkybox] = useState<SkyboxPreset>(() => {
    try {
      const saved = localStorage.getItem(storageKey);
      if (saved && Object.hasOwn(skyboxOptions, saved)) return saved as SkyboxPreset;
    } catch {
      // Storage may be unavailable in a restricted webview.
    }
    return "off";
  });

  function selectSkybox(preset: SkyboxPreset) {
    setSkybox(preset);
    try {
      localStorage.setItem(storageKey, preset);
    } catch {
      // Apply the choice for the current window even without storage.
    }
  }

  return { skybox, selectSkybox };
}

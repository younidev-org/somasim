// Keep the webview palette and native title bar in sync with the saved preference.
import { useLayoutEffect, useState } from "react";
import { studioApi } from "../studioApi";
import type { Theme } from "../types";

const themeKey = "somasim.theme";

function initialTheme(): Theme {
  try {
    const saved = localStorage.getItem(themeKey);
    if (saved === "light" || saved === "dark") return saved;
  } catch {
    // Storage can be unavailable in a restricted webview.
  }
  return matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function useTheme() {
  const [theme, setTheme] = useState(initialTheme);
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    void studioApi.setWindowTheme(theme).catch(error => {
      console.warn("Could not update the native window theme:", error);
    });
  }, [theme]);

  function toggleTheme() {
    const next = theme === "dark" ? "light" : "dark";
    setTheme(next);
    try {
      localStorage.setItem(themeKey, next);
    } catch {
      // The current window can still use the selected theme.
    }
  }

  return { theme, toggleTheme };
}

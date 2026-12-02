import { ref, watch } from "vue";
import { safeLocalStorage } from "../utils/device";

export type ThemeMode = "system" | "light" | "dark";

const THEME_KEY = "taskReminderAdmin.theme";
const mode = ref<ThemeMode>((safeLocalStorage()?.getItem(THEME_KEY) as ThemeMode) || "system");
const media = typeof window !== "undefined" ? window.matchMedia?.("(prefers-color-scheme: light)") : undefined;

function apply() {
  const light = mode.value === "light" || (mode.value === "system" && Boolean(media?.matches));
  document.documentElement.classList.toggle("light-theme", light);
}

watch(mode, (value) => {
  safeLocalStorage()?.setItem(THEME_KEY, value);
  apply();
});
media?.addEventListener?.("change", apply);

export function useTheme() {
  apply();
  function cycle() {
    mode.value = mode.value === "system" ? "light" : mode.value === "light" ? "dark" : "system";
  }
  return { mode, cycle };
}

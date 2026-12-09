// 版本更新日志弹窗状态（模块级单例，v3.2.4）。
import { computed, ref } from "vue";
import { LAST_SEEN_VERSION_KEY, loadChangelog, shouldHighlightChangelog } from "../changelog";
import { safeStorage } from "../safeStorage";

const open = ref(false);
const selected = ref<string | null>(null);
const currentVersion = ref("");
const lastSeen = ref<string | null>(safeStorage.getItem(LAST_SEEN_VERSION_KEY));

const entries = computed(() => loadChangelog());
/** 升级后本版本说明还没看过：标题栏版本号旁显示“新”。 */
const fresh = computed(() => shouldHighlightChangelog(lastSeen.value, currentVersion.value, entries.value));

const markSeen = () => {
  if (!currentVersion.value) return;
  lastSeen.value = currentVersion.value;
  safeStorage.setItem(LAST_SEEN_VERSION_KEY, currentVersion.value);
};

/** 主窗口拿到版本号后调用：首次安装只记录当前版本，不提示。 */
const initChangelog = (version: string) => {
  currentVersion.value = version;
  if (version && !lastSeen.value) markSeen();
};

const openChangelog = (version?: string | null) => {
  const list = entries.value;
  const wanted = version ?? currentVersion.value;
  selected.value = list.find(entry => entry.version === wanted)?.version ?? list[0]?.version ?? null;
  open.value = true;
  if (!version || version === currentVersion.value) markSeen();
};

const closeChangelog = () => {
  open.value = false;
};

export const useChangelog = () => ({
  open,
  selected,
  entries,
  currentVersion,
  fresh,
  initChangelog,
  openChangelog,
  closeChangelog
});

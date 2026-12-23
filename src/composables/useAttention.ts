// “今天”页“需要关注”与工作台角标（v3.2.26，模块级单例）：只在主窗口运行。
//
// 数据来源在 `workbench/registry.ts` 的 `WORKBENCH_ATTENTION` 登记，每个账号一个实例，切换账号即丢弃。
// 请求量：启动后核对一次（序号没变的不取明细），之后由服务端的改动通知触发；窗口激活时最多 30 分钟核对一次。
import { computed, nextTick, ref, shallowReactive, watch } from "vue";
import { dateKey } from "../format";
import { safeStorage } from "../safeStorage";
import {
  ignoreAttention,
  parseIgnored,
  pruneIgnored,
  todoStateKey,
  visibleAttention,
  type AttentionItem,
  type AttentionSource,
  type IgnoredAttention,
  type TodoState
} from "../workbench/attention";
import { createRefreshQueue, type RefreshQueue } from "../workbench/refreshQueue";
import { WORKBENCH_ATTENTION } from "../workbench/registry";
import { inventory } from "../workbench/sdk";
import { useAppData } from "./useAppData";
import { useCloud } from "./useCloud";
import { useWorkbench } from "./useWorkbench";

/** 启动后先显示本机缓存，过一会儿再请求，不和启动时的其他请求抢。 */
const START_DELAY_MS = 5000;
const STALE_MS = 30 * 60 * 1000;
const DAY_CHECK_MS = 60 * 1000;
const OFF_KEY = "workbench.attentionOff";

const readJson = (key: string): unknown => {
  try {
    return JSON.parse(safeStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
};

interface Running {
  source: AttentionSource;
  queue: RefreshQueue;
  unlisten: (() => void) | null;
}

const { cloudStatus } = useCloud();
const { appMap, load: loadCatalog, setBadge } = useWorkbench();
const { dataVersion } = useAppData();

const started = ref(false);
let firstRefreshAt = 0;
const today = ref(dateKey(new Date()));
/** 关掉了的应用（本机，不分账号）。 */
const offValue = readJson(OFF_KEY);
const off = ref<string[]>(Array.isArray(offValue) ? offValue.filter(key => typeof key === "string") : []);
const running = shallowReactive(new Map<string, Running>());
/** 来源的数据变化后加一，驱动重新计算。 */
const revision = ref(0);
const todoStates = ref<Record<string, TodoState>>({});
const ignored = ref<IgnoredAttention>({});

/** 当前账号；本地模式或没登录时为空。 */
const account = computed(() => {
  const status = cloudStatus.value;
  return status?.mode === "cloud" && status.loggedIn && status.userId ? `${status.serverUrl ?? ""}|${status.userId}` : "";
});
const ignoredKey = () => `workbench.attentionIgnored.${account.value}`;

const items = computed<AttentionItem[]>(() => {
  void revision.value;
  return [...running.values()].flatMap(({ source }) => source.items(today.value));
});
const visible = computed(() => visibleAttention(items.value, ignored.value, todoStates.value));
/** 有来源连不上时，显示上次同步的时间（取最早的）。 */
const staleSince = computed(() => {
  void revision.value;
  const stale = [...running.values()].map(({ source }) => source.state()).filter(state => !state.online && state.syncedAt);
  return stale.map(state => state.syncedAt).sort()[0] ?? "";
});

const saveIgnored = (next: IgnoredAttention) => {
  ignored.value = next;
  safeStorage.setItem(ignoredKey(), JSON.stringify(next));
};

const stopSource = (key: string) => {
  const entry = running.get(key);
  if (!entry) return;
  running.delete(key);
  entry.queue.stop();
  entry.source.dispose();
  entry.unlisten?.();
  setBadge(key, 0);
};

/** 创建一个应用的数据来源；`owner` 是发起时的账号，中途换了账号就放弃。 */
const startSource = async (key: string, owner: string) => {
  const source = await WORKBENCH_ATTENTION[key](cloudStatus.value?.userId ?? "");
  if (account.value !== owner || running.has(key) || !wanted.value.includes(key)) {
    source.dispose();
    return;
  }
  const refresh = async (ids?: string[]) => {
    try {
      await source.refresh(ids);
    } catch (error) {
      console.warn(`[attention] 刷新 ${key} 失败`, error);
    }
    if (running.get(key)?.source !== source) return;
    revision.value += 1;
    if (source.state().online) {
      const next = pruneIgnored(ignored.value, key, source.items(today.value));
      if (Object.keys(next).length !== Object.keys(ignored.value).length) saveIgnored(next);
    }
  };
  const entry: Running = { source, queue: createRefreshQueue(refresh), unlisten: null };
  running.set(key, entry);
  await source.restore();
  if (running.get(key) !== entry) return;
  revision.value += 1;
  try {
    const unlisten = await source.listen(id => entry.queue.push(id));
    if (running.get(key) === entry) entry.unlisten = unlisten;
    else return unlisten();
  } catch (error) {
    console.warn(`[attention] 监听 ${key} 的改动失败`, error);
  }
  window.setTimeout(entry.queue.now, Math.max(0, firstRefreshAt - Date.now()));
};

/** 应该运行的应用：云端模式、已上架且没有关掉。 */
const wanted = computed(() =>
  started.value && account.value
    ? Object.keys(WORKBENCH_ATTENTION).filter(key => appMap.value.has(key) && !off.value.includes(key))
    : []
);

const reconcile = (keys: string[], owner: string) => {
  for (const key of [...running.keys()]) if (!keys.includes(key)) stopSource(key);
  for (const key of keys) {
    if (running.has(key)) continue;
    startSource(key, owner).catch(error => console.warn(`[attention] 加载 ${key} 失败`, error));
  }
};

let todoSeq = 0;
const loadTodoStates = async () => {
  const todos = items.value.flatMap(item => (item.todo ? [item.todo] : []));
  const seq = (todoSeq += 1);
  if (!todos.length) return;
  let states: TodoState[];
  try {
    states = await inventory.todoStates(todos.map(({ itemId, kind, date }) => ({ itemId, kind, date })));
  } catch (error) {
    // 查不到时照常显示，重复点“加入待办”也不会生成两条。
    console.warn("[attention] 读取待办状态失败", error);
    states = todos.map(() => "none");
  }
  if (seq !== todoSeq) return;
  todoStates.value = Object.fromEntries(todos.map((todo, index) => [todoStateKey(todo), states[index] ?? "none"]));
};

const onFocus = () => {
  today.value = dateKey(new Date());
  if (Date.now() < firstRefreshAt) return;
  for (const { source, queue } of running.values()) {
    const { syncedAt } = source.state();
    if (!syncedAt || Date.now() - Date.parse(syncedAt) > STALE_MS) queue.push(null);
  }
};

/** 主窗口初始化完成后调用一次。 */
const startAttention = () => {
  if (started.value) return;
  firstRefreshAt = Date.now() + START_DELAY_MS;
  watch(
    account,
    () => {
      for (const key of [...running.keys()]) stopSource(key);
      todoStates.value = {};
      ignored.value = account.value ? parseIgnored(readJson(ignoredKey())) : {};
      // 上架情况与“打开应用”都要用目录，没打开过工作台时也先加载；打开过的由 useWorkbench 自己重新加载。
      if (account.value) void nextTick(() => loadCatalog());
    },
    { immediate: true, flush: "sync" }
  );
  watch(wanted, keys => reconcile(keys, account.value));
  watch([items, dataVersion], () => void loadTodoStates());
  watch(visible, list => {
    for (const key of Object.keys(WORKBENCH_ATTENTION)) setBadge(key, list.filter(item => item.app === key).length);
  });
  window.setInterval(() => (today.value = dateKey(new Date())), DAY_CHECK_MS);
  window.addEventListener("focus", onFocus);
  started.value = true;
};

const addTodo = async (item: AttentionItem) => {
  if (!item.todo) return null;
  const { itemId, kind, date, title, content } = item.todo;
  const result = await inventory.createTodo({ itemId, kind, date, title, content });
  todoStates.value = { ...todoStates.value, [todoStateKey(item.todo)]: "active" };
  return result;
};

export const useAttention = () => ({
  items: visible,
  staleSince,
  /** 已完成或删除过对应待办的，不再提供“加入待办”。 */
  canAddTodo: (item: AttentionItem) => Boolean(item.todo && todoStates.value[todoStateKey(item.todo)] === "none"),
  addTodo,
  ignore: (item: AttentionItem) => saveIgnored(ignoreAttention(ignored.value, item)),
  isEnabled: (key: string) => !off.value.includes(key),
  /** 恢复默认：全部开启。 */
  resetEnabled: () => {
    off.value = [];
    safeStorage.removeItem(OFF_KEY);
  },
  setEnabled: (key: string, enabled: boolean) => {
    off.value = enabled ? off.value.filter(item => item !== key) : [...new Set([...off.value, key])];
    safeStorage.setItem(OFF_KEY, JSON.stringify(off.value));
  },
  startAttention
});

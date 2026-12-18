<template>
  <Modal :open="true" :title="title" hide-footer @close="emit('close')">
    <DriveGate>
      <div class="drv-target">
        <select v-if="!fixed" v-model="key" class="input" aria-label="选择微盘">
          <option v-for="space in state.spaces" :key="space.key" :value="space.key">{{ spaceLabel(space) }}</option>
        </select>

        <nav class="drv-crumbs" aria-label="当前位置">
          <button type="button" class="drv-crumb" :disabled="!folderId" @click="folderId = null">全部文件</button>
          <template v-for="folder in path" :key="folder.id">
            <span aria-hidden="true">›</span>
            <button type="button" class="drv-crumb" :disabled="folder.id === folderId" @click="folderId = folder.id">{{ folder.name }}</button>
          </template>
        </nav>

        <div class="drv-target-list">
          <button v-for="folder in folders" :key="folder.id" type="button" class="drv-target-item" @click="folderId = folder.id">
            <FileThumb :name="folder.name" folder />
            <span class="drv-name">{{ folder.name }}</span>
            <span class="drv-faint">›</span>
          </button>
          <p v-if="state.errors[key] && !snapshot" class="drv-hint drv-error" role="alert">{{ state.errors[key] }}</p>
          <p v-else-if="!snapshot" class="drv-hint">正在加载…</p>
          <p v-else-if="!folders.length" class="drv-hint">没有子文件夹，将放到当前位置</p>
        </div>

        <form v-if="creating" class="drv-inline-form" @submit.prevent="create">
          <input ref="nameInput" v-model="folderName" class="input" maxlength="120" placeholder="文件夹名称" aria-label="文件夹名称" />
          <button type="submit" class="button secondary" :disabled="busy">创建</button>
          <button type="button" class="button ghost" @click="creating = false">取消</button>
        </form>
        <p v-if="error" class="drv-error" role="alert">{{ error }}</p>

        <div class="drv-modal-actions">
          <button v-if="!creating" type="button" class="button ghost" :disabled="!snapshot" @click="startCreate">
            <Ico :d="ICONS.folderPlus" :size="14" />新建文件夹
          </button>
          <span class="drv-spacer"></span>
          <button type="button" class="button secondary" @click="emit('close')">取消</button>
          <button type="button" class="button" :disabled="!snapshot || busy" @click="confirm">{{ busy ? "请稍候…" : confirmText }}</button>
        </div>
      </div>
    </DriveGate>
  </Modal>
</template>

<script setup lang="ts">
// 选择存放位置：存入微盘、移动与复制共用。确认时等待调用方完成，失败时留在这里显示原因。
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { ICONS } from "../icons";
import { childrenOf, folderPath, nameError, sortNodes, withDescendants } from "../logic";
import { createFolder, errorText, rememberTarget, state, watchSpace } from "../store";
import { PERSONAL_KEY, type DriveSpace } from "../types";
import DriveGate from "./DriveGate.vue";
import FileThumb from "./FileThumb.vue";
import Ico from "./Ico.vue";

const props = defineProps<{
  title: string;
  confirmText: string;
  /** 默认打开哪个微盘。 */
  initialKey: string;
  /** 只能选这个微盘里的文件夹（移动）。 */
  fixed?: boolean;
  /** 正在移动的项：它们自己与下级不能当目标。 */
  moving?: string[];
  submit: (key: string, folderId: string | null) => Promise<unknown>;
}>();
const emit = defineEmits<{ close: []; done: [key: string] }>();

const key = ref(props.initialKey);
const folderId = ref<string | null>(null);
const creating = ref(false);
const folderName = ref("");
const nameInput = ref<HTMLInputElement | null>(null);
const busy = ref(false);
const error = ref("");

const spaceLabel = (space: DriveSpace) =>
  space.key === PERSONAL_KEY || space.conversationKind === "transfer"
    ? space.name
    : `${space.conversationKind === "direct" ? "私聊" : "会话"} · ${space.name}`;
const snapshot = computed(() => state.snapshots[key.value]);
const path = computed(() => folderPath(snapshot.value?.nodes ?? [], folderId.value));
const folders = computed(() => {
  const nodes = snapshot.value?.nodes ?? [];
  const blocked = withDescendants(nodes, props.moving ?? []);
  return sortNodes(childrenOf(nodes, folderId.value).filter(node => node.kind === "folder" && !blocked.has(node.id)), "name");
});

let stop: (() => void) | null = null;
watch(
  () => [key.value, state.phase] as const,
  ([value, phase]) => {
    stop?.();
    stop = null;
    if (phase !== "ready") return;
    // 默认的会话可能已经退出：改用我的微盘。
    if (!state.spaces.some(space => space.key === value)) {
      if (value !== PERSONAL_KEY) key.value = PERSONAL_KEY;
      return;
    }
    folderId.value = null;
    error.value = "";
    stop = watchSpace(value);
  },
  { immediate: true }
);
// 所在文件夹被别人删除时回到根目录。
watch(path, value => {
  if (folderId.value && snapshot.value && !value.length) folderId.value = null;
});
onBeforeUnmount(() => stop?.());

const startCreate = () => {
  creating.value = true;
  folderName.value = "";
  void nextTick(() => nameInput.value?.focus());
};

const run = async (task: () => Promise<void>) => {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await task();
  } catch (caught) {
    error.value = errorText(caught);
  } finally {
    busy.value = false;
  }
};

const create = () =>
  run(async () => {
    const invalid = nameError(folderName.value);
    if (invalid) throw new Error(invalid);
    const { ids } = await createFolder(key.value, folderId.value, folderName.value);
    creating.value = false;
    folderId.value = ids[0] ?? folderId.value;
  });

const confirm = () =>
  run(async () => {
    await props.submit(key.value, folderId.value);
    // 默认的会话没有微盘（文件传输助手）时只能存到我的微盘，不算用户改了习惯。
    if (!props.fixed && state.spaces.some(space => space.key === props.initialKey)) rememberTarget(key.value);
    emit("done", key.value);
    emit("close");
  });
</script>

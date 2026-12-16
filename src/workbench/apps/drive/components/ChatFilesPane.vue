<template>
  <div class="drv-pane">
    <div class="drv-tools">
      <div class="search-field drv-search">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="ICONS.search" /></svg>
        <input v-model="keyword" class="input" maxlength="100" placeholder="搜索文件名" aria-label="搜索聊天文件" />
      </div>
      <div class="segmented">
        <button v-for="item in KINDS" :key="item.key" type="button" class="segmented-item" :class="{ active: kind === item.key }" @click="kind = item.key">
          {{ item.label }}
        </button>
      </div>
    </div>
    <div v-if="selected.size" class="drv-selection" role="status">
      <span>已选 {{ selected.size }} 项</span>
      <span class="drv-spacer"></span>
      <button type="button" class="button drv-sm" @click="saving = sourcesOf([...selected])">存入微盘</button>
      <button type="button" class="button ghost drv-sm" @click="selected.clear()">取消</button>
    </div>

    <div class="drv-scroll">
      <p v-if="error" class="drv-hint drv-error" role="alert">
        {{ error }} <button type="button" class="button ghost drv-sm" @click="load(false)">重试</button>
      </p>
      <p v-else-if="!items.length" class="drv-hint">
        {{ loading ? "正在加载…" : keyword.trim() || kind ? "没有匹配的文件" : "这个会话还没有发过图片或文件" }}
      </p>
      <ul class="drv-list">
        <li v-for="item in items" :key="item.id" class="drv-row" :class="{ 'is-selected': selected.has(item.id) }" @contextmenu.prevent.stop="openMenu($event, item)">
          <input type="checkbox" class="drv-check" :checked="selected.has(item.id)" :disabled="!item.attachment?.available" :aria-label="`选择 ${item.content}`" @change="toggle(item.id)" />
          <button type="button" class="drv-main" :title="item.content" @click="open(item)">
            <FileThumb :name="item.content" :source="sourceOf(item)" :file="item.attachment" />
            <span class="drv-text">
              <span class="drv-name">{{ item.content }}</span>
              <span class="drv-faint drv-ellipsis">
                {{ item.attachment?.available ? formatFileSize(item.attachment.size) : "已被清理" }} · {{ item.senderName }} · {{ formatListTime(item.createdAt) }}
              </span>
            </span>
          </button>
          <button type="button" class="drv-icon-btn" :aria-label="`${item.content} 的更多操作`" title="更多操作" @click.stop="openMenu($event, item)">
            <Ico :d="ICONS.more" />
          </button>
        </li>
      </ul>
      <div v-if="hasMore && items.length" class="drv-more">
        <button type="button" class="button ghost" :disabled="loading" @click="load(true)">{{ loading ? "正在加载…" : "加载更早的文件" }}</button>
      </div>
    </div>

    <DriveSaveModal v-if="saving" :sources="saving" :conversation-id="spaceKey" @close="saving = null" @done="onSaved" />
    <ImageViewer v-if="previewId !== null" :images="images" :initial="String(previewId)" @close="previewId = null" />
    <div v-if="toast" class="drv-toast" role="status">{{ toast }}</div>
  </div>
</template>

<script setup lang="ts">
// 本会话发过的图片与文件：可搜索、定位到原消息、存入微盘。
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import ImageViewer from "../../../../components/ImageViewer.vue";
import { formatFileSize, formatListTime } from "../../../../chat";
import type { ViewerImage } from "../../../../imageViewer";
import { drive, useContextMenu } from "../../../sdk";
import type { ChatMessage } from "../../../../types";
import { fileActions, useNotice } from "../actions";
import { ICONS } from "../icons";
import { errorText, loadChatFiles } from "../store";
import type { DriveImportSource, DriveSource } from "../types";
import DriveSaveModal from "./DriveSaveModal.vue";
import FileThumb from "./FileThumb.vue";
import Ico from "./Ico.vue";

const props = defineProps<{ spaceKey: string }>();
const emit = defineEmits<{ locate: [source: DriveSource] }>();

const KINDS = [
  { key: "", label: "全部" },
  { key: "image", label: "图片" },
  { key: "file", label: "文件" }
] as const;

const { showContextMenu } = useContextMenu();
const { toast, notice, run } = useNotice();
const keyword = ref("");
const kind = ref<"" | "image" | "file">("");
const items = ref<ChatMessage[]>([]);
const hasMore = ref(false);
const loading = ref(false);
const error = ref("");
const selected = reactive(new Set<number>());
const saving = ref<DriveImportSource[] | null>(null);
const previewId = ref<number | null>(null);

const sourceOf = (item: ChatMessage) => ({ conversationId: item.conversationId, messageId: item.id });
const sourcesOf = (ids: number[]): DriveImportSource[] =>
  // 按发送先后存入。
  ids.sort((a, b) => a - b).map(messageId => ({ type: "message", conversationId: props.spaceKey, messageId }));

let sequence = 0;
const load = async (append: boolean) => {
  const current = ++sequence;
  loading.value = true;
  error.value = "";
  try {
    const page = await loadChatFiles(props.spaceKey, {
      q: keyword.value,
      kind: kind.value,
      beforeId: append ? items.value[items.value.length - 1]?.id : undefined
    });
    if (current !== sequence) return;
    items.value = append ? [...items.value, ...page.messages] : page.messages;
    hasMore.value = page.hasMore;
    const ids = new Set(items.value.map(item => item.id));
    for (const id of selected) if (!ids.has(id)) selected.delete(id);
  } catch (caught) {
    if (current === sequence) error.value = `读取聊天文件失败：${errorText(caught)}`;
  } finally {
    if (current === sequence) loading.value = false;
  }
};

let timer: ReturnType<typeof setTimeout> | undefined;
const loadSoon = () => {
  clearTimeout(timer);
  timer = setTimeout(() => void load(false), 300);
};
watch(keyword, loadSoon);
watch(kind, () => void load(false));

let unlisten: (() => void) | undefined;
let disposed = false;
onMounted(async () => {
  void load(false);
  const stop = await drive.onChatFilesChanged(props.spaceKey, loadSoon).catch(() => undefined);
  if (disposed) stop?.();
  else unlisten = stop;
});
onBeforeUnmount(() => {
  disposed = true;
  sequence += 1;
  clearTimeout(timer);
  unlisten?.();
});

const toggle = (id: number) => {
  if (!selected.delete(id)) selected.add(id);
};

const open = (item: ChatMessage) => {
  if (item.msgType === "image" && item.attachment?.available) previewId.value = item.id;
  else emit("locate", sourceOf(item));
};

const onSaved = () => {
  selected.clear();
  notice("已存入微盘");
};

const openMenu = (event: MouseEvent, item: ChatMessage) => {
  const file = item.attachment;
  showContextMenu(event, [
    { label: "定位到聊天", action: () => emit("locate", sourceOf(item)) },
    ...(file?.available
      ? [
          { label: "存入微盘…", action: () => (saving.value = sourcesOf([item.id])) },
          ...fileActions(sourceOf(item), file, item.content, run)
        ]
      : [])
  ]);
};

const images = computed<ViewerImage[]>(() =>
  items.value.flatMap(item => {
    const file = item.attachment;
    if (item.msgType !== "image" || !file?.available) return [];
    const source = sourceOf(item);
    return [
      {
        key: String(item.id),
        name: item.content,
        load: () => drive.fileUrl(source, file),
        copy: () => drive.copyImage(source, file.sha256),
        save: () => drive.saveFile(source, file.sha256, item.content)
      }
    ];
  })
);

defineExpose({
  handleEscape: () => {
    if (previewId.value !== null) previewId.value = null;
    else if (selected.size) selected.clear();
    else return false;
    return true;
  }
});
</script>

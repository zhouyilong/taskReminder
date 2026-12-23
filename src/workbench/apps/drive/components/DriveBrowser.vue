<template>
  <div ref="root" class="drv-browser" :class="{ 'is-compact': compact }">
    <div v-if="!picking" class="drv-bar">
      <div class="segmented" role="tablist" aria-label="微盘内容">
        <button v-for="item in tabs" :key="item.key" type="button" role="tab" class="segmented-item" :class="{ active: tab === item.key }" :aria-selected="tab === item.key" @click="tab = item.key">
          {{ item.label }}
        </button>
      </div>
      <span class="drv-spacer"></span>
      <template v-if="tab === 'files'">
        <button type="button" class="button secondary drv-sm" title="新建文件夹" :disabled="!snapshot || !state.online" @click="startCreate">
          <Ico :d="ICONS.folderPlus" :size="14" /><span class="drv-label">新建文件夹</span>
        </button>
        <button type="button" class="button drv-sm" :disabled="!snapshot || !state.online" @click="pickAndUpload">
          <Ico :d="ICONS.upload" :size="14" />上传
        </button>
      </template>
    </div>

    <ChatFilesPane v-if="tab === 'chat'" ref="chatPane" :key="chatKey" :space-key="chatKey" @locate="emit('locate', $event)" />
    <TrashPane v-else-if="tab === 'trash'" :key="spaceKey" :space-key="spaceKey" />
    <div v-else class="drv-pane">
      <div class="drv-tools">
        <nav class="drv-crumbs" aria-label="当前位置">
          <button type="button" class="drv-crumb" :disabled="!folderId && !keyword" @click="openFolder(null)">全部文件</button>
          <template v-for="folder in path" :key="folder.id">
            <span aria-hidden="true">›</span>
            <button type="button" class="drv-crumb" :disabled="folder.id === folderId && !keyword" @click="openFolder(folder.id)">{{ folder.name }}</button>
          </template>
        </nav>
        <span class="drv-spacer"></span>
        <div class="search-field drv-search">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="ICONS.search" /></svg>
          <input v-model="keyword" class="input" maxlength="100" placeholder="搜索整个微盘" aria-label="搜索微盘" />
        </div>
        <select v-model="sort" class="input drv-sort" aria-label="排序方式">
          <option v-for="(label, value) in SORT_LABELS" :key="value" :value="value">{{ label }}</option>
        </select>
        <button type="button" class="drv-icon-btn" :title="grid ? '切换为列表' : '切换为网格'" :aria-label="grid ? '切换为列表' : '切换为网格'" @click="grid = !grid">
          <Ico :d="grid ? ICONS.list : ICONS.grid" />
        </button>
      </div>

      <div v-if="selected.length && !picking" class="drv-selection" role="status">
        <span>已选 {{ selected.length }} 项</span>
        <span class="drv-spacer"></span>
        <button v-if="canShare" type="button" class="button secondary drv-sm" @click="sharing = selected">
          <Ico :d="ICONS.share" :size="14" />分享
        </button>
        <button v-if="selectedFiles.length" type="button" class="button secondary drv-sm" @click="sending = selectedFiles">发送到聊天</button>
        <button v-if="selectedFiles.length" type="button" class="button secondary drv-sm" @click="copying = selectedFiles">复制到…</button>
        <button v-if="canManageSelected" type="button" class="button secondary drv-sm" @click="moving = selected">移动</button>
        <button v-if="canManageSelected" type="button" class="button ghost drv-sm is-danger" @click="deleting = selected">删除</button>
        <button type="button" class="button ghost drv-sm" @click="clearSelection">取消</button>
      </div>

      <div v-if="!state.online" class="drv-offline" role="status">
        <Ico :d="ICONS.offline" :size="14" /><span>连接中断，恢复后自动刷新</span>
        <button type="button" class="button ghost drv-sm" @click="loadSnapshot(spaceKey)">重试</button>
      </div>

      <ul v-if="uploads.length" class="drv-uploads" aria-label="上传">
        <li v-for="item in uploads" :key="item.id">
          <span class="drv-name" :title="item.name">{{ item.name }}</span>
          <template v-if="item.error">
            <span class="drv-error drv-ellipsis" role="alert" :title="item.error">{{ item.error }}</span>
            <button type="button" class="button ghost drv-sm" @click="dismissUpload(item.id)">知道了</button>
          </template>
          <template v-else>
            <progress :value="item.progress ?? 0" max="100" :aria-label="`${item.name} 上传进度`" />
            <span class="drv-faint">{{ item.progress === null ? "等待中" : `${item.progress}%` }}</span>
          </template>
        </li>
      </ul>

      <form v-if="creating" class="drv-inline-form" @submit.prevent="create">
        <FileThumb name="" folder />
        <input ref="createInput" v-model="folderName" class="input" maxlength="120" placeholder="文件夹名称" aria-label="文件夹名称" @keydown.esc.stop="creating = false" />
        <button type="submit" class="button secondary drv-sm">创建</button>
        <button type="button" class="button ghost drv-sm" @click="creating = false">取消</button>
      </form>

      <div class="drv-scroll">
        <p v-if="!snapshot" class="drv-hint" :class="{ 'drv-error': error }">
          {{ error || "正在加载…" }}
          <button v-if="error" type="button" class="button ghost drv-sm" @click="loadSnapshot(spaceKey)">重试</button>
        </p>
        <p v-else-if="!rows.length" class="drv-hint">
          <template v-if="keyword.trim()">没有匹配的文件</template>
          <template v-else-if="picking || folderId">这个文件夹是空的</template>
          <template v-else-if="spaceKey === PERSONAL_KEY">还没有文件。上传或把文件拖进来，也可以在聊天里右键图片或文件，选“存入微盘”</template>
          <template v-else>还没有文件。会话成员上传、存入的文件都会在这里，所有成员都能查看</template>
        </p>
        <ul v-else class="drv-list" :class="{ 'is-grid': grid }">
          <li v-for="node in rows" :key="node.id" class="drv-row" :class="{ 'is-selected': isSelected(node.id) }" @contextmenu.prevent.stop="openMenu($event, node)">
            <input
              v-if="!picking || node.kind === 'file'"
              type="checkbox"
              class="drv-check"
              :checked="isSelected(node.id)"
              :disabled="picking && !node.file?.available"
              :aria-label="`选择 ${node.name}`"
              @change="toggle(node)"
            />
            <form v-if="renaming?.id === node.id" class="drv-inline-form is-rename" @submit.prevent="rename">
              <input ref="renameInput" v-model="newName" class="input" maxlength="120" aria-label="新名称" @keydown.esc.stop="renaming = null" @blur="rename" />
            </form>
            <button v-else type="button" class="drv-main" :title="node.name" @click="open(node)" @dblclick="reveal(node)">
              <FileThumb :name="node.name" :folder="node.kind === 'folder'" :source="sourceOf(node)" :file="node.file" />
              <span class="drv-text">
                <span class="drv-name">{{ node.name }}</span>
                <span class="drv-faint drv-ellipsis">{{ describe(node) }}</span>
              </span>
            </button>
            <button v-if="!picking" type="button" class="drv-icon-btn" :aria-label="`${node.name} 的更多操作`" title="更多操作" @click.stop="openMenu($event, node)">
              <Ico :d="ICONS.more" />
            </button>
          </li>
        </ul>
      </div>

      <footer v-if="snapshot && !picking" class="drv-usage">
        <span class="drv-faint">{{ snapshot.space.fileCount }} 个文件 · {{ usageText(snapshot.space) }}</span>
        <span v-if="snapshot.space.quotaBytes" class="drv-meter" aria-hidden="true"><i :class="{ 'is-full': ratio > 0.9 }" :style="{ width: `${ratio * 100}%` }"></i></span>
      </footer>
    </div>

    <div v-if="dragging" class="drv-drop" aria-hidden="true">松开鼠标，上传到{{ currentName }}</div>
    <!-- 聊天侧栏（compact）里由聊天输入框上方的进度条显示。 -->
    <DownloadBar v-if="!compact" />
    <div v-if="toast" class="drv-toast" role="status">{{ toast }}</div>

    <DriveTargetModal
      v-if="moving"
      title="移动到"
      confirm-text="移动到这里"
      fixed
      :initial-key="spaceKey"
      :moving="moving.map(node => node.id)"
      :submit="(key, target) => moveNodes(key, moving!.map(node => node.id), target)"
      @close="moving = null"
      @done="finish('已移动')"
    />
    <DriveSaveModal v-if="copying" :sources="copySources" :conversation-id="null" @close="copying = null" @done="finish('已复制')" />
    <DriveSendModal v-if="sending" :nodes="sending" :initial-id="spaceKey === PERSONAL_KEY ? null : spaceKey" @close="sending = null" @done="finish(`已发送给 ${$event}`)" />
    <DriveShareModal v-if="sharing" :space-key="spaceKey" :nodes="sharing" @close="sharing = null" @done="finish($event)" />
    <Modal :open="Boolean(deleting)" title="删除" hide-footer @close="deleting = null">
      <p class="drv-confirm">{{ deleteText }}</p>
      <div class="drv-modal-actions">
        <span class="drv-spacer"></span>
        <button type="button" class="button secondary" @click="deleting = null">取消</button>
        <button type="button" class="button is-danger" @click="remove">删除</button>
      </div>
    </Modal>
    <ImageViewer v-if="previewId" :images="images" :initial="previewId" @close="previewId = ''" />
  </div>
</template>

<script setup lang="ts">
// 浏览一个微盘：聊天侧栏、工作台应用与“从微盘选择”共用。按 spaceKey 设置 key，切换微盘时重新挂载。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import DownloadBar from "../../../../components/DownloadBar.vue";
import ImageViewer from "../../../../components/ImageViewer.vue";
import Modal from "../../../../components/Modal.vue";
import { formatFileSize, formatListTime } from "../../../../chat";
import type { ViewerImage } from "../../../../imageViewer";
import { hasOpenModal } from "../../../../modalStack";
import type { ChatFileSource } from "../../../../types";
import { drive, useContextMenu } from "../../../sdk";
import { fileActions, useNotice } from "../actions";
import { ICONS } from "../icons";
import {
  childrenOf,
  folderFileCounts,
  folderPath,
  isImageNode,
  MAX_BATCH,
  nameError,
  searchNodes,
  SORT_LABELS,
  sortNodes,
  stemLength,
  usageRatio,
  usageText,
  type SortKey
} from "../logic";
import {
  createFolder,
  deleteNodes,
  dismissUpload,
  errorText,
  loadSnapshot,
  moveNodes,
  renameNode,
  state,
  uploadFiles,
  watchSpace
} from "../store";
import { PERSONAL_KEY, type DriveImportSource, type DriveNode, type DriveSource } from "../types";
import ChatFilesPane from "./ChatFilesPane.vue";
import DriveSaveModal from "./DriveSaveModal.vue";
import DriveSendModal from "./DriveSendModal.vue";
import DriveShareModal from "./DriveShareModal.vue";
import DriveTargetModal from "./DriveTargetModal.vue";
import FileThumb from "./FileThumb.vue";
import Ico from "./Ico.vue";
import TrashPane from "./TrashPane.vue";

const props = defineProps<{
  spaceKey: string;
  /** “聊天文件”列哪个会话的；不传时就是这个微盘的会话（我的微盘没有）。 */
  conversationId?: string;
  /** 窄布局（聊天侧栏）。 */
  compact?: boolean;
  /** 只选文件（从微盘选择）：`picked` 为已选的文件。 */
  picking?: boolean;
  picked?: DriveNode[];
}>();
const emit = defineEmits<{ locate: [source: DriveSource]; "update:picked": [nodes: DriveNode[]] }>();

const { showContextMenu } = useContextMenu();
const { toast, notice, run } = useNotice();

type Tab = "files" | "chat" | "trash";
const chatKey = computed(() => props.conversationId ?? (props.spaceKey === PERSONAL_KEY ? "" : props.spaceKey));
const tabs = computed<{ key: Tab; label: string }[]>(() => [
  { key: "files", label: "文件" },
  ...(!chatKey.value ? [] : [{ key: "chat" as const, label: "聊天文件" }]),
  { key: "trash", label: "回收站" }
]);
const tab = ref<Tab>("files");
const chatPane = ref<InstanceType<typeof ChatFilesPane> | null>(null);

const folderId = ref<string | null>(null);
const keyword = ref("");
const savedSort = drive.storage.get<SortKey>("sort", "time");
const sort = ref<SortKey>(savedSort in SORT_LABELS ? savedSort : "time");
const grid = ref(drive.storage.get("grid", false));
watch(sort, value => drive.storage.set("sort", value));
watch(grid, value => drive.storage.set("grid", value));

const snapshot = computed(() => state.snapshots[props.spaceKey]);
const error = computed(() => state.errors[props.spaceKey] ?? "");
const nodes = computed(() => snapshot.value?.nodes ?? []);
const path = computed(() => folderPath(nodes.value, folderId.value));
const currentName = computed(() => {
  const last = path.value[path.value.length - 1];
  return last ? `「${last.name}」` : "微盘";
});
const counts = computed(() => folderFileCounts(nodes.value));
const rows = computed(() =>
  sortNodes(keyword.value.trim() ? searchNodes(nodes.value, keyword.value) : childrenOf(nodes.value, folderId.value), sort.value)
);
const uploads = computed(() => (props.picking ? [] : state.uploads.filter(item => item.key === props.spaceKey)));
const ratio = computed(() => (snapshot.value ? usageRatio(snapshot.value.space) : 0));

const sourceOf = (node: DriveNode): ChatFileSource => ({ driveKey: props.spaceKey, nodeId: node.id });
const describe = (node: DriveNode) => {
  const parts: string[] = [];
  if (node.kind === "folder") parts.push(`${counts.value.get(node.id) ?? 0} 个文件`);
  else parts.push(node.file?.available ? formatFileSize(node.size) : "已被清理");
  if (keyword.value.trim()) parts.push(folderPath(nodes.value, node.parentId ?? null).map(item => item.name).join(" / ") || "全部文件");
  else if (props.spaceKey !== PERSONAL_KEY) parts.push(node.createdByName);
  parts.push(formatListTime(node.updatedAt));
  if (node.source) parts.push("来自聊天");
  return parts.join(" · ");
};

// ---------- 选择 ----------
const selectedIds = ref(new Set<string>((props.picked ?? []).map(node => node.id)));
const isSelected = (id: string) => selectedIds.value.has(id);
// 快照刷新后，已被删除的项自动取消选中。
const selected = computed(() => nodes.value.filter(node => selectedIds.value.has(node.id)));
const selectedFiles = computed(() => selected.value.filter(node => node.file?.available));
const canManageSelected = computed(() => state.online && selected.value.every(node => node.canManage));
/** 分享（v3.2.23）：能看到就能分享，一次最多 100 项。 */
const shareSupported = computed(() => Boolean(state.status?.shareSupported) && state.online);
const canShare = computed(() => shareSupported.value && selected.value.length > 0 && selected.value.length <= MAX_BATCH);
const toggle = (node: DriveNode) => {
  if (props.picking && !node.file?.available) return;
  const next = new Set(selectedIds.value);
  if (!next.delete(node.id)) next.add(node.id);
  selectedIds.value = next;
};
const clearSelection = () => {
  selectedIds.value = new Set();
};
watch(selected, value => {
  if (props.picking && snapshot.value) emit("update:picked", value);
});

// ---------- 打开 ----------
const openFolder = (id: string | null) => {
  folderId.value = id;
  keyword.value = "";
  creating.value = false;
  if (!props.picking) clearSelection();
};
// 所在文件夹被别人删除或移走后回到根目录。
watch(path, value => {
  if (folderId.value && snapshot.value && !value.length) openFolder(null);
});

const previewId = ref("");
const images = computed<ViewerImage[]>(() =>
  rows.value.flatMap(node => {
    const file = node.file;
    if (!file || !isImageNode(node)) return [];
    const source = sourceOf(node);
    return [
      {
        key: node.id,
        name: node.name,
        load: () => drive.fileUrl(source, file),
        copy: () => drive.copyImage(source, file.sha256),
        save: () => drive.saveFile(source, file, node.name)
      }
    ];
  })
);
/** 单击：进入文件夹、预览图片；其他文件为选中。 */
const open = (node: DriveNode) => {
  if (node.kind === "folder") openFolder(node.id);
  else if (!props.picking && isImageNode(node)) previewId.value = node.id;
  else toggle(node);
};
/** 双击图片以外的文件：在资源管理器中选中它（不直接运行，避免误开来历不明的程序）。 */
const reveal = (node: DriveNode) => {
  if (props.picking || node.kind === "folder" || isImageNode(node) || !node.file?.available) return;
  const { file } = node;
  void run(() => drive.openFolder(sourceOf(node), file, node.name));
};

// ---------- 整理 ----------
const creating = ref(false);
const folderName = ref("");
const createInput = ref<HTMLInputElement | null>(null);
const startCreate = () => {
  keyword.value = "";
  creating.value = true;
  folderName.value = "";
  void nextTick(() => createInput.value?.focus());
};
const create = async () => {
  const invalid = nameError(folderName.value);
  if (invalid) return notice(invalid);
  if (await run(() => createFolder(props.spaceKey, folderId.value, folderName.value))) creating.value = false;
};

const renaming = ref<DriveNode | null>(null);
const newName = ref("");
const renameInput = ref<HTMLInputElement[] | null>(null);
const startRename = (node: DriveNode) => {
  renaming.value = node;
  newName.value = node.name;
  void nextTick(() => {
    const input = renameInput.value?.[0];
    input?.focus();
    input?.setSelectionRange(0, stemLength(node));
  });
};
const rename = async () => {
  const node = renaming.value;
  if (!node) return;
  // 先收起输入框：回车提交后失焦不会再提交一次。
  renaming.value = null;
  if (newName.value.trim() === node.name) return;
  const invalid = nameError(newName.value);
  if (invalid) return notice(invalid);
  await run(() => renameNode(props.spaceKey, node.id, newName.value));
};

const moving = ref<DriveNode[] | null>(null);
const copying = ref<DriveNode[] | null>(null);
const sending = ref<DriveNode[] | null>(null);
const sharing = ref<DriveNode[] | null>(null);
const deleting = ref<DriveNode[] | null>(null);
const copySources = computed<DriveImportSource[]>(() =>
  (copying.value ?? []).map(node => ({ type: "node", spaceKey: props.spaceKey, nodeId: node.id }))
);
const finish = (text: string) => {
  clearSelection();
  notice(text);
};
const deleteText = computed(() => {
  const list = deleting.value ?? [];
  const what = list.length === 1 ? `「${list[0].name}」${list[0].kind === "folder" ? "和里面的全部内容" : ""}` : `选中的 ${list.length} 项`;
  return `${what}会移到回收站，保留期内可以恢复。${props.spaceKey === PERSONAL_KEY ? "" : "其他成员也将看不到。"}确定删除吗？`;
});
const remove = async () => {
  const ids = (deleting.value ?? []).map(node => node.id);
  deleting.value = null;
  if (await run(() => deleteNodes(props.spaceKey, ids), "已移到回收站")) clearSelection();
};

const openMenu = (event: MouseEvent, node: DriveNode) => {
  if (props.picking) return;
  const source = sourceOf(node);
  const file = node.file?.available ? node.file : null;
  showContextMenu(event, [
    ...(node.kind === "folder" ? [{ label: "打开", action: () => openFolder(node.id) }] : []),
    ...(shareSupported.value && (node.kind === "folder" || file) ? [{ label: "分享…", action: () => (sharing.value = [node]) }] : []),
    ...(file
      ? [
          { label: "发送到聊天…", action: () => (sending.value = [node]) },
          ...fileActions(source, file, node.name, run),
          { label: "复制到…", action: () => (copying.value = [node]) }
        ]
      : []),
    // 已退出原会话时无从定位。
    ...(node.source && state.spaces.some(space => space.key === node.source!.conversationId) ? [{ label: "定位到聊天", action: () => emit("locate", node.source!) }] : []),
    ...(keyword.value.trim() ? [{ label: "打开所在位置", action: () => openFolder(node.parentId ?? null) }] : []),
    ...(node.canManage && state.online
      ? [
          { label: "重命名", action: () => startRename(node) },
          { label: "移动到…", action: () => (moving.value = [node]) },
          { label: "删除", danger: true, action: () => (deleting.value = [node]) }
        ]
      : [])
  ]);
};

// ---------- 上传 ----------
const pickAndUpload = async () => {
  const target = folderId.value;
  try {
    const files = await drive.pickFiles();
    if (files.length) void uploadFiles(props.spaceKey, target, files);
  } catch (caught) {
    notice(`选择文件失败：${errorText(caught)}`);
  }
};

const root = ref<HTMLElement | null>(null);
const dragging = ref(false);
/** 拖放事件是整个窗口的：只有自己显示着、没有弹窗时才接收。 */
const accepting = () =>
  !props.picking && tab.value === "files" && Boolean(snapshot.value) && state.online && Boolean(root.value?.offsetParent) && !hasOpenModal();

let stopWatching: (() => void) | undefined;
let unlistenDrop: (() => void) | undefined;
let disposed = false;
onMounted(async () => {
  stopWatching = watchSpace(props.spaceKey);
  if (props.picking) return;
  const stop = await drive
    .onFileDrop(async event => {
      if (event.type !== "drop") {
        dragging.value = event.type === "over" && accepting();
        return;
      }
      dragging.value = false;
      if (!accepting() || !event.paths.length) return;
      const target = folderId.value;
      try {
        const files = await drive.inspectFiles(event.paths);
        if (files.length) void uploadFiles(props.spaceKey, target, files);
        else notice("没有可以上传的文件（暂不支持文件夹）");
      } catch (caught) {
        notice(errorText(caught));
      }
    })
    .catch(() => undefined);
  if (disposed) stop?.();
  else unlistenDrop = stop;
});
onBeforeUnmount(() => {
  disposed = true;
  stopWatching?.();
  unlistenDrop?.();
});

defineExpose({
  /** Esc：依次关闭预览、重命名、选择、搜索；都没有时返回 false。 */
  handleEscape: () => {
    if (chatPane.value) return chatPane.value.handleEscape();
    if (previewId.value) previewId.value = "";
    else if (renaming.value) renaming.value = null;
    else if (creating.value) creating.value = false;
    else if (selectedIds.value.size && !props.picking) clearSelection();
    else if (keyword.value) keyword.value = "";
    else return false;
    return true;
  }
});
</script>

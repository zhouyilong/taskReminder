<template>
  <div class="drv-browser drv-share-viewer">
    <header class="drv-share-head">
      <div class="drv-text">
        <span class="drv-title drv-ellipsis" :title="content.info.title">{{ content.info.title }}</span>
        <span class="drv-faint">{{ content.info.sharerName }} 分享于 {{ formatListTime(content.info.createdAt) }} · {{ expiryText(content.info.expiresAt) }}</span>
      </div>
    </header>

    <div class="drv-tools">
      <nav class="drv-crumbs" aria-label="当前位置">
        <button type="button" class="drv-crumb" :disabled="!folderId" @click="openFolder(null)">全部文件</button>
        <template v-for="folder in path" :key="folder.id">
          <span aria-hidden="true">›</span>
          <button type="button" class="drv-crumb" :disabled="folder.id === folderId" @click="openFolder(folder.id)">{{ folder.name }}</button>
        </template>
      </nav>
      <span class="drv-spacer"></span>
      <label v-if="rows.length" class="drv-share-check">
        <input type="checkbox" :checked="allChecked" :indeterminate.prop="someChecked" @change="toggleAll" />
        <span>全选</span>
      </label>
    </div>

    <div class="drv-scroll">
      <p v-if="!rows.length" class="drv-hint">这个文件夹是空的</p>
      <ul v-else class="drv-list">
        <li v-for="node in rows" :key="node.id" class="drv-row" :class="{ 'is-selected': selectedIds.has(node.id) }" @contextmenu.prevent.stop="openMenu($event, node)">
          <input type="checkbox" class="drv-check" :checked="selectedIds.has(node.id)" :aria-label="`选择 ${node.name}`" @change="toggle(node.id)" />
          <button type="button" class="drv-main" :title="node.name" @click="open(node)">
            <FileThumb :name="node.name" :folder="node.kind === 'folder'" :source="sourceOf(node)" :file="node.kind === 'file' ? sharedAttachment(node) : null" />
            <span class="drv-text">
              <span class="drv-name">{{ node.name }}</span>
              <span class="drv-faint drv-ellipsis">{{ describe(node) }}</span>
            </span>
          </button>
          <button v-if="node.kind === 'file' && node.sha256" type="button" class="drv-icon-btn" title="更多操作" :aria-label="`${node.name} 的更多操作`" @click.stop="openMenu($event, node)">
            <Ico :d="ICONS.more" />
          </button>
        </li>
      </ul>
    </div>

    <div class="drv-modal-actions">
      <span class="drv-faint">{{ selectedIds.size ? `已选 ${selectedIds.size} 项` : `共 ${content.nodes.filter(n => n.kind === "file").length} 个文件` }}</span>
      <span class="drv-spacer"></span>
      <button type="button" class="button ghost" @click="openInBrowser">在浏览器中打开</button>
      <button type="button" class="button" :disabled="state.phase !== 'ready'" @click="saving = true">
        <Ico :d="ICONS.download" :size="14" />{{ selectedIds.size ? "保存选中的到微盘" : "全部保存到微盘" }}
      </button>
    </div>

    <DriveTargetModal
      v-if="saving"
      title="保存到微盘"
      confirm-text="保存到这里"
      :initial-key="preferredTarget(null)"
      :submit="(key, folder) => saveShared(key, folder, content.info.code, password, [...selectedIds])"
      @close="saving = false"
      @done="saved"
    />
    <ImageViewer v-if="previewId" :images="images" :initial="previewId" @close="previewId = ''" />
    <DownloadBar />
    <div v-if="toast" class="drv-toast" role="status">{{ toast }}</div>
  </div>
</template>

<script setup lang="ts">
// 应用内浏览别人分享的内容（v3.2.23）：进入文件夹、预览图片、另存，勾选后保存到自己的微盘。
import { computed, ref } from "vue";
import DownloadBar from "../../../../components/DownloadBar.vue";
import ImageViewer from "../../../../components/ImageViewer.vue";
import { formatFileSize, formatListTime } from "../../../../chat";
import type { ViewerImage } from "../../../../imageViewer";
import type { ChatFileSource } from "../../../../types";
import { drive, useContextMenu } from "../../../sdk";
import { fileActions, useNotice } from "../actions";
import { ICONS } from "../icons";
import { sortNodes } from "../logic";
import { childCounts, expiryText, sharedAttachment, shareLink } from "../share";
import { preferredTarget, saveShared, state } from "../store";
import type { SharedContent, SharedNode } from "../types";
import DriveTargetModal from "./DriveTargetModal.vue";
import FileThumb from "./FileThumb.vue";
import Ico from "./Ico.vue";

const props = defineProps<{ content: SharedContent; password: string }>();

const { showContextMenu } = useContextMenu();
const { toast, notice, run } = useNotice();

const folderId = ref<string | null>(null);
const byId = computed(() => new Map(props.content.nodes.map(node => [node.id, node])));
const counts = computed(() => childCounts(props.content.nodes));
const path = computed(() => {
  const list: SharedNode[] = [];
  let current = folderId.value ? byId.value.get(folderId.value) : undefined;
  while (current && !list.includes(current)) {
    list.unshift(current);
    current = current.parentId ? byId.value.get(current.parentId) : undefined;
  }
  return list;
});
// 排序与微盘一致：文件夹在前，再按名称。
const rows = computed(() => sortNodes(props.content.nodes.filter(node => (node.parentId ?? null) === folderId.value), "name"));

const sourceOf = (node: SharedNode): ChatFileSource => ({ shareCode: props.content.info.code, nodeId: node.id, token: props.content.token });
const isImage = (node: SharedNode) => node.kind === "file" && Boolean(node.sha256) && node.mime.startsWith("image/");
const describe = (node: SharedNode) => {
  const size = node.kind === "folder" ? `${counts.value.get(node.id) ?? 0} 项` : node.sha256 ? formatFileSize(node.size) : "已被清理";
  return `${size} · ${formatListTime(node.updatedAt)}`;
};

const selectedIds = ref(new Set<string>());
const toggle = (id: string) => {
  const next = new Set(selectedIds.value);
  if (!next.delete(id)) next.add(id);
  selectedIds.value = next;
};
const allChecked = computed(() => rows.value.length > 0 && rows.value.every(node => selectedIds.value.has(node.id)));
const someChecked = computed(() => !allChecked.value && rows.value.some(node => selectedIds.value.has(node.id)));
const toggleAll = () => {
  const next = new Set(selectedIds.value);
  const check = !allChecked.value;
  for (const node of rows.value) {
    if (check) next.add(node.id);
    else next.delete(node.id);
  }
  selectedIds.value = next;
};
const openFolder = (id: string | null) => {
  folderId.value = id;
};

const previewId = ref("");
const images = computed<ViewerImage[]>(() =>
  rows.value.flatMap(node => {
    if (!isImage(node)) return [];
    const source = sourceOf(node);
    const file = sharedAttachment(node);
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
const open = (node: SharedNode) => {
  if (node.kind === "folder") openFolder(node.id);
  else if (isImage(node)) previewId.value = node.id;
  else toggle(node.id);
};

const openMenu = (event: MouseEvent, node: SharedNode) => {
  if (node.kind !== "file" || !node.sha256) {
    if (node.kind === "folder") showContextMenu(event, [{ label: "打开", action: () => openFolder(node.id) }]);
    return;
  }
  showContextMenu(event, fileActions(sourceOf(node), sharedAttachment(node), node.name, run));
};

const saving = ref(false);
const saved = () => {
  selectedIds.value = new Set();
  notice("已保存到微盘");
};
const openInBrowser = () =>
  void run(() =>
    drive.openInBrowser(
      shareLink({ code: props.content.info.code, url: null, password: props.password || null }, state.status?.serverUrl ?? "", true)
    )
  );
</script>

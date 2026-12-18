<template>
  <div class="drv-pane">
    <div class="drv-tools">
      <div class="segmented" role="tablist" aria-label="分享状态">
        <button v-for="item in FILTERS" :key="item.key" type="button" role="tab" class="segmented-item" :class="{ active: filter === item.key }" :aria-selected="filter === item.key" @click="filter = item.key">
          {{ counts[item.key] ? `${item.label} ${counts[item.key]}` : item.label }}
        </button>
      </div>
      <span class="drv-spacer"></span>
      <button type="button" class="drv-icon-btn" title="刷新" aria-label="刷新" :disabled="loading" @click="load">
        <Ico :d="ICONS.refresh" />
      </button>
    </div>

    <div v-if="selected.length" class="drv-selection" role="status">
      <span>已选 {{ selected.length }} 个分享</span>
      <span class="drv-spacer"></span>
      <button type="button" class="button ghost drv-sm is-danger" @click="cancelling = selected">取消分享</button>
      <button type="button" class="button ghost drv-sm" @click="selectedIds = new Set()">取消选择</button>
    </div>

    <div class="drv-scroll">
      <p v-if="error && !shares.length" class="drv-hint drv-error" role="alert">
        {{ error }} <button type="button" class="button ghost drv-sm" @click="load">重试</button>
      </p>
      <p v-else-if="!rows.length" class="drv-hint">
        <template v-if="loading">正在加载…</template>
        <template v-else-if="filter !== 'all'">没有{{ FILTERS.find(item => item.key === filter)?.label }}的分享</template>
        <template v-else>还没有分享。在微盘里选中文件或文件夹，点“分享”即可生成链接</template>
      </p>
      <ul v-else class="drv-list">
        <li v-for="share in rows" :key="share.id" class="drv-row drv-share-row" :class="{ 'is-selected': selectedIds.has(share.id) }" @contextmenu.prevent.stop="openMenu($event, share)">
          <input type="checkbox" class="drv-check" :checked="selectedIds.has(share.id)" :aria-label="`选择 ${share.title}`" @change="toggle(share.id)" />
          <span class="drv-main is-static" :title="share.title">
            <FileThumb :name="share.title" :folder="share.folder" />
            <span class="drv-text">
              <span class="drv-name">{{ share.title }}</span>
              <span class="drv-faint drv-ellipsis">{{ share.spaceName }} · 分享于 {{ formatListTime(share.createdAt) }} · 浏览 {{ share.viewCount }} · 下载 {{ share.downloadCount }} · 保存 {{ share.saveCount }}</span>
            </span>
          </span>
          <span class="status-pill" :class="{ 'is-running': share.status === 'active' }" :title="invalidReason(share)">
            {{ share.status === "active" ? expiryText(share.expiresAt) : STATUS_LABELS[share.status] }}
          </span>
          <button v-if="share.status === 'active'" type="button" class="drv-icon-btn" title="复制链接" :aria-label="`复制「${share.title}」的链接`" @click="copy(share)">
            <Ico :d="ICONS.link" />
          </button>
          <button type="button" class="drv-icon-btn" title="更多操作" :aria-label="`${share.title} 的更多操作`" @click.stop="openMenu($event, share)">
            <Ico :d="ICONS.more" />
          </button>
        </li>
      </ul>
    </div>

    <DriveShareModal v-if="editing" :share="editing" @close="editing = null" @saved="replace" />
    <DriveSendModal v-if="sending" :text="sending" @close="sending = ''" @done="notice(`已发送给 ${$event}`)" />
    <Modal :open="Boolean(cancelling)" title="取消分享" hide-footer @close="cancelling = null">
      <p class="drv-confirm">{{ cancelText }}</p>
      <div class="drv-modal-actions">
        <span class="drv-spacer"></span>
        <button type="button" class="button secondary" @click="cancelling = null">再想想</button>
        <button type="button" class="button is-danger" @click="cancel">取消分享</button>
      </div>
    </Modal>
    <div v-if="toast" class="drv-toast" role="status">{{ toast }}</div>
  </div>
</template>

<script setup lang="ts">
// 我的分享（v3.2.23）：查看状态与统计，复制链接、修改提取码与有效期、取消分享。
import { computed, onMounted, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { formatListTime } from "../../../../chat";
import { copyText, useContextMenu } from "../../../sdk";
import { useNotice } from "../actions";
import { ICONS } from "../icons";
import { expiryText, invalidReason, shareLink, shareText, STATUS_LABELS } from "../share";
import { cancelShares, errorText, loadShares, state } from "../store";
import type { DriveShare } from "../types";
import DriveSendModal from "./DriveSendModal.vue";
import DriveShareModal from "./DriveShareModal.vue";
import FileThumb from "./FileThumb.vue";
import Ico from "./Ico.vue";

type Filter = "all" | "active" | "inactive";
const FILTERS: { key: Filter; label: string }[] = [
  { key: "all", label: "全部" },
  { key: "active", label: "有效" },
  { key: "inactive", label: "已失效" }
];

const { showContextMenu } = useContextMenu();
const { toast, notice, run } = useNotice();
const shares = ref<DriveShare[]>([]);
const loading = ref(false);
const error = ref("");
const filter = ref<Filter>("all");
const matches = (share: DriveShare, key: Filter) => key === "all" || (key === "active") === (share.status === "active");
const rows = computed(() => shares.value.filter(share => matches(share, filter.value)));
const counts = computed(() => ({
  all: 0,
  active: shares.value.filter(share => matches(share, "active")).length,
  inactive: shares.value.filter(share => matches(share, "inactive")).length
}));
const serverUrl = computed(() => state.status?.serverUrl ?? "");

const selectedIds = ref(new Set<string>());
const selected = computed(() => shares.value.filter(share => selectedIds.value.has(share.id)));
const toggle = (id: string) => {
  const next = new Set(selectedIds.value);
  if (!next.delete(id)) next.add(id);
  selectedIds.value = next;
};

const load = async () => {
  loading.value = true;
  error.value = "";
  try {
    shares.value = await loadShares();
  } catch (caught) {
    error.value = errorText(caught);
  } finally {
    loading.value = false;
  }
};
onMounted(load);
// 微盘里的文件被删除或恢复会改变分享的状态。
let timer: ReturnType<typeof setTimeout> | undefined;
watch(
  () => state.revision,
  () => {
    clearTimeout(timer);
    timer = setTimeout(() => void load(), 600);
  }
);

const editing = ref<DriveShare | null>(null);
const sending = ref("");
const cancelling = ref<DriveShare[] | null>(null);
const replace = (share: DriveShare) => {
  shares.value = shares.value.map(item => (item.id === share.id ? share : item));
  notice("已保存");
};
const copy = (share: DriveShare, withPassword = false) =>
  run(async () => {
    // 提取码没带进链接时写在文案里一起复制。
    const text = share.password && !withPassword ? shareText(share, serverUrl.value) : shareLink(share, serverUrl.value, withPassword);
    if (!(await copyText(text))) throw new Error("复制失败");
  }, "已复制分享链接");

const cancelText = computed(() => {
  const list = cancelling.value ?? [];
  const what = list.length === 1 ? `「${list[0].title}」的分享` : `选中的 ${list.length} 个分享`;
  return `取消后${what}的链接立即失效，文件本身不受影响。确定吗？`;
});
const cancel = async () => {
  const ids = (cancelling.value ?? []).map(share => share.id);
  cancelling.value = null;
  if (await run(() => cancelShares(ids), "已取消分享")) {
    const gone = new Set(ids);
    shares.value = shares.value.filter(share => !gone.has(share.id));
    selectedIds.value = new Set([...selectedIds.value].filter(id => !gone.has(id)));
  }
};

const openMenu = (event: MouseEvent, share: DriveShare) => {
  const active = share.status === "active";
  showContextMenu(event, [
    ...(active
      ? [
          { label: share.password ? "复制链接和提取码" : "复制链接", action: () => void copy(share) },
          ...(share.password ? [{ label: "复制带提取码的链接", action: () => void copy(share, true) }] : []),
          { label: "发送到聊天…", action: () => (sending.value = shareText(share, serverUrl.value)) }
        ]
      : []),
    // 已过期的可以通过修改有效期重新启用。
    ...(share.status !== "invalid" ? [{ label: active ? "修改提取码或有效期…" : "重新设置有效期…", action: () => (editing.value = share) }] : []),
    { label: "取消分享", danger: true, action: () => (cancelling.value = [share]) }
  ]);
};
</script>

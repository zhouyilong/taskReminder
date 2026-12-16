<template>
  <div
    v-if="contextMenu.visible"
    ref="menu"
    class="context-menu"
    :style="{ top: contextMenu.y + 'px', left: contextMenu.x + 'px' }"
    @click.stop
  >
    <button
      v-for="item in contextMenu.items"
      :key="item.label"
      class="context-menu-item"
      :class="{ danger: item.danger }"
      type="button"
      @click="item.action()"
    >
      {{ item.label }}
    </button>
  </div>
</template>

<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useContextMenu } from "../composables/useContextMenu";

const { contextMenu, hideContextMenu } = useContextMenu();

// 菜单超出窗口下边或右边时往回收（v3.2.18）。
const menu = ref<HTMLElement | null>(null);
watch(
  () => [contextMenu.visible, contextMenu.x, contextMenu.y, contextMenu.items] as const,
  async ([visible]) => {
    if (!visible) return;
    await nextTick();
    if (!menu.value) return;
    const { offsetWidth, offsetHeight } = menu.value;
    contextMenu.x = Math.max(8, Math.min(contextMenu.x, window.innerWidth - offsetWidth - 8));
    contextMenu.y = Math.max(8, Math.min(contextMenu.y, window.innerHeight - offsetHeight - 8));
  }
);

onMounted(() => {
  window.addEventListener("click", hideContextMenu);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", hideContextMenu);
});
</script>

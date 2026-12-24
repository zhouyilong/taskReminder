<template>
  <Modal :open="ui.remove.open" title="删除重复的内容" hide-footer @close="ui.remove.open = false">
    <div v-if="ui.remove.target" class="fam-form">
      <p class="fam-quick-title">{{ ui.remove.target.entry.title }}</p>
      <button v-for="option in OPTIONS" :key="option.scope" type="button" class="fam-choice" @click="choose(option.scope)">
        <strong>{{ option.label }}</strong>
        <span class="fam-faint">{{ option.hint }}</span>
      </button>
      <div class="fam-row fam-end"><button type="button" class="button secondary" @click="ui.remove.open = false">取消</button></div>
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 删除重复的内容：只删这一次、这次及以后、全部（v3.2.27）。
import { computed } from "vue";
import Modal from "../../../../components/Modal.vue";
import { dayTitle } from "../logic";
import type { DeleteScope } from "../types";
import { remove, ui } from "../view";

const OPTIONS = computed<Array<{ scope: DeleteScope; label: string; hint: string }>>(() => {
  const day = ui.remove.target?.startDate ? dayTitle(ui.remove.target.startDate) : "";
  return [
    { scope: "one", label: "只删这一次", hint: day },
    { scope: "after", label: "这次及以后", hint: `从 ${day} 起不再重复，之前的保留` },
    { scope: "all", label: "全部", hint: "包括以前的每一次，30 天内可以恢复" }
  ];
});

const choose = (scope: DeleteScope) => {
  const { target } = ui.remove;
  ui.remove.open = false;
  if (target) void remove(target, scope);
};
</script>

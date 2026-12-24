<template>
  <div class="fam-member">
    <button type="button" class="fam-avatar is-large" :class="`tone-${person.color}`" :disabled="readonly" :aria-expanded="picking" :aria-label="`修改${person.name}的颜色`" title="修改颜色" @click="picking = !picking">
      {{ person.name.slice(0, 1) }}
    </button>
    <template v-if="renaming">
      <input ref="input" v-model="name" class="input fam-grow" maxlength="20" aria-label="称呼" @keydown.enter.prevent="rename" @keydown.esc.stop="renaming = false" />
      <button type="button" class="button fam-sm" :disabled="!name.trim()" @click="rename">保存</button>
      <button type="button" class="button secondary fam-sm" @click="renaming = false">取消</button>
    </template>
    <template v-else>
      <span class="fam-member-text"><strong>{{ person.name }}{{ me ? "（我）" : "" }}</strong><span v-if="owner" class="fam-faint">管理员</span></span>
      <template v-if="guest">
        <button type="button" class="button ghost fam-sm" :disabled="readonly" @click="startRename">改名</button>
        <button type="button" class="button ghost is-danger fam-sm" :disabled="readonly" @click="remove">移除</button>
      </template>
    </template>
    <div v-if="picking" class="fam-colors" role="group" aria-label="颜色">
      <button v-for="(label, color) in COLOR_NAMES" :key="color" type="button" class="fam-color" :class="[`tone-${color}`, { 'is-on': color === person.color }]" :aria-label="label" :title="label" :aria-pressed="color === person.color" @click="pick(color)"></button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { nextTick, ref } from "vue";
import { readonly, removePerson, updatePerson } from "../store";
import type { FamilyPerson } from "../types";
import { askConfirm, run } from "../view";

const COLOR_NAMES = { blue: "蓝色", rose: "玫红", green: "绿色", amber: "琥珀", violet: "紫色", cyan: "青色", orange: "橙色", slate: "灰色" };
const props = defineProps<{ person: FamilyPerson; owner?: boolean; me?: boolean; guest?: boolean }>();
const picking = ref(false);
const renaming = ref(false);
const name = ref("");
const input = ref<HTMLInputElement | null>(null);

const pick = async (color: string) => {
  picking.value = false;
  if (color !== props.person.color) await run(() => updatePerson(props.person.id, { color }));
};
const startRename = async () => {
  name.value = props.person.name;
  renaming.value = true;
  await nextTick();
  input.value?.select();
};
const rename = async () => {
  if (name.value.trim() && (await run(() => updatePerson(props.person.id, { name: name.value.trim() }), "已改名"))) renaming.value = false;
};
const remove = async () => {
  if (await askConfirm("移除家人", `移除“${props.person.name}”？已有的内容会保留，名字后面标“已移除”。`)) {
    await run(() => removePerson(props.person.id), "已移除");
  }
};
</script>

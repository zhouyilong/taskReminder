<template>
  <div class="inv-cover" :class="`tone-${tone}`">
    <img v-if="url" :src="url" alt="" draggable="false" />
    <Ico v-else :d="icon" :size="iconSize" />
    <slot />
  </div>
</template>

<script setup lang="ts">
// 物品封面：有照片时显示（缩略图或大图），否则显示分类图标。
import { computed, ref, watch } from "vue";
import { categoryIcon, categoryTone } from "../icons";
import { photoUrl } from "../photos";
import { useInventoryStore } from "../store";
import { derived } from "../view";
import type { InventoryItem } from "../types";
import Ico from "./Ico.vue";

const props = withDefaults(defineProps<{ item: InventoryItem; large?: boolean; iconSize?: number; index?: number }>(), {
  large: false,
  iconSize: 28,
  index: 0
});

const store = useInventoryStore();
const url = ref("");
const category = computed(() => (props.item.categoryId ? derived.categoriesById.value.get(props.item.categoryId) : undefined));
const icon = computed(() => categoryIcon(category.value?.icon));
const tone = computed(() => categoryTone(category.value?.icon));
const photo = computed(() => props.item.photos[props.index] ?? null);

watch(
  [photo, () => props.large, () => store.space.value?.id],
  async ([value, large, spaceId]) => {
    url.value = "";
    if (!value || !spaceId) return;
    try {
      url.value = await photoUrl(spaceId, large ? value.sha256 : value.thumb);
    } catch {
      url.value = "";
    }
  },
  { immediate: true }
);
</script>

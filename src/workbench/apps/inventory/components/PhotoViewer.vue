<template>
  <ImageViewer v-if="ui.photoViewer" :key="ui.photoViewer.openedAt" :images="images" :initial="ui.photoViewer.initial" @close="ui.photoViewer = null" />
</template>

<script setup lang="ts">
// 物品照片查看器（v3.2.16）：复用聊天的图片查看器，缩放、拖动、前后切换、复制与另存。
import { computed } from "vue";
import ImageViewer from "../../../../components/ImageViewer.vue";
import type { ViewerImage } from "../../../../imageViewer";
import { inventory } from "../../../sdk";
import { photoUrl } from "../photos";
import { ui } from "../view";

const images = computed<ViewerImage[]>(() => {
  const viewer = ui.photoViewer;
  if (!viewer) return [];
  const { spaceId, photos } = viewer;
  return photos.map((photo, index) => {
    const name = photos.length > 1 ? `${viewer.name}-${index + 1}` : viewer.name;
    return {
      key: photo.sha256,
      name,
      load: () => photoUrl(spaceId, photo.sha256),
      copy: () => inventory.copyPhoto(spaceId, photo.sha256),
      save: () => inventory.savePhoto(spaceId, photo.sha256, name)
    };
  });
});
</script>

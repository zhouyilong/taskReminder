<template>
  <div class="skin-picker" role="radiogroup" aria-label="配色风格">
    <label v-for="item in SKINS" :key="item.key" class="skin-option" :class="{ active: skin === item.key }">
      <input type="radio" name="app-skin" :value="item.key" :checked="skin === item.key" @change="setSkin(item.key)" />
      <span class="skin-preview" :class="`is-${item.key}`" aria-hidden="true"><i></i><b></b></span>
      <span class="skin-label">{{ item.label }}</span>
      <span class="skin-hint">{{ item.hint }}</span>
    </label>
  </div>
</template>

<script setup lang="ts">
import { setSkin, skin, SKINS } from "../skin";
</script>

<style scoped>
.skin-picker {
  flex: 1;
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.skin-option {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  padding: 8px;
  border: 1px solid var(--field-border);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  cursor: pointer;
}

.skin-option:hover {
  border-color: var(--text-faint);
}

.skin-option.active {
  border-color: var(--primary);
  box-shadow: 0 0 0 1px var(--primary);
}

.skin-option:focus-within {
  box-shadow: 0 0 0 3px var(--focus-ring);
}

.skin-option input {
  position: absolute;
  opacity: 0;
  pointer-events: none;
}

/* 缩略图：左侧外框与选中项，右侧内容面 */
.skin-preview {
  display: flex;
  gap: 6px;
  height: 48px;
  margin-bottom: 6px;
  padding: 6px;
  border: 1px solid var(--border);
  border-radius: var(--radius-xs);
  background: var(--skin-chrome);
}

.skin-preview i {
  width: 30%;
  height: 9px;
  border-radius: var(--radius-mini);
  background: var(--skin-primary);
}

.skin-preview b {
  flex: 1;
  border-radius: var(--radius-mini);
  background: var(--skin-surface);
}

.skin-preview.is-sky {
  --skin-chrome: var(--skin-sky-chrome);
  --skin-surface: var(--skin-sky-surface);
  --skin-primary: var(--skin-sky-primary);
}

.skin-preview.is-teal {
  --skin-chrome: var(--skin-teal-chrome);
  --skin-surface: var(--skin-teal-surface);
  --skin-primary: var(--skin-teal-primary);
}

.skin-preview.is-graphite {
  --skin-chrome: var(--skin-graphite-chrome);
  --skin-surface: var(--skin-graphite-surface);
  --skin-primary: var(--skin-graphite-primary);
}

.skin-label {
  color: var(--text-title);
  font-size: var(--font-body);
  font-weight: var(--weight-semibold);
}

.skin-hint {
  color: var(--text-muted);
  font-size: var(--font-meta);
}
</style>

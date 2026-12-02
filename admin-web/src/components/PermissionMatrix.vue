<template>
  <div class="matrix">
    <section v-for="group in groups" :key="group.group" class="matrix-group">
      <h4 class="matrix-title">{{ group.group }}</h4>
      <label
        v-for="perm in group.items"
        :key="perm.key"
        class="perm"
        :class="{ 'is-locked': isLocked(perm.key) }"
        :title="lockReason(perm.key)"
      >
        <input
          type="checkbox"
          :checked="selected.includes(perm.key)"
          :disabled="disabled || isLocked(perm.key)"
          @change="toggle(perm.key, ($event.target as HTMLInputElement).checked)"
        />
        <span class="perm-text">
          <span class="perm-name">{{ perm.name }}</span>
          <code class="perm-key">{{ perm.key }}</code>
          <span class="perm-desc">{{ perm.description }}</span>
        </span>
      </label>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import type { PermissionInfo } from "../types";
import { dependentsOf, expandPermissions, groupPermissions } from "../utils/permissions";

const props = defineProps<{
  definitions: PermissionInfo[];
  modelValue: string[];
  /** 操作者自身的权限：超出的权限点不可勾选。 */
  grantable?: string[];
  disabled?: boolean;
}>();
const emit = defineEmits<{ "update:modelValue": [string[]] }>();

const groups = computed(() => groupPermissions(props.definitions));
const selected = computed(() => props.modelValue);

function isLocked(key: string) {
  if (props.grantable && !props.grantable.includes(key) && !selected.value.includes(key)) return true;
  return dependentsOf(key, selected.value, props.definitions).length > 0;
}

function lockReason(key: string) {
  const deps = dependentsOf(key, selected.value, props.definitions);
  if (deps.length) {
    const names = deps.map((dep) => props.definitions.find((d) => d.key === dep)?.name ?? dep);
    return `「${names.join("、")}」依赖此权限`;
  }
  if (props.grantable && !props.grantable.includes(key)) return "超出你自己的权限范围";
  return "";
}

function toggle(key: string, checked: boolean) {
  const next = checked ? [...selected.value, key] : selected.value.filter((k) => k !== key);
  emit("update:modelValue", expandPermissions(next, props.definitions));
}
</script>

<style scoped>
.matrix {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
  gap: 14px;
}

.matrix-group {
  padding: 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-subtle);
}

.matrix-title {
  margin: 0 0 8px;
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.perm {
  display: flex;
  gap: 8px;
  padding: 6px 4px;
  border-radius: var(--radius-xs);
  cursor: pointer;
}

.perm:hover {
  background: var(--bg-hover);
}

.perm.is-locked {
  cursor: default;
}

.perm input {
  margin-top: 3px;
  accent-color: var(--primary);
}

.perm-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.perm-name {
  color: var(--text-title);
  font-weight: var(--weight-semibold);
}

.perm-key {
  color: var(--text-faint);
}

.perm-desc {
  color: var(--text-muted);
  font-size: var(--font-meta);
}
</style>

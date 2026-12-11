<template>
  <Modal :open="ui.createFamily" title="创建家庭" hide-footer @close="close">
    <form class="inv-form" @submit.prevent="save">
      <label class="wba-field">
        <span class="wba-label">家庭名称</span>
        <input ref="nameInput" v-model="name" class="input" maxlength="20" placeholder="如：我家" />
      </label>
      <div class="wba-field">
        <span class="wba-label">一键创建常见房间（之后可随时增删、改名）</span>
        <div class="inv-room-chips">
          <button
            v-for="room in PRESET_ROOMS"
            :key="room"
            type="button"
            class="inv-room-chip"
            :class="{ 'is-on': rooms.includes(room) }"
            :aria-pressed="rooms.includes(room)"
            @click="toggle(room)"
          >
            <Ico v-if="rooms.includes(room)" :d="UI_ICONS.check" :size="14" />{{ room }}
          </button>
        </div>
      </div>
      <label v-if="personal && personal.itemCount" class="inv-import">
        <input v-model="importPersonal" type="checkbox" />
        <span>
          <strong>把我的个人物品一并移入</strong>
          <span class="inv-faint">“{{ personal.name }}”里的 {{ personal.itemCount }} 件物品与位置会移到这个家庭，家人都能看到；个人空间随后清空</span>
        </span>
      </label>
      <p class="inv-faint">你会成为这个家庭的管理员，创建后可以邀请家人加入。已预置 12 个分类，可随时调整。</p>
      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="inv-form-actions">
        <span class="inv-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving">创建并邀请家人</button>
      </div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { UI_ICONS } from "../icons";
import { newId } from "../logic";
import { errorText, useInventoryStore } from "../store";
import { goto, toast, ui } from "../view";
import Ico from "./Ico.vue";

const PRESET_ROOMS = ["客厅", "主卧", "次卧", "厨房", "卫生间", "书房", "阳台", "储藏室"];
const DEFAULT_ROOMS = ["客厅", "主卧", "次卧", "厨房", "卫生间", "阳台", "储藏室"];

const store = useInventoryStore();
const name = ref("我家");
const rooms = ref<string[]>([...DEFAULT_ROOMS]);
const importPersonal = ref(false);
const saving = ref(false);
const error = ref("");
const nameInput = ref<HTMLInputElement | null>(null);
const personal = computed(() => store.state.spaces.find(space => space.kind === "personal"));

watch(
  () => ui.createFamily,
  async open => {
    if (!open) return;
    name.value = "我家";
    rooms.value = [...DEFAULT_ROOMS];
    importPersonal.value = false;
    error.value = "";
    await nextTick();
    nameInput.value?.select();
  }
);

const toggle = (room: string) => {
  rooms.value = rooms.value.includes(room) ? rooms.value.filter(r => r !== room) : [...rooms.value, room];
};

const close = () => {
  ui.createFamily = false;
};

const save = async () => {
  if (!name.value.trim()) {
    error.value = "请填写家庭名称";
    return;
  }
  saving.value = true;
  error.value = "";
  try {
    await store.createFamily({
      id: newId(),
      name: name.value.trim(),
      rooms: PRESET_ROOMS.filter(room => rooms.value.includes(room)),
      importPersonal: importPersonal.value
    });
    close();
    goto("family");
    toast("家庭已创建，现在可以邀请家人了");
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};
</script>

<template>
  <div v-if="state.phase !== 'ready'" class="drv-gate">
    <span class="drv-hero"><Ico :d="ICONS.folder" :size="30" /></span>
    <h1 v-if="state.phase === 'idle' || state.phase === 'loading'" class="drv-title">正在加载…</h1>
    <template v-else-if="state.phase === 'local'">
      <h1 class="drv-title">微盘需要云端模式</h1>
      <p class="drv-faint">文件保存在云端服务器上，并与聊天会话共享。登录云端账号后即可使用，本地模式下的待办数据不受影响。</p>
    </template>
    <template v-else-if="state.phase === 'unsupported'">
      <h1 class="drv-title">当前服务端不支持微盘</h1>
      <p class="drv-faint">请联系管理员把云端服务升级到 3.2.18 或更新的版本，并确认没有关闭聊天与微盘功能。</p>
    </template>
    <template v-else>
      <h1 class="drv-title">加载失败</h1>
      <p class="drv-faint">{{ state.error }}</p>
      <button type="button" class="button" @click="init()">重试</button>
    </template>
  </div>
  <slot v-else />
</template>

<script setup lang="ts">
// 微盘不可用时的说明页；可用时显示内容。
import { onMounted } from "vue";
import "../drive.css";
import { ICONS } from "../icons";
import { init, state } from "../store";
import Ico from "./Ico.vue";

onMounted(() => void init());
</script>

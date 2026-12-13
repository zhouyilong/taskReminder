<template>
  <div class="rd-pane">
    <div class="rd-section-head">
      <h2>进行中与即将开始</h2>
      <span class="rd-spacer"></span>
      <button type="button" class="button rd-sm" :disabled="readonly" @click="openPlan()">新建计划</button>
    </div>
    <div v-if="derived.activePlans.value.length" class="rd-plan-list">
      <PlanCard v-for="plan in derived.activePlans.value" :key="plan.id" :plan="plan" detailed />
    </div>
    <p v-else class="rd-faint">没有进行中的计划。</p>

    <template v-if="derived.endedPlans.value.length">
      <div class="rd-section-head rd-mt"><h2>已结束（{{ derived.endedPlans.value.length }}）</h2></div>
      <div class="rd-plan-list">
        <PlanCard v-for="plan in derived.endedPlans.value" :key="plan.id" :plan="plan" />
      </div>
    </template>
    <p class="rd-faint rd-mt">右键计划可删除或按它开始下一期。“每日提醒”会在你自己的循环提醒里新建一条，到计划结束日自动停止。</p>
  </div>
</template>

<script setup lang="ts">
import PlanCard from "../components/PlanCard.vue";
import { readonly } from "../store";
import { derived, openPlan } from "../view";
</script>

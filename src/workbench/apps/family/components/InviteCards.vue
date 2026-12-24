<template>
  <div v-if="state.invites.length" class="fam-invites">
    <div v-for="invite in state.invites" :key="invite.id" class="fam-invite">
      <p><strong>{{ invite.inviterName }}</strong> 邀请你加入家庭“{{ invite.spaceName }}”（{{ invite.memberCount }} 位成员）</p>
      <div class="fam-row">
        <button type="button" class="button fam-sm" :disabled="busy || readonly" @click="answer(() => acceptInvite(invite.id), '已加入家庭')">同意加入</button>
        <button type="button" class="button secondary fam-sm" :disabled="busy || readonly" @click="answer(() => declineInvite(invite.id), '已拒绝邀请')">拒绝</button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref } from "vue";
import { acceptInvite, declineInvite, readonly, state } from "../store";
import { run } from "../view";

const busy = ref(false);
const answer = async (task: () => Promise<void>, done: string) => {
  busy.value = true;
  await run(async () => (await task(), true), done);
  busy.value = false;
};
</script>

<template>
  <div class="fam-pane">
    <header class="fam-head">
      <h1 class="fam-title">{{ board?.spaceName }}</h1>
      <span class="fam-faint">{{ members.length }} 位成员<template v-if="guests.length">，{{ guests.length }} 位没有账号的家人</template></span>
      <span class="fam-spacer"></span>
      <button type="button" class="button secondary" @click="openAppWindow('inventory')">在物品管理里管理家庭</button>
    </header>
    <div class="fam-scroll fam-people">
      <section class="fam-card">
        <h2 class="fam-card-title">成员</h2>
        <PersonRow v-for="person in members" :key="person.id" :person="person" :owner="person.userId === space?.ownerId" :me="person.id === board?.me" />
        <div v-for="invite in sent" :key="invite.id" class="fam-member is-pending">
          <span class="fam-avatar is-large tone-slate">{{ invite.inviteeName.slice(0, 1) }}</span>
          <span class="fam-member-text"><strong>{{ invite.inviteeName }}</strong><span class="fam-faint">已邀请，等待对方同意</span></span>
          <button v-if="isOwner" type="button" class="button secondary fam-sm" :disabled="readonly" @click="revoke(invite.id)">撤回</button>
        </div>
        <p class="fam-faint">成员都能新增、修改、删除和完成所有内容。改名、转让、移出与解散在物品管理里做。</p>
      </section>

      <section class="fam-card">
        <h2 class="fam-card-title">没有账号的家人</h2>
        <p class="fam-faint">孩子、老人等可以选为相关的人，日历上用颜色区分，但收不到提醒。</p>
        <PersonRow v-for="person in guests" :key="person.id" :person="person" guest />
        <form v-if="guests.length < 10" class="fam-row" @submit.prevent="addGuest">
          <input v-model="guestName" class="input fam-grow" maxlength="20" placeholder="称呼，如：小明" aria-label="家人称呼" :disabled="readonly" />
          <button type="submit" class="button secondary" :disabled="readonly || !guestName.trim() || adding">添加</button>
        </form>
      </section>

      <section v-if="isOwner" class="fam-card">
        <h2 class="fam-card-title">邀请家人</h2>
        <input v-model="query" class="input" placeholder="输入账号或昵称（至少 2 个字）" aria-label="输入账号或昵称" :disabled="readonly" />
        <div v-for="user in hits" :key="user.id" class="fam-member">
          <span class="fam-avatar is-large tone-slate">{{ (user.nickname || user.username).slice(0, 1) }}</span>
          <span class="fam-member-text"><strong>{{ user.nickname || user.username }}</strong><span class="fam-faint">@{{ user.username }}</span></span>
          <button type="button" class="button fam-sm" :disabled="readonly || user.member || user.invited" @click="invite(user.id)">
            {{ user.member ? "已在家庭中" : user.invited ? "已邀请" : "邀请" }}
          </button>
        </div>
        <p v-if="searched && !hits.length" class="fam-faint">没有找到匹配的用户</p>
        <p class="fam-faint">对方同意后加入，也会同时看到物品管理里的这个家庭。</p>
      </section>

      <section v-if="former.length" class="fam-card">
        <h2 class="fam-card-title">以前的家人</h2>
        <p class="fam-faint">相关的内容还在，名字后面标着“已退出”。</p>
        <div class="fam-former">
          <span v-for="person in former" :key="person.id" class="chip">{{ personLabel(person) }}</span>
        </div>
      </section>
    </div>
  </div>
</template>

<script setup lang="ts">
// 家人页（v3.2.27）：成员、没有账号的家人与邀请。成员管理属于物品管理，这里只给入口。
import { computed, ref, watch } from "vue";
import { openAppWindow } from "../../../sdk";
import type { InventoryInvite, InventoryUserHit } from "../../inventory/types";
import PersonRow from "../components/PersonRow.vue";
import { isActive, personLabel, PERSON_COLORS } from "../logic";
import { addPerson, board, cancelInvite, inviteUser, isOwner, readonly, searchUsers, sentInvites, space } from "../store";
import { run } from "../view";

const people = computed(() => board.value?.people ?? []);
const members = computed(() => people.value.filter(person => person.userId && isActive(person)));
const guests = computed(() => people.value.filter(person => !person.userId && isActive(person)));
const former = computed(() => people.value.filter(person => !isActive(person)));

const guestName = ref("");
const adding = ref(false);
const addGuest = async () => {
  const used = people.value.filter(isActive).map(person => person.color);
  const color = PERSON_COLORS.find(item => !used.includes(item)) ?? PERSON_COLORS[used.length % PERSON_COLORS.length];
  adding.value = true;
  if (await run(() => addPerson(guestName.value.trim(), color), "已添加")) guestName.value = "";
  adding.value = false;
};

const sent = ref<InventoryInvite[]>([]);
const loadSent = async () => {
  if (readonly.value) return;
  sent.value = await sentInvites().catch(() => []);
};
watch(() => [board.value?.spaceId, members.value.length, readonly.value], () => void loadSent(), { immediate: true });
const revoke = async (id: string) => {
  if (await run(async () => (await cancelInvite(id), true), "已撤回邀请")) void loadSent();
};

const query = ref("");
const hits = ref<InventoryUserHit[]>([]);
const searched = ref(false);
let timer: ReturnType<typeof setTimeout> | null = null;
watch(query, value => {
  if (timer) clearTimeout(timer);
  searched.value = false;
  const text = value.trim();
  if (text.length < 2) {
    hits.value = [];
    return;
  }
  timer = setTimeout(async () => {
    const found = await run(() => searchUsers(text));
    if (query.value.trim() !== text) return;
    hits.value = found ?? [];
    searched.value = found !== null;
  }, 250);
});
const invite = async (id: string) => {
  if (!(await run(() => inviteUser(id), "邀请已发出，对方同意后加入"))) return;
  hits.value = hits.value.map(user => (user.id === id ? { ...user, invited: true } : user));
  void loadSent();
};
</script>

<template>
  <div class="inv-pane">
    <template v-if="!derived.isFamily.value">
      <div class="inv-pane-head"><h1 class="inv-title">家庭与成员</h1></div>
      <section class="inv-section inv-family-empty">
        <strong>“{{ store.space.value?.name }}”是你的个人空间，只有你自己能看到。</strong>
        <span class="inv-faint">创建家庭并邀请家人后，家里每个人放的东西大家都能查到、都能更新位置。也可以在左上角切换到已加入的家庭。</span>
        <button type="button" class="button" :disabled="readonly" @click="ui.createFamily = true">创建家庭</button>
      </section>
    </template>

    <template v-else-if="space">
      <div class="inv-family-grid">
        <div class="inv-col">
          <section class="inv-section inv-family-card">
            <span class="inv-tile is-large tone-amber"><Ico :d="UI_ICONS.home" :size="24" /></span>
            <div class="inv-family-name">
              <template v-if="renaming">
                <input v-model="newName" class="input" maxlength="20" aria-label="家庭名称" @keydown.enter.prevent="rename" />
                <button type="button" class="button inv-sm" @click="rename">保存</button>
                <button type="button" class="button secondary inv-sm" @click="renaming = false">取消</button>
              </template>
              <template v-else>
                <h1 class="inv-title">{{ space.name }}</h1>
                <span class="inv-faint">家庭空间 · {{ space.memberCount }} 位成员 · {{ space.itemCount }} 件物品</span>
              </template>
            </div>
            <span class="inv-spacer"></span>
            <button v-if="derived.isOwner.value && !renaming" type="button" class="button secondary inv-sm" :disabled="readonly" @click="startRename">改名</button>
          </section>

          <section class="inv-section">
            <div class="inv-section-head">
              <h2>成员</h2>
              <span class="inv-faint">所有成员都能查看、添加、修改、移动物品与位置</span>
            </div>
            <div v-for="member in store.members.value" :key="member.userId" class="inv-member">
              <span class="inv-avatar is-large" :class="`tone-${avatarColor(member.userId)}`">{{ avatarText(memberName(member)) }}</span>
              <span class="inv-member-text">
                <span><strong>{{ memberName(member) }}{{ member.userId === derived.userId.value ? "（我）" : "" }}</strong> <span class="inv-faint">@{{ member.username }}</span></span>
                <span class="inv-faint">{{ joined(member.joinedAt) }} {{ member.role === "owner" ? "创建" : "加入" }} · 归属 {{ ownedCount(member.userId) }} 件</span>
              </span>
              <span class="chip" :class="{ 'is-primary': member.role === 'owner' }">{{ member.role === "owner" ? "管理员" : "成员" }}</span>
              <template v-if="derived.isOwner.value && member.userId !== derived.userId.value">
                <button type="button" class="button secondary inv-sm" :disabled="readonly" @click="confirmAction = { kind: 'transfer', userId: member.userId }">转让管理员</button>
                <button type="button" class="button ghost is-danger inv-sm" :disabled="readonly" @click="confirmAction = { kind: 'remove', userId: member.userId }">移出</button>
              </template>
            </div>
            <div v-for="invite in sentInvites" :key="invite.id" class="inv-member is-pending">
              <span class="inv-avatar is-large tone-slate">{{ avatarText(invite.inviteeName) }}</span>
              <span class="inv-member-text">
                <span><strong>{{ invite.inviteeName }}</strong> <span class="inv-faint">@{{ invite.inviteeUsername }}</span></span>
                <span class="inv-faint">{{ joined(invite.createdAt) }} 邀请 · {{ expires(invite.expiresAt) }}</span>
              </span>
              <span class="chip is-warning">等待对方同意</span>
              <button v-if="derived.isOwner.value" type="button" class="button secondary inv-sm" :disabled="readonly" @click="cancelInvite(invite.id)">撤回</button>
            </div>
          </section>

          <section v-if="derived.isOwner.value" class="inv-section inv-danger-zone">
            <div class="inv-danger-text">
              <strong>解散家庭</strong>
              <span class="inv-faint">所有成员立即看不到这个空间，家庭日历里的日程和待办也一起删除，数据 30 天后清除。建议先导出 CSV（全部物品页右上角）。</span>
            </div>
            <button type="button" class="button danger inv-sm" :disabled="readonly" @click="confirmAction = { kind: 'dissolve', userId: '' }">解散家庭</button>
          </section>
          <section v-else class="inv-section inv-danger-zone">
            <div class="inv-danger-text">
              <strong>退出家庭</strong>
              <span class="inv-faint">退出后看不到这个家庭的物品。归属于你的物品默认留在家庭里。</span>
            </div>
            <button type="button" class="button danger inv-sm" :disabled="readonly" @click="confirmAction = { kind: 'leave', userId: derived.userId.value }">退出家庭</button>
          </section>
        </div>

        <section v-if="derived.isOwner.value" class="inv-section inv-invite">
          <h2>邀请成员</h2>
          <div class="search-field">
            <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5" /><path d="M16 16l4 4" /></svg>
            <input v-model="query" class="input" placeholder="输入账号或昵称" aria-label="输入账号或昵称" :disabled="readonly" />
          </div>
          <span class="inv-faint">按账号或昵称搜索本服务器的用户（至少 2 个字），对方同意后才会加入。</span>
          <div class="inv-user-list">
            <div v-for="user in hits" :key="user.id" class="inv-user">
              <span class="inv-avatar is-large" :class="`tone-${avatarColor(user.id)}`">{{ avatarText(user.nickname || user.username) }}</span>
              <span class="inv-member-text"><strong>{{ user.nickname || user.username }}</strong><span class="inv-faint">@{{ user.username }}</span></span>
              <button v-if="user.member" type="button" class="button secondary inv-sm" disabled>已在家庭中</button>
              <button v-else-if="user.invited" type="button" class="button secondary inv-sm" disabled>已邀请</button>
              <button v-else type="button" class="button inv-sm" @click="invite(user.id)">邀请</button>
            </div>
            <span v-if="query.trim().length >= 2 && !hits.length && !searching" class="inv-faint">没有找到匹配的用户</span>
          </div>
          <div class="inv-rules">
            <strong>管理员与成员</strong>
            <span>管理员：邀请 / 移出成员、改名、转让、解散</span>
            <span>成员：物品、位置、分类的全部增删改；可随时退出</span>
            <span>每个家庭最多 20 人，每人最多加入 5 个家庭</span>
          </div>
        </section>
      </div>
    </template>

    <Modal :open="!!confirmAction" :title="confirmTitle" hide-footer @close="confirmAction = null">
      <div class="inv-form">
        <template v-if="confirmAction?.kind === 'dissolve'">
          <p>物品和家庭日历里的日程、待办会一起删除。请输入家庭名称 <strong>{{ space?.name }}</strong> 确认解散。</p>
          <input v-model="confirmName" class="input" aria-label="家庭名称" />
        </template>
        <template v-else-if="confirmAction?.kind === 'leave'">
          <p>确定退出“{{ space?.name }}”？</p>
          <label class="wba-check">
            <input v-model="takeItems" type="checkbox" />带走归属于我的 {{ ownedCount(derived.userId.value) }} 件物品（移到个人空间，位置为“未放置”）
          </label>
        </template>
        <p v-else-if="confirmAction?.kind === 'remove'">
          把 <strong>{{ ownerName(confirmAction.userId) }}</strong> 移出家庭？归属于 TA 的物品会留在家庭里。
        </p>
        <p v-else-if="confirmAction?.kind === 'transfer'">
          把管理员转让给 <strong>{{ ownerName(confirmAction.userId) }}</strong>？转让后你成为普通成员。
        </p>
        <div class="inv-form-actions">
          <span class="inv-spacer"></span>
          <button type="button" class="button secondary" @click="confirmAction = null">取消</button>
          <button
            type="button"
            class="button"
            :class="{ danger: confirmAction?.kind !== 'transfer' }"
            :disabled="confirmAction?.kind === 'dissolve' && confirmName.trim() !== space?.name"
            @click="doConfirm"
          >
            确定
          </button>
        </div>
      </div>
    </Modal>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { UI_ICONS } from "../icons";
import { avatarColor, avatarText, daysBetween, memberName, todayString } from "../logic";
import { useInventoryStore } from "../store";
import type { InventoryInvite, InventoryUserHit } from "../types";
import { derived, goto, ownerName, run, ui } from "../view";
import Ico from "../components/Ico.vue";

const store = useInventoryStore();
const readonly = store.readonly;
const space = store.space;
const renaming = ref(false);
const newName = ref("");
const query = ref("");
const hits = ref<InventoryUserHit[]>([]);
const searching = ref(false);
const sentInvites = ref<InventoryInvite[]>([]);
const confirmAction = ref<null | { kind: "dissolve" | "leave" | "remove" | "transfer"; userId: string }>(null);
const confirmName = ref("");
const takeItems = ref(false);

const confirmTitle = computed(
  () =>
    ({ dissolve: "解散家庭", leave: "退出家庭", remove: "移出成员", transfer: "转让管理员" })[confirmAction.value?.kind ?? "leave"]
);

const ownedCount = (userId: string) => store.items.value.filter(item => item.ownerUserId === userId).length;

const joined = (iso: string) => {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const sameYear = date.getFullYear() === new Date().getFullYear();
  return `${sameYear ? "" : `${date.getFullYear()}/`}${date.getMonth() + 1}/${date.getDate()}`;
};

const expires = (iso: string) => {
  const days = daysBetween(todayString(), iso.slice(0, 10));
  return days <= 0 ? "今天过期" : `${days} 天后过期`;
};

const loadInvites = async () => {
  if (!derived.isFamily.value || store.readonly.value) {
    sentInvites.value = [];
    return;
  }
  try {
    sentInvites.value = await store.spaceInvites();
  } catch {
    sentInvites.value = [];
  }
};

watch(() => [space.value?.id, space.value?.seq, store.members.value.length], () => void loadInvites(), { immediate: true });

let searchTimer: ReturnType<typeof setTimeout> | null = null;
watch(query, value => {
  if (searchTimer) clearTimeout(searchTimer);
  if (value.trim().length < 2) {
    hits.value = [];
    return;
  }
  searchTimer = setTimeout(async () => {
    searching.value = true;
    try {
      hits.value = await store.searchUsers(value.trim());
    } catch {
      hits.value = [];
    } finally {
      searching.value = false;
    }
  }, 250);
});

const invite = async (userId: string) => {
  if (await run(() => store.invite([userId]), "邀请已发出，对方同意后加入")) {
    hits.value = hits.value.map(hit => (hit.id === userId ? { ...hit, invited: true } : hit));
    void loadInvites();
  }
};

const cancelInvite = async (id: string) => {
  if (await run(() => store.cancelInvite(id), "已撤回邀请")) void loadInvites();
};

const startRename = () => {
  newName.value = space.value?.name ?? "";
  renaming.value = true;
};

const rename = async () => {
  const name = newName.value.trim();
  if (!name) return;
  if (await run(() => store.renameSpace(name), "已改名")) renaming.value = false;
};

watch(confirmAction, value => {
  if (value) {
    confirmName.value = "";
    takeItems.value = false;
  }
});

const doConfirm = async () => {
  const action = confirmAction.value;
  if (!action) return;
  confirmAction.value = null;
  switch (action.kind) {
    case "dissolve":
      if (await run(() => store.dissolveSpace(confirmName.value.trim()), "家庭已解散")) goto("browse");
      break;
    case "leave":
      if (await run(() => store.removeMember(action.userId, takeItems.value), "已退出家庭")) goto("browse");
      break;
    case "remove":
      await run(() => store.removeMember(action.userId), "已移出");
      break;
    case "transfer":
      await run(() => store.transferOwner(action.userId), "已转让管理员");
      break;
  }
};
</script>

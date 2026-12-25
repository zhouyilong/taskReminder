<template>
  <div class="inv-activity">
    <span class="inv-avatar" :class="`tone-${avatarColor(entry.actorId ?? entry.actorName)}`">{{ avatarText(entry.actorName) }}</span>
    <span class="inv-activity-text">
      <span>
        <strong>{{ entry.targetName }}</strong>
        <span class="inv-faint"> · {{ entry.actorName }}{{ VERBS[entry.action] ?? "" }}</span>
      </span>
      <span class="inv-faint inv-ellipsis">{{ entry.summary }}</span>
    </span>
    <span class="inv-faint inv-activity-time">{{ when(entry.createdAt) }}</span>
  </div>
</template>

<script setup lang="ts">
import { avatarColor, avatarText, todayString } from "../logic";
import type { InventoryActivity } from "../types";

defineProps<{ entry: InventoryActivity }>();

const VERBS: Record<string, string> = {
  "item.create": "新增",
  "item.update": "修改",
  "item.move": "移动",
  "item.delete": "删除",
  "item.restore": "恢复",
  "item.transfer_in": "移入",
  "item.transfer_out": "移出",
  "item.purchase": "采购入库",
  "purchase.create": "加入采购",
  "purchase.update": "修改采购",
  "purchase.delete": "删除采购",
  "purchase.auto": "",
  "purchase.family": "发到家庭待办",
  "purchase.bought": "买到了",
  "purchase.reopen": "恢复采购",
  "location.create": "新建位置",
  "location.update": "修改位置",
  "location.move": "移动位置",
  "location.delete": "删除位置",
  "location.restore": "恢复位置",
  "member.join": "",
  "member.leave": "",
  "member.remove": "",
  "owner.transfer": "",
  "space.create": "",
  "space.rename": "改名"
};

const when = (iso: string) => {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  const day = todayString(date);
  const today = todayString();
  if (day === today) return `${pad(date.getHours())}:${pad(date.getMinutes())}`;
  const yesterday = todayString(new Date(Date.now() - 86_400_000));
  if (day === yesterday) return "昨天";
  return `${date.getMonth() + 1} 月 ${date.getDate()} 日`;
};
</script>

# 家庭日历接口说明（手机端对接，v3.2.27）

桌面端的家庭日历全部经下面这些接口完成，手机 App 可以直接调用。数据只存云端；字段与校验以 `crates/core/src/family.rs` 为准，重复与提醒规则在 `family_rules.rs`，接口实现在 `server/src/routes/family/`。改接口时同步更新本文。

## 基本约定

- 前缀 `/api/v1/family/spaces/{id}`，`{id}` 为家庭 ID，都要 `Authorization: Bearer <访问令牌>`。
- 先看健康接口 `GET /api/v1/health`：`familyFeatures` 含 `family.core` 才可用。
- JSON 字段一律 camelCase。日程与待办的日期为 `YYYY-MM-DD`、时间为 `HH:mm`，都是**本地时间文本，不换算时区**；`createdAt`、`doneAt`、`scheduleChangedAt` 等为 UTC 的 RFC 3339。
- 不是该家庭成员，或传的是个人空间时一律返回 404；关闭家庭日历或物品管理时所有接口返回 403。
- 错误体 `{ "code": "...", "message": "中文原因" }`，可直接展示 `message`。
- 新建内容与家人时由客户端生成 ID（UUID），重复提交同一个 ID 返回已有的，不会重复新增。

## 家庭与成员

家庭、成员、邀请、转让与解散沿用物品管理的接口，见 [inventory-mobile.md](inventory-mobile.md) 的“空间、成员与邀请”。`GET /api/v1/inventory/spaces` 里 `kind = family` 的就是可用的家庭，个人空间不能用。

**家人**（`people`）包含家庭成员与没有账号的家人：

| 字段 | 说明 |
|---|---|
| `id` | 家人 ID。`people`、`createdBy`、`updatedBy`、`peopleChangedBy`、`doneBy` 里存的都是它，**不是账号 ID** |
| `userId` | 账号 ID；空为没有账号，收不到提醒 |
| `name` / `color` | 名称与颜色（`blue` / `rose` / `green` / `amber` / `violet` / `cyan` / `orange` / `slate`）。有账号的名称跟随昵称 |
| `leftAt` | 已退出家庭的时间；仍会返回，用于显示以前内容里的名字 |

有账号的家人由服务端按成员表自动维护，不需要客户端创建。

| 接口 | 说明 |
|---|---|
| `POST /people` | 添加没有账号的家人 `{ id, name, color? }`，每个家庭最多 10 位，不能重名 |
| `PATCH /people/{pid}` | `{ name?, color? }`；有账号的只能改颜色 |
| `DELETE /people/{pid}` | 移除没有账号的家人；有账号的用物品管理的移出成员 |

## 读取

| 接口 | 说明 |
|---|---|
| `GET /snapshot` | `{ spaceId, spaceName, me, seq, people, entries, completions }`；`me` 是我在这个家庭里的家人 ID。不重复的内容带全部完成情况，重复的只带近 400 天 |
| `GET /changes?after={seq}` | 同样的结构，只含序号大于 `after` 的行，**包含已删除的**（`deletedAt` 不为空，客户端据此移除）。游标太旧返回 410，此时重新取快照 |
| `GET /occurrences?from=&to=` | 展开一段日期（最多 400 天）里的每一次：`{ seq, entries, occurrences }`。不想自己实现重复规则时用这个 |
| `GET /trash` | 30 天内删除的整条内容 `{ entries }` |
| `GET /activities?before=` | 动态，每页 50 条 `{ activities, hasMore }`；`before` 为上一页最后一条的 `id` |

`occurrences` 每一项：`entryId`、`occurrence`（见下）、`startDate` / `endDate`、`doneBy` / `doneAt`、`missed`（重复的待办这一次没做、已经到了下一次）、`remindAt`（提醒时刻，本地时间）。

## 内容（日程与待办）

| 字段 | 说明 |
|---|---|
| `kind` | `event` 日程（必须有日期）/ `todo` 待办（日期可空） |
| `title` | 必填，最多 60 字 |
| `location` | 最多 60 字，只用于日程 |
| `note` / `noteRev` | 备注（Markdown，最多 10000 字）与它的版本号 |
| `startDate` / `startTime` | 时间为空就是全天；待办为截止日期与时间 |
| `endDate` / `endTime` | 只用于日程；`endDate` 为跨天时的最后一天（含） |
| `rule` | 重复规则，空为不重复：`{ freq, interval, weekdays, until }` |
| `skippedDates` | 重复内容里单独删除或改动过的那几次 |
| `people` | 相关的人，空为全家 |
| `reminders` | 提前多少分钟提醒，最多 3 个。全天的相对当天 0 点，可为负数：`-540` 是当天 9:00，`240` 是前一天 20:00 |
| `scheduleChangedAt` | 时间、重复、提醒或相关的人最近一次改动的时间 |

- `freq`：`daily` / `weekly` / `monthly` / `yearly` / `lunarYearly`（农历每年）。`interval`（1–12）只用于每周与每月；`weekdays` 为 1–7（周一为 1），只用于每周，开始日不在所选周几里时顺延到第一个符合的日子；`until` 为最后一天（含）。当月没有那一天时取月末。
- **哪一次**（`occurrence`）：重复内容为那一次的日期 `YYYY-MM-DD`，不重复的固定为 `once`。

| 接口 | 说明 |
|---|---|
| `POST /entries` | 新建。`reminders` 省略时用默认值：日程提前 30 分钟、待办准时、全天当天 9:00。每个家庭最多 5000 条 |
| `PATCH /entries/{eid}` | 只改传了的字段，后写为准；日期、时间、`rule` 传 `null` 清除。改 `note` 必须带读取到的 `noteRev` |
| `POST /entries/{eid}/split` | 只改重复内容的这一次：`{ occurrence, id, patch }`。原来那次记为跳过，另建一条 ID 为 `id` 的单独内容 |
| `POST /entries/{eid}/delete` | `{ scope, occurrence? }`：`one` 只删这一次、`after` 这次及以后、`all` 整条；前两种须带 `occurrence` |
| `POST /entries/{eid}/restore` | 恢复整条；带 `{ occurrence }` 时恢复单独删掉的那一次 |
| `POST /entries/{eid}/complete` | `{ occurrence, done }`，只用于待办。已被别人完成时返回已有结果，不报错 |

- 写接口都返回 `{ seq, people, entries, completions }`，只含这次改动的行，直接合并进本机数据即可。
- **备注冲突**：`noteRev` 与服务端不一致时返回 409，`code` 为 `NOTE_CONFLICT`，并在 `entry` 里带当前内容。请让用户选择用哪一份，再带新的 `noteRev` 提交，不要直接覆盖。
- **采购待办（v3.2.28）**：由物品管理的采购生成的待办与普通待办没有区别，标题以“采购：”开头，备注是勾选清单。勾完成后对应的采购项变为“已买到，待入库”；采购页入库、修改时服务端会更新备注并增加 `noteRev`。接口见 [inventory-mobile.md](inventory-mobile.md)。
- `occurrence` 不是这条规则里的一次（已被改动或删除）时返回 400，刷新后重试。

## 提醒规则

手机端自己安排本地提醒时，按下面的规则才能与桌面端一致：

1. 提醒对象：`people` 里有账号且未退出的人；一个都没有时为全体成员。只为自己在提醒对象里的内容提醒。
2. 已完成的那一次、已删除的内容不再提醒；收到变更后撤下已经弹出的。
3. 错过的提醒：日程只在还没结束时补，待办只在 7 天内且没完成时补。同一条错过多个提醒点只补一次；提醒时刻早于 `scheduleChangedAt` 的不补。

桌面端把处理结果写入同步的提醒记录（类型 `FAMILY`），记录 ID 由账号、内容 ID、哪一次与提醒时刻算出，算法见 `src-tauri/src/family/alerts.rs`。手机端写提醒记录时用同一个算法，才能在一端处理后撤下另一端的弹窗。

## 实时通知

`/api/v1/sync/events` 上事件名为 `family`，内容 `{ spaceId, seq }`，只发给该家庭的成员。`seq` 大于本机序号时用 `changes?after=` 补拉。成员加入、退出与家庭解散仍由 `inventory` 事件通知（`kind` 为 `members` / `removed`），收到 `removed` 时清掉该家庭的本机数据。

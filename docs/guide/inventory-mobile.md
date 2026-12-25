# 物品管理接口说明（手机端对接，v3.2.9；v3.2.24 起改名“物品管理”并新增采购）

桌面端的物品管理全部经下面这些接口完成，手机 App 可以直接调用。数据只存云端；字段与校验以 `crates/core/src/inventory.rs` 为准，接口实现在 `server/src/routes/inventory/`。改接口时同步更新本文。

## 基本约定

- 前缀 `/api/v1/inventory`，都要 `Authorization: Bearer <访问令牌>`（与其他接口相同的登录与续期方式）。
- 先看健康接口 `GET /api/v1/health`：`inventoryFeatures` 含 `inventory.core` 才可用，含 `inventory.purchase` 才有采购（v3.2.24），含 `inventory.purchase_family` 才能把采购发到家庭待办（v3.2.28）；`inventoryPhotoMaxBytes` 为照片单张上限（字节）。
- JSON 字段一律 camelCase；时间为 UTC 的 RFC 3339（`2026-12-10T08:30:00.000Z`），日期为 `YYYY-MM-DD`。
- 不是空间成员时一律返回 404（不暴露空间是否存在）；管理员才能做的操作返回 403；关闭收纳功能时所有接口返回 403。
- 错误体 `{ "code": "...", "message": "中文原因" }`，可直接展示 `message`。
- 新建位置、分类、物品、采购项与家庭时由客户端生成 ID（UUID），重复提交同一个 ID 视为同一次（返回已有的数据）。

## 空间、成员与邀请

| 接口 | 说明 |
|---|---|
| `GET /spaces` | `{ spaces, invites }`：我的空间（个人空间在前，首次调用时自动创建）与收到的待处理邀请 |
| `POST /spaces` | 创建家庭 `{ id, name, rooms: ["客厅", …], importPersonal }` |
| `PATCH /spaces/{id}` | 改名 `{ name }`（管理员） |
| `DELETE /spaces/{id}` | 解散 `{ confirmName }`，须与家庭名一致（管理员） |
| `POST /spaces/{id}/owner` | 转让管理员 `{ userId }` |
| `GET /spaces/{id}/members` | 成员列表 |
| `DELETE /spaces/{id}/members/{userId}?takeItems=true` | 本人退出（可带走归属于自己的物品）或管理员移出成员 |
| `GET /users?q=&spaceId=` | 搜索可邀请的用户（至少 2 个字符，最多 20 个；带 `spaceId` 时标出已是成员 / 已邀请） |
| `GET /spaces/{id}/invites` · `POST /spaces/{id}/invites` | 家庭发出的待处理邀请 / 邀请 `{ userIds }`（管理员） |
| `DELETE /invites/{id}` | 管理员撤回 |
| `POST /invites/{id}/accept` · `POST /invites/{id}/decline` | 同意（返回加入的空间）/ 拒绝 |

## 数据：快照与增量

- `GET /spaces/{id}/snapshot`：`{ space, members, locations, categories, items, purchases, seq }`，只含未删除的行；`purchases` 只含待购买与近 400 天入库的（v3.2.24 起有，旧服务端没有这个字段）。
- `GET /spaces/{id}/changes?after=<seq>`：序号大于 `after` 的位置、分类、物品、采购项（**含墓碑**：`deletedAt` 不为空的要从本地删除），以及当前空间信息与成员、新的 `seq`。
- 返回 **410** 表示本地游标已过期（服务端清理过墓碑），重新拉快照即可。
- 写接口返回 `{ seq, locations, categories, items, purchases }`（本次改动的行）；只有 `seq` 正好比本地大 1 时才把本地游标前移，否则等事件通知后再补拉，避免漏掉家人的改动。

## 写操作

| 接口 | 说明 |
|---|---|
| `POST /spaces/{id}/locations` | `{ id, parentId, name, kind, note }`，`kind`：`room` / `furniture` / `container` / `area`，最多 6 层 |
| `PATCH /spaces/{id}/locations/{locId}` | 改名、类型、备注、排序；`parentId` 显式 `null` 为移到顶层 |
| `DELETE /spaces/{id}/locations/{locId}?mode=lift|cascade` | 里面的东西移到上一级（默认）/ 一并删除 |
| `POST /spaces/{id}/locations/restore` | `{ ids }` 从回收站恢复（同时恢复与它一起删除的物品） |
| `POST`/`PATCH`/`DELETE /spaces/{id}/categories[/{catId}]` | 分类增改删（删除后其中物品变为未分类） |
| `POST /spaces/{id}/items` | 新建，只有 `id`、`name` 必填 |
| `PATCH /spaces/{id}/items/{itemId}` | **只带改动的字段**；可清空的字段传 `null` 表示清除，省略表示不改 |
| `POST /spaces/{id}/items/batch` | `{ ids, locationId?, categoryId?, status?, ownerUserId?, addTags, removeTags }`，最多 200 件 |
| `POST /spaces/{id}/items/delete` · `…/items/restore` | `{ ids }` 进回收站 / 恢复 |
| `POST /spaces/{id}/items/transfer` | `{ ids, targetSpaceId, targetLocationId }` 移到其他空间 |
| `GET /spaces/{id}/trash` · `POST /spaces/{id}/trash/purge` | 回收站 / 永久删除 `{ itemIds, locationIds }` 或 `{ all: true }` |
| `GET /spaces/{id}/activities?before=&targetId=&actorId=` | 动态（每页 50 条，`hasMore`） |

物品状态 `status`：`stored`（收纳中）/ `in_use` / `lent`（须同时有 `lentTo`）/ `used_up` / `disposed`。改为非借出时服务端会清掉借出信息。

## 采购（v3.2.24）

采购项只有两种状态：`pending`（待购买）→ `received`（已入库）。

| 接口 | 说明 |
|---|---|
| `POST /spaces/{id}/purchases` | 新建 `{ id, name, itemId?, categoryId?, quantity=1, unit, estPrice?, channel, link, locationId?, assigneeUserId?, needBy?, note }`；同一 ID 重复提交返回已有的 |
| `PATCH /spaces/{id}/purchases/{pid}` | 只带改动的字段，可空字段传 `null` 清除；**已入库的只能改** `paidAmount`、`purchaseDate`、`channel`、`note` |
| `POST /spaces/{id}/purchases/delete` | `{ ids }` 删除（不进回收站，已入库的物品不受影响） |
| `POST /spaces/{id}/purchases/receive` | 入库 `{ purchaseDate?, entries: [{ id, quantity?, paidAmount?, expireDate?, locationId? }] }`，最多 200 项 |
| `POST /spaces/{id}/purchases/family-todo` | 合成一条家庭待办（v3.2.28）`{ id, ids, startDate?, startTime?, userIds? }`，最多 100 项；只用于家庭空间 |
| `POST /spaces/{id}/purchases/not-bought` | 没买到（v3.2.28）`{ ids }`：恢复为待购买并离开原来的待办 |

- 字段：`name` ≤ 40 字；`quantity` 须大于 0；`estPrice` 为预计**单价**、`paidAmount` 为实付**合计**（元）；`channel` ≤ 20 字；`link` 为空或 `http(s)://` 地址；`note` ≤ 500 字；`needBy` 为希望在这天前买到。`itemId` 表示给这件物品补货（须是空间里未删除的物品）；`assigneeUserId` 须是家庭成员（个人空间忽略）；`locationId` 为计划放到的位置。每个空间最多 500 个待购买。
- 其他只读字段：`source`（`manual` 手动 / `lowstock` 库存不足自动加入）、`receivedQuantity`、`purchaseDate`、`receivedAt`、`receivedBy`、`receivedItemId`（入库到的物品）。
- **自动加入**：物品设了 `minQuantity`，新建或修改后从“不缺”变成“缺”（数量 ≤ 提醒值，或状态改为 `used_up`）时，服务端自动加一条 `source = lowstock` 的待购买（数量为提醒值向上取整、至少 1）；这件物品已有待购买时不再加。返回结果的 `purchases` 里会带上它。
- **入库**：`purchaseDate` 省略为服务端业务时区的今天；`quantity` 省略为计划数量。`itemId` 指向的物品还在时，数量加到它上面，更新购买日期、单价（`paidAmount ÷ 数量`）与到期日（给了 `expireDate` 时），已用完的改回收纳中；否则新建一件物品（名称、单位、分类取自采购项）。`locationId` 省略为默认位置（补货为物品现在的位置，新物品为计划位置），显式 `null` 为未放置。已入库的项再次提交会被跳过（重试安全）。返回本次改动的物品与采购项，没有位置的物品可以提示用户去放置（`items/batch` 带 `locationId`）。
- 动态里的 `action`：`purchase.create` / `purchase.update` / `purchase.delete` / `purchase.auto`（自动加入）/ `purchase.family`（发到家庭待办）/ `purchase.bought`（家庭待办勾了完成）/ `purchase.reopen`（恢复为待购买）/ `item.purchase`（采购入库，`targetId` 为物品）。

### 发到家庭待办（v3.2.28）

- `id` 为客户端生成的待办 ID，重复提交返回已有结果；`userIds` 为账号 ID，空为谁都可以；`startDate` 省略时没有日期、不提醒。已买到、已入库或已在别的待办里的采购项自动跳过，一项都不能发时返回 400。待办的标题与清单由服务端生成。
- 采购项多三个只读字段：`familyEntryId`（所在的家庭待办，待办删除后为空）、`boughtAt`、`boughtBy`（待办勾完成的时间与账号）。**状态仍是 `pending`**，请把有 `boughtAt` 的显示为“已买到，待入库”，入库照常用 `purchases/receive`。
- 联动由服务端完成，客户端不用自己处理：待办完成 / 取消完成时更新 `boughtAt`；入库、修改、删除采购项时更新待办的清单，全部入库后待办自动完成，全部删除后待办自动删除。两边各发自己的事件（`inventory` 与 `family`），按各自的 `seq` 补拉。

## 照片

1. 上传前在手机上重新编码（与桌面端一致）：**大图**长边不超过 1280 px，WebP（或 JPEG）质量 0.72 起，超过约 200 KB 再降到 0.62、0.52，仍超过则长边缩到 1024 px；**缩略图**长边 240 px、质量 0.6。重新编码会去掉 EXIF（含拍摄位置）。
2. 对每份文件算 SHA-256，先 `POST /files/lookup { sha256, size }`：200 表示服务端已有（秒传），404 再上传。
3. 上传 `POST /files`（multipart：`sha256` 文本字段 + `file` 文件字段）；只收 WebP / JPEG / PNG（按文件头判定），大小不超过 `inventoryPhotoMaxBytes`。新文件返回 201，同时上传相同内容时复用已有文件并返回 200（`deduplicated: true`）。两种情况都可直接使用返回的哈希。
4. 保存物品时 `photos: [{ sha256: 大图, thumb: 缩略图, width, height }]`，第一张为封面，最多 6 张。上传后 24 小时内没有被任何物品引用的文件会被清理。
5. 下载 `GET /spaces/{id}/files/{sha256}`：返回原始字节（带 `x-content-sha256`），须该空间有物品引用这张照片。按哈希缓存即可，内容不会变。

## 实时通知

SSE `GET /api/v1/sync/events` 上的 `event: inventory`，数据 `{ spaceId, seq, kind }`：

- `data`：该空间的物品 / 位置 / 分类 / 采购有改动，`seq` 大于本地时补拉 `changes`；
- `members`：成员、空间名或邀请有变化，刷新 `GET /spaces` 并补拉；
- `invite`：收到或被撤回邀请（`spaceId` 为空），刷新 `GET /spaces`；
- `removed`：被移出或家庭已解散，从本地移除该空间。

连接重新建立后，对已打开的空间补拉一次。

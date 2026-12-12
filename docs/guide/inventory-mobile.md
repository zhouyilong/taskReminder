# 物品收纳接口说明（手机端对接，v3.2.9）

桌面端的物品收纳全部经下面这些接口完成，手机 App 可以直接调用。数据只存云端；字段与校验以 `crates/core/src/inventory.rs` 为准，接口实现在 `server/src/routes/inventory/`。改接口时同步更新本文。

## 基本约定

- 前缀 `/api/v1/inventory`，都要 `Authorization: Bearer <访问令牌>`（与其他接口相同的登录与续期方式）。
- 先看健康接口 `GET /api/v1/health`：`inventoryFeatures` 含 `inventory.core` 才可用；`inventoryPhotoMaxBytes` 为照片单张上限（字节）。
- JSON 字段一律 camelCase；时间为 UTC 的 RFC 3339（`2026-12-10T08:30:00.000Z`），日期为 `YYYY-MM-DD`。
- 不是空间成员时一律返回 404（不暴露空间是否存在）；管理员才能做的操作返回 403；关闭收纳功能时所有接口返回 403。
- 错误体 `{ "code": "...", "message": "中文原因" }`，可直接展示 `message`。
- 新建位置、分类、物品与家庭时由客户端生成 ID（UUID），重复提交同一个 ID 视为同一次（返回已有的数据）。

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

- `GET /spaces/{id}/snapshot`：`{ space, members, locations, categories, items, seq }`，只含未删除的行。
- `GET /spaces/{id}/changes?after=<seq>`：序号大于 `after` 的位置、分类、物品（**含墓碑**：`deletedAt` 不为空的要从本地删除），以及当前空间信息与成员、新的 `seq`。
- 返回 **410** 表示本地游标已过期（服务端清理过墓碑），重新拉快照即可。
- 写接口返回 `{ seq, locations, categories, items }`（本次改动的行）；只有 `seq` 正好比本地大 1 时才把本地游标前移，否则等事件通知后再补拉，避免漏掉家人的改动。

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

## 照片

1. 上传前在手机上重新编码（与桌面端一致）：**大图**长边不超过 1280 px，WebP（或 JPEG）质量 0.72 起，超过约 200 KB 再降到 0.62、0.52，仍超过则长边缩到 1024 px；**缩略图**长边 240 px、质量 0.6。重新编码会去掉 EXIF（含拍摄位置）。
2. 对每份文件算 SHA-256，先 `POST /files/lookup { sha256, size }`：200 表示服务端已有（秒传），404 再上传。
3. 上传 `POST /files`（multipart：`sha256` 文本字段 + `file` 文件字段）；只收 WebP / JPEG / PNG（按文件头判定），大小不超过 `inventoryPhotoMaxBytes`。新文件返回 201，同时上传相同内容时复用已有文件并返回 200（`deduplicated: true`）。两种情况都可直接使用返回的哈希。
4. 保存物品时 `photos: [{ sha256: 大图, thumb: 缩略图, width, height }]`，第一张为封面，最多 6 张。上传后 24 小时内没有被任何物品引用的文件会被清理。
5. 下载 `GET /spaces/{id}/files/{sha256}`：返回原始字节（带 `x-content-sha256`），须该空间有物品引用这张照片。按哈希缓存即可，内容不会变。

## 实时通知

SSE `GET /api/v1/sync/events` 上的 `event: inventory`，数据 `{ spaceId, seq, kind }`：

- `data`：该空间的物品 / 位置 / 分类有改动，`seq` 大于本地时补拉 `changes`；
- `members`：成员、空间名或邀请有变化，刷新 `GET /spaces` 并补拉；
- `invite`：收到或被撤回邀请（`spaceId` 为空），刷新 `GET /spaces`；
- `removed`：被移出或家庭已解散，从本地移除该空间。

连接重新建立后，对已打开的空间补拉一次。
